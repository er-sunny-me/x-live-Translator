use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::broadcast;

#[cfg(windows)]
use super::resample::{
    f32_interleaved_to_mono_i16, i16_interleaved_to_mono_i16, i32_interleaved_to_mono_i16,
    CaptureResampler,
};

const GEMINI_INPUT_RATE: u32 = 16_000;
const ECHO_SUPPRESSION_MS: u64 = 120;

/// Handle that keeps the WASAPI loopback thread running until dropped or stopped.
pub struct LoopbackHandle {
    stop_flag: Arc<AtomicBool>,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

impl LoopbackHandle {
    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.join_handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LoopbackHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Starts native Windows WASAPI loopback capture on the active default playback
/// device (or a named playback endpoint). Automatically recovers when the Windows
/// default audio device changes or is invalidated.
#[cfg(windows)]
pub fn start_wasapi_loopback(
    tx: broadcast::Sender<Vec<i16>>,
    device_name: Option<String>,
    monitor: Option<super::monitor::Monitor>,
) -> anyhow::Result<LoopbackHandle> {
    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_stop = stop_flag.clone();

    let target_name = device_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("Default"));

    let join_handle = std::thread::Builder::new()
        .name("wasapi-loopback".to_string())
        .spawn(move || {
            run_loopback_supervisor(tx, target_name, thread_stop, monitor);
        })?;

    Ok(LoopbackHandle {
        stop_flag,
        join_handle: Some(join_handle),
    })
}

#[cfg(windows)]
fn run_loopback_supervisor(
    tx: broadcast::Sender<Vec<i16>>,
    target_name: Option<String>,
    stop_flag: Arc<AtomicBool>,
    monitor: Option<super::monitor::Monitor>,
) {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let com_initialized = hr.is_ok();

    while !stop_flag.load(Ordering::Relaxed) {
        match capture_loop_once(&tx, target_name.as_deref(), &stop_flag, monitor.as_ref()) {
            Ok(()) => break, // Clean stop requested
            Err(err) => {
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                eprintln!("[WASAPI Loopback] Reconnecting after error: {}", err);
                std::thread::sleep(std::time::Duration::from_millis(400));
            }
        }
    }

    if com_initialized {
        unsafe { CoUninitialize() };
    }
}

#[cfg(windows)]
#[derive(Clone, Copy, Debug)]
enum LoopbackSampleFormat {
    F32,
    I16,
    I32,
}

#[cfg(windows)]
struct CoTaskMemGuard(*mut windows::Win32::Media::Audio::WAVEFORMATEX);

#[cfg(windows)]
impl Drop for CoTaskMemGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                windows::Win32::System::Com::CoTaskMemFree(Some(self.0 as *const _));
            }
        }
    }
}

#[cfg(windows)]
fn capture_loop_once(
    tx: &broadcast::Sender<Vec<i16>>,
    target_name: Option<&str>,
    stop_flag: &AtomicBool,
    monitor: Option<&super::monitor::Monitor>,
) -> anyhow::Result<()> {
    use windows::Win32::Media::Audio::{
        IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVE_FORMAT_PCM,
    };
    use windows::Win32::Media::KernelStreaming::{
        KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE,
    };
    use windows::Win32::Media::Multimedia::{
        KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };

    let device: IMMDevice = match target_name {
        Some(name) => match find_render_device(&enumerator, name) {
            Ok(d) => d,
            Err(e) => {
                eprintln!(
                    "[WASAPI Loopback] Device '{}' not found ({}), falling back to default physical playback device",
                    name, e
                );
                select_best_physical_render_device(&enumerator)?
            }
        },
        None => select_best_physical_render_device(&enumerator)?,
    };

    if let Ok(friendly) = get_device_friendly_name(&device) {
        crate::logger::log_line(
            "AUDIO",
            &format!("System Audio Loopback (WASAPI): {}", friendly),
        );
    }

    let audio_client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None)? };
    let fmt_ptr = unsafe { audio_client.GetMixFormat()? };
    let _fmt_guard = CoTaskMemGuard(fmt_ptr);

    let wfx: WAVEFORMATEX = unsafe { std::ptr::read_unaligned(fmt_ptr) };
    let channels = wfx.nChannels as usize;
    let sample_rate = wfx.nSamplesPerSec;
    let bits_per_sample = wfx.wBitsPerSample;
    let format_tag = wfx.wFormatTag as u32;

    let sample_format = if format_tag == WAVE_FORMAT_IEEE_FLOAT && bits_per_sample == 32 {
        LoopbackSampleFormat::F32
    } else if format_tag == WAVE_FORMAT_PCM && bits_per_sample == 16 {
        LoopbackSampleFormat::I16
    } else if format_tag == WAVE_FORMAT_PCM && bits_per_sample == 32 {
        LoopbackSampleFormat::I32
    } else if format_tag == WAVE_FORMAT_EXTENSIBLE {
        let ext: WAVEFORMATEXTENSIBLE =
            unsafe { std::ptr::read_unaligned(fmt_ptr as *const WAVEFORMATEXTENSIBLE) };
        let subformat = ext.SubFormat;
        if subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits_per_sample == 32 {
            LoopbackSampleFormat::F32
        } else if subformat == KSDATAFORMAT_SUBTYPE_PCM && bits_per_sample == 16 {
            LoopbackSampleFormat::I16
        } else if subformat == KSDATAFORMAT_SUBTYPE_PCM && bits_per_sample == 32 {
            LoopbackSampleFormat::I32
        } else {
            anyhow::bail!(
                "Unsupported WASAPI extensible format: {} bits, subformat {:?}",
                bits_per_sample,
                subformat
            );
        }
    } else {
        anyhow::bail!(
            "Unsupported WASAPI mix format: tag={}, {} bits",
            format_tag,
            bits_per_sample
        );
    };

    println!(
        "System Audio Loopback Format: {}Hz, {}ch, {:?}",
        sample_rate, channels, sample_format
    );

    // 1 second buffer duration in 100-ns units
    unsafe {
        audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK,
            10_000_000,
            0,
            fmt_ptr,
            None,
        )?;
    }

    let capture_client: IAudioCaptureClient = unsafe { audio_client.GetService()? };
    let mut alignment = super::monitor::Alignment::default();
    let mut converter = CaptureResampler::new(sample_rate, GEMINI_INPUT_RATE);
    unsafe { audio_client.Start()? };

    while !stop_flag.load(Ordering::Relaxed) {
        let mut packet_frames = match unsafe { capture_client.GetNextPacketSize() } {
            Ok(n) => n,
            Err(e) if e.code() == AUDCLNT_E_DEVICE_INVALIDATED => {
                let _ = unsafe { audio_client.Stop() };
                anyhow::bail!("Playback device invalidated (default device changed)");
            }
            Err(e) => {
                let _ = unsafe { audio_client.Stop() };
                return Err(e.into());
            }
        };

        if packet_frames == 0 {
            std::thread::sleep(std::time::Duration::from_millis(10));
            continue;
        }

        while packet_frames > 0 && !stop_flag.load(Ordering::Relaxed) {
            let mut data_ptr: *mut u8 = std::ptr::null_mut();
            let mut num_frames: u32 = 0;
            let mut flags: u32 = 0;

            match unsafe {
                capture_client.GetBuffer(&mut data_ptr, &mut num_frames, &mut flags, None, None)
            } {
                Ok(()) => {}
                Err(e) if e.code() == AUDCLNT_E_DEVICE_INVALIDATED => {
                    let _ = unsafe { audio_client.Stop() };
                    anyhow::bail!("Playback device invalidated during capture");
                }
                Err(e) => {
                    let _ = unsafe { audio_client.Stop() };
                    return Err(e.into());
                }
            }

            let is_silent = (flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)) != 0;
            let mut mono = if !is_silent
                && num_frames > 0
                && !data_ptr.is_null()
                && (monitor.is_some() || !super::playback_recent(ECHO_SUPPRESSION_MS))
            {
                let total_samples = (num_frames as usize).saturating_mul(channels);
                match sample_format {
                    LoopbackSampleFormat::F32 => {
                        let slice = unsafe {
                            std::slice::from_raw_parts(data_ptr as *const f32, total_samples)
                        };
                        f32_interleaved_to_mono_i16(slice, channels)
                    }
                    LoopbackSampleFormat::I16 => {
                        let slice = unsafe {
                            std::slice::from_raw_parts(data_ptr as *const i16, total_samples)
                        };
                        i16_interleaved_to_mono_i16(slice, channels)
                    }
                    LoopbackSampleFormat::I32 => {
                        let slice = unsafe {
                            std::slice::from_raw_parts(data_ptr as *const i32, total_samples)
                        };
                        i32_interleaved_to_mono_i16(slice, channels)
                    }
                }
            } else {
                vec![0; num_frames as usize]
            };
            if let Err(e) = unsafe { capture_client.ReleaseBuffer(num_frames) } {
                let _ = unsafe { audio_client.Stop() };
                return Err(e.into());
            }

            if !is_silent && super::playback_recent(240) {
                if let Some(monitor) = monitor {
                    monitor.remove(&mut mono, sample_rate, &mut alignment);
                }
            }
            let samples = converter.process(&mono);
            if !samples.is_empty() {
                let _ = tx.send(samples);
            }
            packet_frames = unsafe { capture_client.GetNextPacketSize()? };
        }
    }

    let _ = unsafe { audio_client.Stop() };
    Ok(())
}

#[cfg(windows)]
fn get_device_friendly_name(
    device: &windows::Win32::Media::Audio::IMMDevice,
) -> anyhow::Result<String> {
    use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
    use windows::Win32::System::Com::STGM_READ;

    let store = unsafe { device.OpenPropertyStore(STGM_READ)? };
    let prop = unsafe { store.GetValue(&PKEY_Device_FriendlyName)? };
    Ok(prop.to_string())
}

#[cfg(windows)]
fn select_best_physical_render_device(
    enumerator: &windows::Win32::Media::Audio::IMMDeviceEnumerator,
) -> anyhow::Result<windows::Win32::Media::Audio::IMMDevice> {
    use windows::Win32::Media::Audio::{eConsole, eRender, DEVICE_STATE_ACTIVE};

    let default_dev = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) };
    if let Ok(ref dev) = default_dev {
        if let Ok(name) = get_device_friendly_name(dev) {
            if !super::devices::is_virtual_audio_device(&name) {
                return default_dev.map_err(Into::into);
            }
        }
    }

    let collection = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)? };
    let count = unsafe { collection.GetCount()? };
    for idx in 0..count {
        let dev = unsafe { collection.Item(idx)? };
        if let Ok(name) = get_device_friendly_name(&dev) {
            if !super::devices::is_virtual_audio_device(&name) {
                return Ok(dev);
            }
        }
    }

    default_dev.map_err(Into::into)
}

#[cfg(windows)]
fn find_render_device(
    enumerator: &windows::Win32::Media::Audio::IMMDeviceEnumerator,
    target_name: &str,
) -> anyhow::Result<windows::Win32::Media::Audio::IMMDevice> {
    use windows::Win32::Media::Audio::{eRender, DEVICE_STATE_ACTIVE};

    let collection = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)? };
    let count = unsafe { collection.GetCount()? };
    let target_lower = target_name.to_lowercase();

    for idx in 0..count {
        let device = unsafe { collection.Item(idx)? };
        if let Ok(name) = get_device_friendly_name(&device) {
            let name_lower = name.to_lowercase();
            if name_lower == target_lower
                || name_lower.contains(&target_lower)
                || target_lower.contains(&name_lower)
            {
                return Ok(device);
            }
        }
    }

    anyhow::bail!("Active render endpoint '{}' not found", target_name)
}

#[cfg(not(windows))]
pub fn start_wasapi_loopback(
    _tx: broadcast::Sender<Vec<i16>>,
    _device_name: Option<String>,
    _monitor: Option<super::monitor::Monitor>,
) -> anyhow::Result<LoopbackHandle> {
    anyhow::bail!("WASAPI loopback is only available on Windows")
}
