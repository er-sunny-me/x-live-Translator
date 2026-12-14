//! On-demand reference speech only. No Gemini credentials, input stream or call audio.
use anyhow::{ensure, Context, Result};
use eframe::egui;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::mpsc;

// Named Gemini presets. Omitting the voice keeps the model's own default.
pub const VOICES: &[&str] = &[
    "Achernar",
    "Achird",
    "Algenib",
    "Algieba",
    "Alnilam",
    "Aoede",
    "Autonoe",
    "Callirrhoe",
    "Charon",
    "Despina",
    "Enceladus",
    "Erinome",
    "Fenrir",
    "Gacrux",
    "Iapetus",
    "Kore",
    "Laomedeia",
    "Leda",
    "Orus",
    "Puck",
    "Pulcherrima",
    "Rasalgethi",
    "Sadachbia",
    "Sadaltager",
    "Schedar",
    "Sulafat",
    "Umbriel",
    "Vindemiatrix",
    "Zephyr",
    "Zubenelgenubi",
];

// Google's sample files are 24 kHz mono signed PCM, matching the playback queue.
// Validate actual chunks instead of assuming a fixed header or accepting HTML.
fn decode_wav(bytes: &[u8]) -> Result<Vec<i16>> {
    ensure!(
        bytes.len() >= 44 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WAVE",
        "Invalid WAV"
    );
    let size = u32::from_le_bytes(bytes[4..8].try_into()?) as usize;
    ensure!(size + 8 == bytes.len(), "Truncated WAV");
    let mut rest = &bytes[12..];
    let mut format_ok = false;
    while rest.len() >= 8 {
        let size = u32::from_le_bytes(rest[4..8].try_into()?) as usize;
        let data = rest.get(8..8 + size).context("Short WAV chunk")?;
        match &rest[..4] {
            b"fmt " => {
                format_ok = data.len() >= 16
                    && data[..4] == [1, 0, 1, 0]
                    && data[4..8] == 24000u32.to_le_bytes()
                    && data[12..16] == [2, 0, 16, 0]
            }
            b"data" => {
                ensure!(
                    format_ok && size.is_multiple_of(2) && (2..=480_000).contains(&size),
                    "Unsupported preview format"
                );
                return Ok(data
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .copied()
                    .map(i16::from_le_bytes)
                    .collect());
            }
            _ => {}
        }
        rest = rest
            .get(8 + size + (size % 2)..)
            .context("Invalid chunk padding")?;
    }
    anyhow::bail!("No audio samples")
}

fn download(name: &str) -> Result<Vec<i16>> {
    use windows::{
        core::HSTRING,
        Foundation::Uri,
        Storage::Streams::DataReader,
        Web::Http::{Filters::*, HttpClient},
    };
    ensure!(VOICES.contains(&name), "Unknown preset");
    let url = format!("https://www.gstatic.com/aistudio/voices/samples/{name}.wav");
    let filter = HttpBaseProtocolFilter::new()?;
    filter.SetAllowAutoRedirect(false)?;
    filter.SetAllowUI(false)?;
    filter.SetCookieUsageBehavior(HttpCookieUsageBehavior::NoCookies)?;
    filter
        .CacheControl()?
        .SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
    let client = HttpClient::Create(&filter)?;
    let uri = Uri::CreateUri(&HSTRING::from(url))?;
    let res = client.GetAsync(&uri)?.get()?;
    ensure!(res.StatusCode()?.0 == 200, "Sample unavailable");
    let buffer = res.Content()?.ReadAsBufferAsync()?.get()?;
    let len = buffer.Length()? as usize;
    ensure!(len <= 512_000, "Preview too large");
    let mut bytes = vec![0; len];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut bytes)?;
    decode_wav(&bytes)
}

enum Event {
    Loaded(Arc<[i16]>),
    Playing,
    Finished,
    Failed(&'static str),
}
struct Job {
    name: &'static str,
    incoming: bool,
    events: mpsc::UnboundedReceiver<Event>,
}
#[derive(Default)]
pub struct Preview {
    cache: HashMap<&'static str, Arc<[i16]>>,
    job: Option<Job>,
    output_lock: Arc<Mutex<()>>,
    pub status: String,
}

impl Preview {
    pub fn active(&self, incoming: bool) -> bool {
        self.job
            .as_ref()
            .is_some_and(|job| job.incoming == incoming)
    }
    pub fn stop(&mut self) {
        // Closing this receiver also invalidates any late HTTP result.
        self.job = None;
        self.status.clear();
    }
    pub fn play(
        &mut self,
        rt: &tokio::runtime::Runtime,
        incoming: bool,
        name: &'static str,
        device: Option<String>,
    ) {
        self.stop();
        let cached = self.cache.get(name).cloned();
        let (tx, events) = mpsc::unbounded_channel();
        self.job = Some(Job {
            name,
            incoming,
            events,
        });
        self.status = format!("Loading {name}...");
        let output_lock = self.output_lock.clone();
        rt.spawn(async move {
            let pcm = if let Some(pcm) = cached {
                pcm
            } else {
                let load = tokio::task::spawn_blocking(move || download(name));
                match tokio::time::timeout(Duration::from_secs(12), load).await {
                    Ok(Ok(Ok(samples))) => Arc::<[i16]>::from(samples),
                    _ => {
                        let _ = tx.send(Event::Failed(
                            "Sample unavailable. Check your connection and retry.",
                        ));
                        return;
                    }
                }
            };
            if tx.send(Event::Loaded(pcm.clone())).is_err() {
                return;
            }
            tokio::task::spawn_blocking(move || {
                // Serialize device lifetimes when presets are changed rapidly.
                let _guard = output_lock.lock().unwrap_or_else(|e| e.into_inner());
                if tx.is_closed() {
                    return;
                }
                let result = play_local(&pcm, device.as_deref(), &tx);
                let _ = tx.send(if result.is_ok() {
                    Event::Finished
                } else {
                    Event::Failed("Cannot play the sample. Check your playback device in Audio.")
                });
            });
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(job) = &mut self.job else { return };
        loop {
            match job.events.try_recv() {
                Ok(Event::Loaded(pcm)) => {
                    self.cache.insert(job.name, pcm);
                }
                Ok(Event::Playing) => self.status = format!("Playing {} on local audio", job.name),
                Ok(Event::Finished) => {
                    self.stop();
                    return;
                }
                Ok(Event::Failed(message)) => {
                    self.stop();
                    self.status = message.into();
                    return;
                }
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    self.stop();
                    return;
                }
            }
        }
        ctx.request_repaint_after(Duration::from_millis(40));
    }
}

fn play_local(
    pcm: &[i16],
    device: Option<&str>,
    events: &mpsc::UnboundedSender<Event>,
) -> Result<()> {
    let (_stream, handle) = crate::audio::output::start_audio_output_with_device(device)?;
    if events.send(Event::Playing).is_err() {
        return Ok(());
    }
    handle.send_audio(pcm.to_vec());
    handle.finish_turn();
    let deadline = Instant::now() + Duration::from_secs_f64(pcm.len() as f64 / 24000. + 2.);
    let mut drained = None;
    while !events.is_closed() {
        let stats = handle.stats();
        if stats.samples_written > 0 && stats.queue_size == 0 {
            let since = drained.get_or_insert_with(Instant::now);
            if since.elapsed() > Duration::from_millis(140) {
                return Ok(());
            }
        }
        ensure!(Instant::now() < deadline, "Playback timed out");
        std::thread::sleep(Duration::from_millis(15));
    }
    handle.flush();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bad_samples_are_rejected() {
        assert!(decode_wav(b"RIFF").is_err());
        assert!(decode_wav(&[0; 48]).is_err());
        assert!(download("../fake").is_err());
    }
    #[test]
    fn stopping_drops_stale_preview_events() {
        let (tx, events) = mpsc::unbounded_channel();
        let mut preview = Preview {
            job: Some(Job {
                name: "Kore",
                incoming: true,
                events,
            }),
            ..Default::default()
        };
        assert!(preview.active(true));
        assert!(!preview.active(false));
        preview.stop();
        assert!(tx.send(Event::Playing).is_err());
        assert!(!preview.active(true));
    }
    #[test]
    #[ignore = "plays one short speech sample on the configured physical playback device"]
    fn local_preview_playback() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let ctx = egui::Context::default();
        let device = crate::Config::load().unwrap().output_device;
        let mut preview = Preview::default();
        preview.play(&rt, true, "Kore", device.clone());
        let start = Instant::now();
        let mut playing = None;
        while preview.active(true) {
            preview.poll(&ctx);
            if preview.status.starts_with("Playing") && playing.is_none() {
                playing = Some(Instant::now());
            }
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(preview.status.is_empty(), "{}", preview.status);
        let length = Duration::from_secs_f64(preview.cache["Kore"].len() as f64 / 24000.);
        let elapsed = playing.unwrap().elapsed();
        println!("Preview on {device:?}, sample {length:?}, playback {elapsed:?}");
        assert!(elapsed + Duration::from_millis(100) >= length);
    }
    #[test]
    #[ignore = "downloads Google preset samples without opening a device"]
    fn check_all_samples() {
        let mut fingerprints = std::collections::HashSet::new();
        for &name in VOICES {
            let pcm = download(name).unwrap_or_else(|e| panic!("{name} {e}"));
            let level = crate::audio::resample::rms_i16(&pcm);
            println!("{name}   {} ms  RMS {level:.1}", pcm.len() / 24);
            assert!(pcm.len() > 6000 && level > 10.);
            assert!(fingerprints.insert(pcm), "duplicated sample {name}");
        }
        assert_eq!(fingerprints.len(), 30);
    }
}
