use anyhow::Result;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};
use std::collections::VecDeque;
use tokio::sync::mpsc;

/// Audio statistics for monitoring
#[derive(Debug, Clone, Default)]
pub struct AudioStats {
    pub underruns: usize,
    pub overruns: usize,
    pub queue_size: usize,
    pub samples_written: usize,
}

pub fn start_virtual_output(
    device_name: &str,
) -> Result<(cpal::Stream, mpsc::UnboundedSender<Vec<i16>>, Arc<Mutex<AudioStats>>)> {
    let host = cpal::default_host();

    // Find VB-CABLE device
    let device = find_virtual_device(&host, device_name)?;

    if let Ok(name) = device.name() {
        println!("✓ Virtual Output: {}", name);
    }

    let config = device.default_output_config()?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels();
    let sample_format = config.sample_format();

    println!(
        "  Format: {}Hz, {} channels, {:?}",
        sample_rate, channels, sample_format
    );

    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<i16>>();
    
    // Use VecDeque for efficient queue operations (like Python's queue.Queue)
    let buffer = Arc::new(Mutex::new(VecDeque::new()));
    let buffer_clone = buffer.clone();
    
    // Audio statistics
    let stats = Arc::new(Mutex::new(AudioStats::default()));
    let stats_clone = stats.clone();
    
    // Pre-fill buffer with 2 blocks of silence (like Python code)
    // This prevents initial underruns
    {
        let mut buf = buffer.lock().unwrap();
        let prefill_size = 2048 * 2; // 2 blocks
        for _ in 0..prefill_size {
            buf.push_back(0i16);
        }
    }

    // Background task to receive chunks and resample to device rate
    tokio::spawn(async move {
        let target_rate = sample_rate as f32;
        let source_rate = 24000.0; // Gemini outputs 24kHz
        let ratio = source_rate / target_rate;
        
        const MAX_QUEUE_SIZE: usize = 48000 * 2; // 2 seconds max buffer

        while let Some(chunk) = rx.recv().await {
            // Simple linear resampling
            let mut resampled = Vec::new();
            let mut index = 0.0;
            while (index as usize) < chunk.len() {
                resampled.push(chunk[index as usize]);
                index += ratio;
            }
            
            if let Ok(mut buf) = buffer_clone.lock() {
                // Check for queue overflow (like Python's overrun detection)
                if buf.len() + resampled.len() > MAX_QUEUE_SIZE {
                    if let Ok(mut s) = stats_clone.lock() {
                        s.overruns += 1;
                    }
                    // Drop oldest data to prevent unbounded growth
                    let excess = (buf.len() + resampled.len()) - MAX_QUEUE_SIZE;
                    buf.drain(0..excess);
                }
                
                buf.extend(resampled);
                
                // Update queue size stat
                if let Ok(mut s) = stats_clone.lock() {
                    s.queue_size = buf.len();
                }
            }
        }
    });

    let stats_output = stats.clone();
    
    let stream = match sample_format {
        cpal::SampleFormat::F32 => {
            let stats_f32 = stats_output.clone();
            device.build_output_stream(
                &config.into(),
                move |data: &mut [f32], _: &_| {
                    let mut buf = buffer.lock().unwrap();
                    let frames = data.len() / channels as usize;
                    let to_read = frames.min(buf.len());

                    if to_read > 0 {
                        if let Ok(dur) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
                            crate::audio::LAST_PLAYED.store(dur.as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
                        }
                    }

                    // Detect underrun (like Python code)
                    if to_read < frames {
                        if let Ok(mut s) = stats_f32.lock() {
                            s.underruns += 1;
                        }
                    }

                    let mut data_idx = 0;
                    for _ in 0..to_read {
                        if let Some(sample_i16) = buf.pop_front() {
                            let sample = sample_i16 as f32 / i16::MAX as f32;
                            for _ in 0..channels {
                                data[data_idx] = sample;
                                data_idx += 1;
                            }
                        }
                    }
                    
                    // Fill remaining with silence
                    for i in (to_read * channels as usize)..data.len() {
                        data[i] = 0.0;
                    }
                    
                    // Update stats
                    if let Ok(mut s) = stats_f32.lock() {
                        s.samples_written += to_read;
                        s.queue_size = buf.len();
                    }
                },
                |err| eprintln!("❌ Virtual Output Error: {}", err),
                None,
            )?
        },
        cpal::SampleFormat::I16 => {
            let stats_i16 = stats_output.clone();
            device.build_output_stream(
                &config.into(),
                move |data: &mut [i16], _: &_| {
                    let mut buf = buffer.lock().unwrap();
                    let frames = data.len() / channels as usize;
                    let to_read = frames.min(buf.len());

                    if to_read > 0 {
                        if let Ok(dur) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
                            crate::audio::LAST_PLAYED.store(dur.as_millis() as u64, std::sync::atomic::Ordering::Relaxed);
                        }
                    }

                    // Detect underrun
                    if to_read < frames {
                        if let Ok(mut s) = stats_i16.lock() {
                            s.underruns += 1;
                        }
                    }

                    let mut data_idx = 0;
                    for _ in 0..to_read {
                        if let Some(sample) = buf.pop_front() {
                            for _ in 0..channels {
                                data[data_idx] = sample;
                                data_idx += 1;
                            }
                        }
                    }
                    
                    // Fill remaining with silence
                    for i in (to_read * channels as usize)..data.len() {
                        data[i] = 0;
                    }
                    
                    // Update stats
                    if let Ok(mut s) = stats_i16.lock() {
                        s.samples_written += to_read;
                        s.queue_size = buf.len();
                    }
                },
                |err| eprintln!("❌ Virtual Output Error: {}", err),
                None,
            )?
        },
        _ => anyhow::bail!("Unsupported output audio format"),
    };

    stream.play()?;
    Ok((stream, tx, stats))
}

fn find_virtual_device(host: &cpal::Host, target_name: &str) -> Result<cpal::Device> {
    let devices = host.output_devices()?;

    for device in devices {
        if let Ok(name) = device.name() {
            // Check if device name contains target (e.g., "CABLE Input")
            if name.to_lowercase().contains(&target_name.to_lowercase()) {
                return Ok(device);
            }
        }
    }

    anyhow::bail!(
        "Virtual device '{}' not found. Please install VB-CABLE: https://vb-audio.com/Cable/",
        target_name
    )
}
