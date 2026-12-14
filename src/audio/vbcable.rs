//! VB-CABLE carries translated microphone speech to a call. Windows capture
//! and local playback use physical devices independently of this route.
use super::output::{start_playback_on_device, PlaybackHandle};
use anyhow::Result;
use cpal::traits::{DeviceTrait, HostTrait};

#[derive(Debug, PartialEq, Eq)]
pub struct Route {
    pub render: String,
    pub capture: String,
}

// Some releases expose "Speakers" as the stereo endpoint alongside a
// multichannel one. Never select a generic device just because it says cable.
fn rank(name: &str) -> Option<u8> {
    let n = name.trim().to_ascii_lowercase();
    if n == "cable input" || n == "cable input (vb-audio virtual cable)" {
        Some(0)
    } else if n == "speakers (vb-audio virtual cable)" {
        Some(1)
    } else if n == "cable in 16 ch" || n == "cable in 16 ch (vb-audio virtual cable)" {
        Some(2)
    } else {
        None
    }
}

fn select(
    outputs: impl Iterator<Item = String>,
    mut inputs: impl Iterator<Item = String>,
) -> Result<Route> {
    let render = outputs
        .filter_map(|name| rank(&name).map(|priority| (priority, name)))
        .min_by_key(|(priority, _)| *priority)
        .map(|(_, name)| name)
        .ok_or_else(|| anyhow::anyhow!("VB-CABLE playback device unavailable"))?;
    let capture = inputs
        .find(|n| {
            n.trim()
                .eq_ignore_ascii_case("CABLE Output (VB-Audio Virtual Cable)")
                || n.trim().eq_ignore_ascii_case("CABLE Output")
        })
        .ok_or_else(|| anyhow::anyhow!("VB-CABLE recording device (CABLE Output) unavailable"))?;
    Ok(Route { render, capture })
}

pub fn detect() -> Result<Route> {
    let host = cpal::default_host();
    select(
        host.output_devices()?.filter_map(|d| d.name().ok()),
        host.input_devices()?.filter_map(|d| d.name().ok()),
    )
}

pub fn start(reference: Option<super::echo::Reference>) -> Result<(cpal::Stream, PlaybackHandle)> {
    // Re-resolve on each Start so a removed cable never falls back to a speaker.
    let route = detect()?;
    let device = super::devices::find_device_by_name(&route.render, false)?;
    let stream = start_playback_on_device(device, false, reference)?;
    crate::logger::log_line(
        "AUDIO",
        &format!("VB-CABLE outbound: {} -> {}", route.render, route.capture),
    );
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use super::*;
    const OUTPUT: &str = "CABLE Output (VB-Audio Virtual Cable)";
    const STEREO: &str = "Speakers (VB-Audio Virtual Cable)";
    const MULTI: &str = "CABLE In 16 Ch (VB-Audio Virtual Cable)";
    fn pick(outputs: &[&str], inputs: &[&str]) -> Result<Route> {
        select(
            outputs.iter().map(|s| s.to_string()),
            inputs.iter().map(|s| s.to_string()),
        )
    }

    #[test]
    fn prefers_stereo_and_requires_both_endpoints() {
        assert_eq!(pick(&[MULTI, STEREO], &[OUTPUT]).unwrap().render, STEREO);
        assert_eq!(
            pick(&[STEREO, "CABLE Input"], &[OUTPUT]).unwrap().render,
            "CABLE Input"
        );
        assert!(pick(&[STEREO], &["Microphone (Realtek)"]).is_err());
        assert!(pick(
            &[
                "Speakers (Other Virtual Microphone)",
                OUTPUT,
                "CABLE Input (other)"
            ],
            &[OUTPUT]
        )
        .is_err());
        assert!(pick(&["Speakers (Realtek)"], &[OUTPUT]).is_err());
    }
}

/// Local hardware check. Disconnect calls before using this ignored test.
#[cfg(windows)]
#[tokio::test]
#[ignore = "plays a 4 second noise probe into VB-CABLE"]
async fn check_vbcable_signal() -> Result<()> {
    use cpal::traits::StreamTrait;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;
    let route = detect()?;
    println!("Call route: {route:?}");
    let device = super::devices::find_device_by_name(&route.render, false)?;
    let mic = super::devices::find_device_by_name(&route.capture, true)?;
    let render_rate = device.default_output_config()?.sample_rate().0 as usize;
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

    if let Some(ms) = lead {
        stream.play()?;
        tokio::time::sleep(Duration::from_millis(ms)).await;
    }
    let refs = super::echo::EchoReferences::default();
    let (_output, handle) = start(Some(refs.virtual_output))?;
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
    let initial = 36000;
    handle.send_audio(signal[..initial].to_vec());
    for packet in signal[initial..].chunks(2400) {
        tokio::time::sleep(Duration::from_millis(90)).await;
        handle.send_audio(packet.to_vec());
    }
    handle.finish_turn();
    tokio::time::sleep_until(start + Duration::from_millis(4450)).await;
    drop(stream);
    let capture = capture.lock().unwrap();
    let levels: Vec<_> = capture
        .chunks_exact(rate / 100)
        .flat_map(|block| {
            (0..10).map(move |i| &block[i * block.len() / 10..(i + 1) * block.len() / 10])
        })
        .map(|frame| {
            ((frame.iter().map(|v| v * v).sum::<f32>() / frame.len() as f32).sqrt() * 10000.) as u32
        })
        .collect();
    let floor = levels.iter().take(100).max().copied().unwrap_or(0);
    println!(
        "capture_lead_ms={lead:?}, idle peak {floor}, nonzero ms per 500ms block: {:?}",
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
        stats.samples_written == render_rate * 4 && stats.overruns == 0,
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
    let onset = first * rate / 1000;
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
    // A resampling cable may introduce a constant sub-sample delay. Estimate
    // one offset on the first 100 ms only and hold it for the entire probe.
    // Never re-align individual blocks, which could hide skips or repetitions.
    let shifted = |n: usize, delta: i32| -> Vec<i16> {
        (0..n)
            .map(|i| {
                let neighbor = if delta < 0 {
                    i.saturating_sub(1)
                } else {
                    (i + 1).min(expected.len() - 1)
                };
                let x = i32::from(expected[i]);
                (x + (i32::from(expected[neighbor]) - x) * delta.abs() / 16) as i16
            })
            .collect()
    };
    let training = block * 10;
    let delta = (-16..=16)
        .map(|d| (d, correlation(&shifted(training, d), &actual[..training])))
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap()
        .0;
    let aligned = shifted(expected.len(), delta);
    println!("Global fractional offset {delta}/16 sample, full signal correlation raw {:.5}, aligned {:.5}",
        correlation(&expected, actual), correlation(&aligned, actual));
    let worst = aligned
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
