use anyhow::Result;
use cpal::traits::{DeviceTrait, HostTrait};

use super::output::{start_playback_on_device, PlaybackHandle};
use super::virtual_driver_manager::KNOWN_VIRTUAL_MIC_KEYWORDS;

/// Opens an output stream targeting the configured virtual microphone render
/// endpoint (e.g. a bundled SysVAD virtual audio device), or auto-detects an
/// installed virtual mic endpoint when `device_name` is `None`.
pub fn start_virtual_output(
    device_name: Option<&str>,
    reference: Option<super::echo::Reference>,
) -> Result<(cpal::Stream, PlaybackHandle)> {
    let host = cpal::default_host();
    let device = find_virtual_render_device(&host, device_name)?;

    if let Ok(name) = device.name() {
        crate::logger::log_line("AUDIO", &format!("Virtual Mic Output: {}", name));
    }

    // Only the mic guard tracks virtual playback. Keep system capture running.
    start_playback_on_device(device, false, reference)
}

fn find_virtual_render_device(
    host: &cpal::Host,
    device_name: Option<&str>,
) -> Result<cpal::Device> {
    let custom = device_name.map(str::trim).filter(|n| {
        !n.is_empty() && !n.eq_ignore_ascii_case("Auto") && !n.eq_ignore_ascii_case("Default")
    });

    if let Some(target) = custom {
        return super::devices::find_device_by_name(target, false);
    }

    let devices = host.output_devices()?;
    for device in devices {
        if let Ok(name) = device.name() {
            let lower = name.to_lowercase();
            if KNOWN_VIRTUAL_MIC_KEYWORDS
                .iter()
                .any(|kw| lower.contains(kw))
            {
                return Ok(device);
            }
        }
    }

    anyhow::bail!(
        "No virtual microphone audio device detected. Install the virtual mic driver in Settings or disable Virtual Mic Mode."
    )
}

/// Hardware check. Only run with calls muted, using the Xtranslate endpoints.
#[cfg(windows)]
#[tokio::test]
#[ignore = "sends short test noise to the virtual microphone"]
async fn check_virtual_mic_signal() -> Result<()> {
    use cpal::traits::StreamTrait;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    let cfg = crate::config::Config::load()?;
    anyhow::ensure!(
        cfg.mic_output() == crate::config::MicOutput::VirtualMic,
        "Virtual mic route is disabled"
    );
    let host = cpal::default_host();
    let device = find_virtual_render_device(&host, cfg.virtual_mic_device.as_deref())?;
    let name = device.name()?;
    anyhow::ensure!(
        name.to_lowercase()
            .contains("x-live-translator virtual microphone"),
        "Unexpected output"
    );
    let mic = host
        .input_devices()?
        .find(|dev| {
            dev.name().is_ok_and(|n| {
                n.to_lowercase()
                    .contains("x-live-translator virtual microphone")
            })
        })
        .ok_or_else(|| anyhow::anyhow!("Missing virtual capture endpoint"))?;
    let format = mic.default_input_config()?;
    let rate = format.sample_rate().0 as usize;
    let ch = format.channels() as usize;
    println!(
        "Virtual render {:?}, virtual capture {:?}",
        device.default_output_config()?,
        format
    );
    let capture = Arc::new(Mutex::new(Vec::new()));
    let copy = capture.clone();
    let stream = mic.build_input_stream(
        &format.into(),
        move |data: &[f32], _| {
            copy.lock()
                .unwrap()
                .extend(data.iter().step_by(ch).copied());
        },
        |e| eprintln!("capture error: {e}"),
        None,
    )?;
    let lead = std::env::var("XLATE_CAPTURE_FIRST")
        .ok()
        .map(|s| s.parse::<u64>().unwrap_or(80));
    let incoming = std::env::var_os("XLATE_TEST_INCOMING").is_some();
    if let Some(ms) = lead {
        stream.play()?;
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }
    let refs = super::echo::EchoReferences::default();
    let (_output, handle) = start_playback_on_device(device, false, Some(refs.virtual_output))?;
    if incoming {
        // Exercise the incoming prefill on the same isolated endpoint.
        handle.monitor(super::monitor::Monitor::default());
    }
    if lead.is_none() {
        stream.play()?;
    }
    tokio::time::sleep(Duration::from_millis(250)).await;
    // Continuous non-musical probe. Check for dropouts inside a reply, not just
    // whether the endpoints can deliver a short sound.
    let mut seed = 73u32;
    let signal: Vec<i16> = (0..24_000 * 4)
        .map(|i| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 16) as i16 / [16, 8, 32, 8][i / 24000]
        })
        .collect();
    let start = tokio::time::Instant::now();
    let initial = if incoming {
        handle.send_audio(signal[..9600].to_vec());
        tokio::time::sleep(Duration::from_millis(550)).await;
        handle.send_audio(signal[9600..21600].to_vec());
        21600
    } else {
        handle.send_audio(signal[..36000].to_vec());
        36000
    };
    for packet in signal[initial..].chunks(2400) {
        tokio::time::sleep(Duration::from_millis(90)).await;
        handle.send_audio(packet.to_vec());
    }
    handle.finish_turn();
    tokio::time::sleep_until(start + Duration::from_millis(if incoming { 4900 } else { 4350 }))
        .await;
    drop(stream);
    let capture = capture.lock().unwrap();
    let levels: Vec<_> = capture
        .chunks_exact(rate / 1000)
        .map(|frame| {
            ((frame.iter().map(|v| v * v).sum::<f32>() / frame.len() as f32).sqrt() * 10000.) as u32
        })
        .collect();
    let floor = levels.iter().take(100).max().copied().unwrap_or(0);
    println!(
        "incoming={incoming}, capture_lead_ms={lead:?}, idle peak {floor}, nonzero ms per 500ms block: {:?}",
        levels
            .chunks(500)
            .map(|b| b.iter().filter(|&&v| v > 10).count())
            .collect::<Vec<_>>()
    );
    let threshold = 10;
    let first = levels
        .iter()
        .position(|&v| v > threshold)
        .ok_or_else(|| anyhow::anyhow!("No virtual signal"))?;
    let last = levels.iter().rposition(|&v| v > threshold).unwrap();
    let mut gaps = Vec::new();
    let mut gap = 0;
    for (i, &level) in levels[first..=last].iter().enumerate() {
        if level <= threshold {
            gap += 1;
        } else if gap > 0 {
            gaps.push((i - gap, gap));
            gap = 0;
        }
    }
    let stats = handle.stats();
    println!("rendered {} frames, captured {} frames, active span {} ms, interior gaps (offset ms, length ms) {:?}, queue overruns {}",stats.samples_written,capture.len(),last-first+1,&gaps[..gaps.len().min(12)],stats.overruns);
    anyhow::ensure!(
        stats.samples_written == rate * 4 && stats.overruns == 0,
        "Output lost samples"
    );
    anyhow::ensure!(
        (3995..=4005).contains(&(last - first + 1)) && gaps.is_empty(),
        "Virtual driver delivered discontinuous audio"
    );
    // Silence detection alone misses replayed or skipped DMA slots. Align
    // the probe once, then verify each consecutive 10 ms of captured noise.
    let expected = super::resample::resample_mono_i16(&signal, 24_000, rate as u32);
    let block = rate / 100;
    let correlation = |a: &[i16], b: &[f32]| {
        let (mut xx, mut xy, mut yy) = (0., 0., 0.);
        for (&x, &y) in a.iter().zip(b) {
            let (x, y) = (f64::from(x), f64::from(y));
            xx += x * x;
            xy += x * y;
            yy += y * y;
        }
        xy / (xx * yy).sqrt().max(1e-12)
    };
    let onset = first * (rate / 1000);
    let start = (onset.saturating_sub(block)..=onset + block)
        .filter_map(|i| {
            Some((
                i,
                correlation(&expected[..block], capture.get(i..i + block)?),
            ))
        })
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
        .0;
    let actual = capture
        .get(start..start + expected.len())
        .ok_or_else(|| anyhow::anyhow!("Truncated signal"))?;
    let worst = expected
        .chunks_exact(block)
        .zip(actual.chunks_exact(block))
        .enumerate()
        .map(|(i, (x, y))| (i, correlation(x, y)))
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
    println!("Lowest correlation {:.4} at {} ms", worst.1, worst.0 * 10);
    anyhow::ensure!(worst.1 > 0.9, "Reordered, missing or distorted audio");
    Ok(())
}
