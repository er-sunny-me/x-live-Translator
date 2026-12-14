use anyhow::Result;
use cpal::traits::{DeviceTrait, StreamTrait};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

use super::resample::resample_mono_i16;

const GEMINI_OUTPUT_RATE: u32 = 24_000;

// Buffer about 160 ms before playback or after a gap. Count requested output
// frames as a deadline so even a final short word plays without a next packet.
#[derive(Default)]
struct PlaybackQueue {
    samples: VecDeque<i16>,
    playing: bool,
    waited: usize,
    completed: usize,
    reference: Option<(super::echo::Reference, usize)>,
    monitor: Option<super::monitor::Monitor>,
    rate: u32,
}
impl PlaybackQueue {
    fn clear(&mut self) {
        self.samples.clear();
        self.completed = 0;
        self.playing = false;
        self.waited = 0;
    }

    fn read_count(&mut self, frames: usize, target: usize) -> usize {
        if self.samples.is_empty() {
            self.playing = false;
            self.waited = 0;
            return 0;
        }
        if !self.playing
            && self.completed == 0
            && self.samples.len() < target
            && self.waited < target
        {
            self.waited += frames;
            return 0;
        }
        self.waited = 0;
        let count = self.samples.len().min(frames);
        self.playing = count == frames && !(self.completed == count && self.samples.len() == count);
        self.completed = self.completed.saturating_sub(count);
        count
    }

    fn render<T: cpal::Sample + cpal::FromSample<i16>>(
        &mut self,
        data: &mut [T],
        channels: usize,
        target: usize,
        physical: bool,
    ) -> usize {
        // Incoming translations can arrive in bursts. Start as soon as the
        // whole reply is present, or after at most 900 ms for a long turn.
        let target = if self.monitor.is_some() {
            self.rate as usize * 900 / 1000
        } else {
            target
        };
        let count = self.read_count(data.len() / channels, target);
        if let Some(monitor) = &self.monitor {
            monitor.record(
                self.samples
                    .iter()
                    .take(count)
                    .copied()
                    .chain(std::iter::repeat_n(0, data.len() / channels - count)),
            );
        }
        if count > 0 && physical {
            super::record_last_played();
        }
        if count > 0 {
            if let Some((reference, rate)) = &self.reference {
                super::record_virtual_playback();
                reference.record(self.samples.iter().take(count).copied(), *rate);
            }
        }
        let (audio, silence) = data.split_at_mut(count * channels);
        for (frame, sample) in audio
            .chunks_exact_mut(channels)
            .zip(self.samples.drain(..count))
        {
            frame.fill(T::from_sample(sample));
        }
        silence.fill(T::EQUILIBRIUM);
        count
    }
}

/// Audio health statistics for output streams.
#[derive(Debug, Clone, Default)]
pub struct AudioStats {
    pub underruns: usize,
    pub overruns: usize,
    pub queue_size: usize,
    pub samples_written: usize,
}

/// Non-blocking playback queue handle supporting immediate barge-in/source-switch flush.
#[derive(Clone)]
pub struct PlaybackHandle {
    tx: mpsc::Sender<(u64, Vec<i16>)>,
    epoch: Arc<AtomicU64>,
    buffer: Arc<Mutex<PlaybackQueue>>,
    stats: Arc<Mutex<AudioStats>>,
}

impl PlaybackHandle {
    pub fn monitor(&self, monitor: super::monitor::Monitor) {
        if let Ok(mut q) = self.buffer.lock() {
            monitor.configure(q.rate);
            q.monitor = Some(monitor);
        }
    }
    #[cfg(test)]
    pub(crate) fn test_sink() -> (Self, mpsc::Receiver<(u64, Vec<i16>)>) {
        let (tx, rx) = mpsc::channel(8);
        (
            Self {
                tx,
                epoch: Arc::new(AtomicU64::new(0)),
                buffer: Default::default(),
                stats: Default::default(),
            },
            rx,
        )
    }
    /// Enqueue 24 kHz mono `i16` PCM audio from Gemini Live for non-blocking playback.
    pub fn send_audio(&self, samples: Vec<i16>) {
        if samples.is_empty() {
            return;
        }
        let epoch = self.epoch.load(Ordering::Acquire);
        if self.tx.try_send((epoch, samples)).is_err() {
            if let Ok(mut stats) = self.stats.lock() {
                stats.overruns += 1;
            }
        }
    }

    /// Queue an end marker behind the PCM, even if resampling is still busy.
    /// If the channel is full the normal bounded prefill still releases it.
    pub fn finish_turn(&self) {
        let _ = self
            .tx
            .try_send((self.epoch.load(Ordering::Acquire), Vec::new()));
    }

    /// Immediately flush any queued/pending playback audio (e.g. on barge-in or source switch).
    pub fn flush(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut buf) = self.buffer.lock() {
            buf.clear();
        }
        if let Ok(mut s) = self.stats.lock() {
            s.queue_size = 0;
        }
    }

    #[allow(dead_code)]
    pub fn stats(&self) -> AudioStats {
        self.stats.lock().map(|s| s.clone()).unwrap_or_default()
    }
}

/// Start non-blocking audio playback on the default (or selected) speaker device.
pub fn start_audio_output_with_device(
    device_name: Option<&str>,
) -> Result<(cpal::Stream, PlaybackHandle)> {
    let host = cpal::default_host();
    let device =
        match device_name.filter(|n| !n.trim().is_empty() && !n.eq_ignore_ascii_case("Default")) {
            Some(name) => {
                anyhow::ensure!(
                    !super::devices::is_virtual_audio_device(name),
                    "Choose a physical speaker or headphones for local playback"
                );
                super::devices::find_device_by_name(name, false)?
            }
            None => super::devices::select_best_physical_output(&host)?,
        };

    start_playback_on_device(device, true, None)
}

/// Shared non-blocking bounded queue playback setup for both physical speakers and virtual output.
pub(crate) fn start_playback_on_device(
    device: cpal::Device,
    track_last_played: bool,
    reference: Option<super::echo::Reference>,
) -> Result<(cpal::Stream, PlaybackHandle)> {
    let config = device.default_output_config()?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    let sample_format = config.sample_format();

    let (tx, mut rx) = mpsc::channel::<(u64, Vec<i16>)>(64);
    let buffer = Arc::new(Mutex::new(PlaybackQueue {
        rate: sample_rate,
        reference: reference.map(|r| (r, sample_rate as usize)),
        ..Default::default()
    }));
    let epoch = Arc::new(AtomicU64::new(0));
    let stats = Arc::new(Mutex::new(AudioStats::default()));

    let handle = PlaybackHandle {
        tx,
        epoch: epoch.clone(),
        buffer: buffer.clone(),
        stats: stats.clone(),
    };

    let buffer_bg = buffer.clone();
    let epoch_bg = epoch.clone();
    let stats_bg = stats.clone();

    tokio::spawn(async move {
        let max_queue_samples = (sample_rate as usize).saturating_mul(12).max(48_000);

        while let Some((chunk_epoch, chunk)) = rx.recv().await {
            if chunk_epoch != epoch_bg.load(Ordering::Acquire) {
                continue;
            }

            // send_audio rejects empty chunks, reserving them for finish_turn.
            if chunk.is_empty() {
                if let Ok(mut queue) = buffer_bg.lock() {
                    if chunk_epoch == epoch_bg.load(Ordering::Acquire) {
                        queue.completed = queue.samples.len();
                    }
                }
                continue;
            }
            let resampled = resample_mono_i16(&chunk, GEMINI_OUTPUT_RATE, sample_rate);
            if resampled.is_empty() {
                continue;
            }

            // Re-check epoch after resampling in case flush happened concurrently
            if chunk_epoch != epoch_bg.load(Ordering::Acquire) {
                continue;
            }

            if let Ok(mut buf) = buffer_bg.lock() {
                if chunk_epoch != epoch_bg.load(Ordering::Acquire) {
                    continue;
                }
                if buf.samples.len() + resampled.len() > max_queue_samples {
                    if let Ok(mut s) = stats_bg.lock() {
                        s.overruns += 1;
                    }
                    let excess = (buf.samples.len() + resampled.len()) - max_queue_samples;
                    let drain_count = excess.min(buf.samples.len());
                    buf.completed = buf.completed.saturating_sub(drain_count);
                    buf.samples.drain(0..drain_count);
                }
                let skip = resampled.len().saturating_sub(max_queue_samples);
                buf.samples.extend(resampled.into_iter().skip(skip));
                if let Ok(mut s) = stats_bg.lock() {
                    s.queue_size = buf.samples.len();
                }
            }
        }
    });

    let target = sample_rate as usize * 160 / 1000;
    let config: cpal::StreamConfig = config.into();
    let stream = match sample_format {
        cpal::SampleFormat::F32 => build_stream::<f32>(
            &device,
            &config,
            channels,
            target,
            track_last_played,
            buffer,
            stats,
        )?,
        cpal::SampleFormat::I16 => build_stream::<i16>(
            &device,
            &config,
            channels,
            target,
            track_last_played,
            buffer,
            stats,
        )?,
        other => anyhow::bail!("Unsupported output audio format: {:?}", other),
    };
    stream.play()?;
    Ok((stream, handle))
}

fn build_stream<T: cpal::SizedSample + cpal::FromSample<i16>>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    target: usize,
    physical: bool,
    buffer: Arc<Mutex<PlaybackQueue>>,
    stats: Arc<Mutex<AudioStats>>,
) -> Result<cpal::Stream, cpal::BuildStreamError> {
    device.build_output_stream(
        config,
        move |data: &mut [T], _| {
            let mut queue = buffer.lock().unwrap_or_else(|e| e.into_inner());
            let playing = queue.playing;
            let count = queue.render(data, channels, target, physical);
            let remaining = queue.samples.len();
            drop(queue);
            if let Ok(mut s) = stats.try_lock() {
                if playing && count < data.len() / channels {
                    s.underruns += 1;
                }
                s.samples_written += count;
                s.queue_size = remaining;
            }
        },
        |err| eprintln!("[ERROR] Audio playback: {}", err),
        None,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_playback_handle_flush_clears_buffer_and_advances_epoch() {
        let (tx, mut rx) = mpsc::channel(64);
        let buffer = Arc::new(Mutex::new(PlaybackQueue {
            samples: VecDeque::from([100, 200, 300]),
            ..Default::default()
        }));
        let epoch = Arc::new(AtomicU64::new(0));
        let stats = Arc::new(Mutex::new(AudioStats {
            queue_size: 3,
            ..Default::default()
        }));

        let handle = PlaybackHandle {
            tx,
            epoch: epoch.clone(),
            buffer: buffer.clone(),
            stats,
        };

        handle.send_audio(vec![1, 2, 3]);
        assert_eq!(handle.stats().queue_size, 3);

        handle.flush();
        assert_eq!(handle.stats().queue_size, 0);
        assert!(buffer.lock().unwrap().samples.is_empty());
        assert_eq!(epoch.load(Ordering::Acquire), 1);

        let (sent_epoch, _) = rx.try_recv().expect("chunk should have been queued");
        assert!(sent_epoch < epoch.load(Ordering::Acquire));
    }

    #[test]
    fn uneven_packets_render_in_order_after_prefill() {
        let mut queue = PlaybackQueue::default();
        let mut stereo = [-1i16; 4];
        queue.samples.extend([1, 2]);
        assert_eq!(queue.render(&mut stereo, 2, 6, false), 0);
        assert_eq!(stereo, [0; 4]);
        queue.samples.extend([3, 4, 5, 6]);
        for first in [1, 3, 5] {
            assert_eq!(queue.render(&mut stereo, 2, 6, false), 2);
            assert_eq!(stereo, [first, first, first + 1, first + 1]);
        }
        assert_eq!(queue.render(&mut stereo, 2, 6, false), 0);
        queue.samples.extend([7, 8]);
        assert_eq!(queue.render(&mut stereo, 2, 6, false), 0);
        queue.clear();
        assert!(queue.samples.is_empty());
        assert_eq!(queue.waited, 0);
    }

    #[test]
    fn simulated_late_packets_do_not_break_continuous_speech() {
        // 48 kHz output, 10 ms callbacks and 80 ms packets arriving in bursts.
        let mut queue = PlaybackQueue::default();
        let mut rendered = Vec::new();
        let mut frame = [0i16; 480];
        let arrivals = [0, 7, 18, 28, 36, 42, 54, 60];
        let mut started = false;
        for tick in 0..80 {
            if let Some(i) = arrivals.iter().position(|&time| time == tick) {
                queue
                    .samples
                    .extend(std::iter::repeat_n(i as i16 + 1, 3840));
            }
            let n = queue.render(&mut frame, 1, 7680, false);
            if n > 0 {
                started = true;
            }
            if started && rendered.len() < arrivals.len() * 3840 {
                assert_eq!(n, 480, "gap at tick {tick}");
            }
            rendered.extend_from_slice(&frame[..n]);
        }
        let expected: Vec<i16> = (1..=8).flat_map(|v| std::iter::repeat_n(v, 3840)).collect();
        assert_eq!(rendered, expected);
    }

    #[test]
    fn protected_playback_bridges_a_late_burst_and_releases_short_turns() {
        let mut queue = PlaybackQueue {
            rate: 48000,
            monitor: Some(Default::default()),
            ..Default::default()
        };
        // Simulated output must not pause concurrent microphone tests via the physical speaker clock.
        let mut frame = [0i16; 480];
        // 400 ms arrive immediately, then a 550 ms delivery stall.
        queue.samples.extend(std::iter::repeat_n(1, 19200));
        for _ in 0..55 {
            assert_eq!(queue.render(&mut frame, 1, 7680, false), 0);
        }
        queue.samples.extend(std::iter::repeat_n(2, 24000));
        for i in 0..90 {
            if i == 60 {
                queue.completed = queue.samples.len();
            }
            assert_eq!(queue.render(&mut frame, 1, 7680, false), 480);
            assert_eq!(frame, [if i < 40 { 1 } else { 2 }; 480]);
        }
        queue.samples.extend([3; 320]);
        assert_eq!(queue.render(&mut frame, 1, 7680, false), 0);
        queue.completed = queue.samples.len();
        assert_eq!(queue.render(&mut frame, 1, 7680, false), 320);
        assert_eq!(queue.completed, 0);
        assert_eq!(&frame[..320], &[3; 320]);
        assert_eq!(&frame[320..], &[0; 160]);
    }

    #[test]
    fn short_reply_plays_after_bounded_wait() {
        let mut queue = PlaybackQueue::default();
        queue.samples.push_back(16384);
        let mut mono = [0f32; 2];
        for _ in 0..3 {
            assert_eq!(queue.render(&mut mono, 1, 6, false), 0);
        }
        assert_eq!(queue.render(&mut mono, 1, 6, false), 1);
        assert_eq!(mono, [0.5, 0.]);
    }
}
