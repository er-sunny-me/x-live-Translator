// Windows WASAPI Loopback Capture using cpal
// This is a simplified implementation that uses cpal's loopback support
// For production, consider using direct WASAPI for more control

use anyhow::Result;
use cpal::traits::DeviceTrait;
use tokio::sync::broadcast;

#[cfg(windows)]
pub fn start_wasapi_loopback(
    _tx: broadcast::Sender<Vec<i16>>,
    device_name: Option<String>,
) -> Result<()> {
    use cpal::traits::HostTrait;

    std::thread::spawn(move || {
        let host = cpal::default_host();

        // On Windows, we need to capture from a loopback device
        // For now, we'll use the default output device as a proxy
        // Note: True WASAPI loopback requires platform-specific code

        let device = if let Some(name) = device_name {
            // Try to find device by name
            match find_output_device_by_name(&host, &name) {
                Ok(d) => d,
                Err(e) => {
                    eprintln!("[ERROR] Failed to find device '{}': {}", name, e);
                    eprintln!("[FALLBACK] Using default output device for loopback");
                    match host.default_output_device() {
                        Some(d) => d,
                        None => {
                            eprintln!("[ERROR] No default output device found");
                            return;
                        }
                    }
                }
            }
        } else {
            match host.default_output_device() {
                Some(d) => d,
                None => {
                    eprintln!("[ERROR] No default output device found");
                    return;
                }
            }
        };

        if let Ok(name) = device.name() {
            println!("System Audio Capture: Using device: {}", name);
        }

        // Get default input config (we'll use this as a template)
        let config = match device.default_output_config() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("[ERROR] Failed to get device config: {}", e);
                return;
            }
        };

        let sample_rate = config.sample_rate().0;
        let channels = config.channels();
        let sample_format = config.sample_format();

        println!(
            "System Audio Capture: {}Hz, {} channels, {:?} format",
            sample_rate, channels, sample_format
        );

        let tx = _tx.clone();
        let target_rate = 16000.0;
        let ratio = sample_rate as f32 / target_rate;

        let stream = match sample_format {
            cpal::SampleFormat::F32 => device.build_input_stream(
                &config.into(),
                move |data: &[f32], _: &_| {
                    let mut pcm = Vec::with_capacity(data.len() / channels as usize);
                    for chunk in data.chunks(channels as usize) {
                        let sum: f32 = chunk.iter().sum();
                        let mono = sum / channels as f32;
                        let sample = (mono * i16::MAX as f32).clamp(-i16::MAX as f32, i16::MAX as f32) as i16;
                        pcm.push(sample);
                    }
                    let mut resampled = Vec::new();
                    let mut index = 0.0;
                    while (index as usize) < pcm.len() {
                        resampled.push(pcm[index as usize]);
                        index += ratio;
                    }
                    
                    let mut drop = false;
                    if let Ok(dur) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
                        let now = dur.as_millis() as u64;
                        let last = crate::audio::LAST_PLAYED.load(std::sync::atomic::Ordering::Relaxed);
                        if now.saturating_sub(last) < 500 {
                            drop = true;
                        }
                    }

                    if !drop && !resampled.is_empty() {
                        let _ = tx.send(resampled);
                    }
                },
                |err| eprintln!("[ERROR] System Audio Capture: {}", err),
                None,
            ),
            cpal::SampleFormat::I16 => device.build_input_stream(
                &config.into(),
                move |data: &[i16], _: &_| {
                    let mut pcm = Vec::with_capacity(data.len() / channels as usize);
                    for chunk in data.chunks(channels as usize) {
                        let sum: i32 = chunk.iter().map(|&s| s as i32).sum();
                        let mono = (sum / channels as i32) as i16;
                        pcm.push(mono);
                    }
                    let mut resampled = Vec::new();
                    let mut index = 0.0;
                    while (index as usize) < pcm.len() {
                        resampled.push(pcm[index as usize]);
                        index += ratio;
                    }

                    let mut drop = false;
                    if let Ok(dur) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
                        let now = dur.as_millis() as u64;
                        let last = crate::audio::LAST_PLAYED.load(std::sync::atomic::Ordering::Relaxed);
                        if now.saturating_sub(last) < 500 {
                            drop = true;
                        }
                    }

                    if !drop && !resampled.is_empty() {
                        let _ = tx.send(resampled);
                    }
                },
                |err| eprintln!("[ERROR] System Audio Capture: {}", err),
                None,
            ),
            _ => {
                eprintln!("[ERROR] Unsupported audio format for system audio capture");
                return;
            }
        };

        if let Ok(stream) = stream {
            use cpal::traits::StreamTrait;
            if let Err(e) = stream.play() {
                eprintln!("[ERROR] Failed to play system audio capture stream: {}", e);
                return;
            }
            // Keep thread alive while capturing
            loop {
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        } else if let Err(e) = stream {
            eprintln!("[ERROR] Failed to build system audio capture stream: {}", e);
        }
    });

    Ok(())
}

#[cfg(windows)]
fn find_output_device_by_name(host: &cpal::Host, target_name: &str) -> Result<cpal::Device> {
    use cpal::traits::HostTrait;

    let devices = host.output_devices()?;
    for device in devices {
        if let Ok(name) = device.name() {
            if name.contains(target_name) {
                return Ok(device);
            }
        }
    }
    anyhow::bail!("Device '{}' not found", target_name)
}

// Non-Windows stub
#[cfg(not(windows))]
pub fn start_wasapi_loopback(
    _tx: tokio::sync::broadcast::Sender<Vec<i16>>,
    _device_name: Option<String>,
) -> anyhow::Result<()> {
    anyhow::bail!("WASAPI loopback is only available on Windows")
}
