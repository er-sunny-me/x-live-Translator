use anyhow::Result;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use tokio::sync::broadcast;

pub fn start_audio_input(tx: broadcast::Sender<Vec<i16>>) -> Result<cpal::Stream> {
    start_audio_input_with_device(tx, None)
}

pub fn start_audio_input_with_device(
    tx: broadcast::Sender<Vec<i16>>,
    device_name: Option<&str>,
) -> Result<cpal::Stream> {
    let host = cpal::default_host();
    
    let device = if let Some(name) = device_name {
        // Try to find device by name
        super::devices::find_device_by_name(name, true)?
    } else {
        // Use default or look for noise-cancelling
        let mut selected_device = host.default_input_device();
        if let Ok(devices) = host.input_devices() {
            for device in devices {
                if let Ok(dev_name) = device.name() {
                    if dev_name.to_lowercase().contains("noise") {
                        selected_device = Some(device);
                        break;
                    }
                }
            }
        }
        selected_device.ok_or_else(|| anyhow::anyhow!("No input device found"))?
    };
    let config = device.default_input_config()?;
    let sample_rate = config.sample_rate().0;
    let channels = config.channels();
    let sample_format = config.sample_format();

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
                    let sample =
                        (mono * i16::MAX as f32).clamp(-i16::MAX as f32, i16::MAX as f32) as i16;
                    pcm.push(sample);
                }
                let mut resampled = Vec::new();
                let mut index = 0.0;
                while (index as usize) < pcm.len() {
                    resampled.push(pcm[index as usize]);
                    index += ratio;
                }
                if !resampled.is_empty() {
                    let _ = tx.send(resampled);
                }
            },
            |err| eprintln!("[ERROR] Microphone: {}", err),
            None,
        )?,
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
                if !resampled.is_empty() {
                    let _ = tx.send(resampled);
                }
            },
            |err| eprintln!("[ERROR] Microphone: {}", err),
            None,
        )?,
        _ => anyhow::bail!("Unsupported audio format"),
    };

    stream.play()?;
    Ok(stream)
}
