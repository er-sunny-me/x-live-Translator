use anyhow::Result;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

pub fn start_audio_output() -> Result<(cpal::Stream, mpsc::UnboundedSender<Vec<i16>>)> {
    start_audio_output_with_device(None)
}

pub fn start_audio_output_with_device(device_name: Option<&str>) -> Result<(cpal::Stream, mpsc::UnboundedSender<Vec<i16>>)> {
    let host = cpal::default_host();
    let device = if let Some(name) = device_name {
        super::devices::find_device_by_name(name, false)?
    } else {
        host.default_output_device()
            .ok_or_else(|| anyhow::anyhow!("No default output device found"))?
    };
    let config = device.default_output_config()?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels();
    let sample_format = config.sample_format();

    let (tx, mut rx) = mpsc::unbounded_channel::<Vec<i16>>();
    let buffer = Arc::new(Mutex::new(Vec::new()));
    let buffer_clone = buffer.clone();

    // Background task to receive chunks and resample to device rate
    tokio::spawn(async move {
        let target_rate = sample_rate as f32;
        let source_rate = 24000.0;
        let ratio = source_rate / target_rate;

        while let Some(chunk) = rx.recv().await {
            let mut resampled = Vec::new();
            let mut index = 0.0;
            while (index as usize) < chunk.len() {
                resampled.push(chunk[index as usize]);
                index += ratio;
            }
            if let Ok(mut buf) = buffer_clone.lock() {
                buf.extend(resampled);
            }
        }
    });

    let stream = match sample_format {
        cpal::SampleFormat::F32 => device.build_output_stream(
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

                let mut data_idx = 0;
                for i in 0..to_read {
                    let sample = buf[i] as f32 / i16::MAX as f32;
                    for _ in 0..channels {
                        data[data_idx] = sample;
                        data_idx += 1;
                    }
                }
                for i in (to_read * channels as usize)..data.len() {
                    data[i] = 0.0;
                }
                buf.drain(0..to_read);
            },
            |err| eprintln!("[ERROR] Speaker: {}", err),
            None,
        )?,
        cpal::SampleFormat::I16 => device.build_output_stream(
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

                let mut data_idx = 0;
                for i in 0..to_read {
                    let sample = buf[i];
                    for _ in 0..channels {
                        data[data_idx] = sample;
                        data_idx += 1;
                    }
                }
                for i in (to_read * channels as usize)..data.len() {
                    data[i] = 0;
                }
                buf.drain(0..to_read);
            },
            |err| eprintln!("[ERROR] Speaker: {}", err),
            None,
        )?,
        _ => anyhow::bail!("Unsupported output audio format"),
    };

    stream.play()?;
    Ok((stream, tx))
}
