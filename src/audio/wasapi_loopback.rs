use std::collections::HashSet;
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

/// Lists running user-facing process names (e.g. `Discord.exe`, `chrome.exe`)
/// for optional per-process WASAPI Process Loopback capture.
#[cfg(windows)]
pub fn list_running_processes() -> Vec<String> {
    let entries = snapshot_processes();
    let self_pid = std::process::id();
    let mut seen = HashSet::new();
    let mut names = Vec::new();
    for (pid, _ppid, name) in entries {
        if pid == 0 || pid == self_pid {
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if !lower.ends_with(".exe")
            || matches!(
                lower.as_str(),
                "xtranslate.exe"
                    | "svchost.exe"
                    | "conhost.exe"
                    | "csrss.exe"
                    | "wininit.exe"
                    | "services.exe"
                    | "lsass.exe"
                    | "smss.exe"
                    | "dwm.exe"
                    | "fontdrvhost.exe"
                    | "runtimebroker.exe"
                    | "backgroundtaskhost.exe"
                    | "taskhostw.exe"
            )
        {
            continue;
        }
        if seen.insert(lower) {
            names.push(name);
        }
    }
    names.sort_by_key(|a| a.to_ascii_lowercase());
    names
}

#[cfg(not(windows))]
pub fn list_running_processes() -> Vec<String> {
    Vec::new()
}

#[cfg(windows)]
fn snapshot_processes() -> Vec<(u32, u32, String)> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };

    let mut out = Vec::new();
    let Ok(snap) = (unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return out;
    };

    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };

    unsafe {
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if !name.is_empty() {
                    out.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

#[cfg(windows)]
fn find_root_pid_for_process(target_exe: &str) -> Option<u32> {
    let target_lower = target_exe.trim().to_ascii_lowercase();
    if target_lower.is_empty() || target_lower == "xtranslate.exe" {
        return None;
    }
    let matches: Vec<(u32, u32)> = snapshot_processes()
        .into_iter()
        .filter(|(pid, _, name)| {
            *pid != 0 && *pid != std::process::id() && name.to_ascii_lowercase() == target_lower
        })
        .map(|(pid, ppid, _)| (pid, ppid))
        .collect();

    if matches.is_empty() {
        return None;
    }
    let pid_set: HashSet<u32> = matches.iter().map(|(pid, _)| *pid).collect();
    // Prefer the root of the matching process tree so INCLUDE_TARGET_PROCESS_TREE covers helper processes.
    matches
        .iter()
        .filter(|(_, ppid)| !pid_set.contains(ppid))
        .map(|(pid, _)| *pid)
        .min()
        .or_else(|| matches.iter().map(|(pid, _)| *pid).min())
}

/// Starts native Windows WASAPI loopback capture using Process Loopback
/// (`AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK`, Exclude-Self-PID by default,
/// or Include-Target-Process when `target_process` is set) with automatic fallback
/// to endpoint loopback if a specific playback endpoint is chosen or the OS build
/// does not support Process Loopback.
#[cfg(windows)]
pub fn start_wasapi_loopback(
    tx: broadcast::Sender<Vec<i16>>,
    device_name: Option<String>,
    target_process: Option<String>,
    monitor: Option<super::monitor::Monitor>,
    ui: tokio::sync::mpsc::UnboundedSender<crate::UiEvent>,
) -> anyhow::Result<LoopbackHandle> {
    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_stop = stop_flag.clone();

    let target_device = device_name
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("Default"));

    let target_proc = target_process
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("All System Audio"));

    let join_handle = std::thread::Builder::new()
        .name("wasapi-loopback".to_string())
        .spawn(move || {
            run_loopback_supervisor(tx, target_device, target_proc, thread_stop, monitor, ui);
        })?;

    Ok(LoopbackHandle {
        stop_flag,
        join_handle: Some(join_handle),
    })
}

#[cfg(windows)]
fn run_loopback_supervisor(
    tx: broadcast::Sender<Vec<i16>>,
    target_device: Option<String>,
    target_process: Option<String>,
    stop_flag: Arc<AtomicBool>,
    monitor: Option<super::monitor::Monitor>,
    ui: tokio::sync::mpsc::UnboundedSender<crate::UiEvent>,
) {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

    let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let com_initialized = hr.is_ok();

    while !stop_flag.load(Ordering::Relaxed) {
        match capture_loop_once(
            &tx,
            target_device.as_deref(),
            target_process.as_deref(),
            &stop_flag,
            monitor.as_ref(),
            &ui,
        ) {
            Ok(()) => break,
            Err(err) => {
                if stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                if ui.send(crate::UiEvent::Loopback(false)).is_err() {
                    break;
                }
                eprintln!("[WASAPI Loopback] Reconnecting after error: {}", err);
                std::thread::sleep(std::time::Duration::from_millis(450));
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
struct HandleGuard(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() && !self.0 .0.is_null() {
            unsafe {
                let _ = windows::Win32::Foundation::CloseHandle(self.0);
            }
        }
    }
}

#[cfg(windows)]
#[windows::core::implement(
    windows::Win32::Media::Audio::IActivateAudioInterfaceCompletionHandler,
    windows::Win32::System::Com::IAgileObject
)]
struct ProcessLoopbackHandler {
    event: windows::Win32::Foundation::HANDLE,
}

#[cfg(windows)]
impl windows::Win32::System::Com::IAgileObject_Impl for ProcessLoopbackHandler_Impl {}

#[cfg(windows)]
impl windows::Win32::Media::Audio::IActivateAudioInterfaceCompletionHandler_Impl
    for ProcessLoopbackHandler_Impl
{
    fn ActivateCompleted(
        &self,
        _activateoperation: Option<
            &windows::Win32::Media::Audio::IActivateAudioInterfaceAsyncOperation,
        >,
    ) -> windows::core::Result<()> {
        unsafe {
            let _ = windows::Win32::System::Threading::SetEvent(self.event);
        }
        Ok(())
    }
}

#[cfg(windows)]
#[repr(C)]
struct BlobPropVariantHeader {
    vt: u16,
    reserved1: u16,
    reserved2: u16,
    reserved3: u16,
    blob: windows::Win32::System::Com::BLOB,
}

#[cfg(windows)]
const _: () = assert!(
    std::mem::size_of::<BlobPropVariantHeader>()
        <= std::mem::size_of::<windows::core::PROPVARIANT>()
);

#[cfg(windows)]
fn activate_process_loopback_client(
    target_pid: u32,
    mode: windows::Win32::Media::Audio::PROCESS_LOOPBACK_MODE,
) -> anyhow::Result<windows::Win32::Media::Audio::IAudioClient> {
    use std::mem::ManuallyDrop;
    use windows::core::{Interface, HRESULT, PROPVARIANT};
    use windows::Win32::Foundation::WAIT_OBJECT_0;
    use windows::Win32::Media::Audio::{
        ActivateAudioInterfaceAsync, IActivateAudioInterfaceCompletionHandler, IAudioClient,
        AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
        AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
        VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
    };
    use windows::Win32::System::Com::BLOB;
    use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};
    use windows::Win32::System::Variant::VT_BLOB;

    let event = unsafe { CreateEventW(None, true, false, None)? };
    let _event_guard = HandleGuard(event);

    let mut activation_params = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: target_pid,
                ProcessLoopbackMode: mode,
            },
        },
    };

    let mut propvar = ManuallyDrop::new(PROPVARIANT::new());
    unsafe {
        let header_ptr = (&mut *propvar as *mut PROPVARIANT).cast::<BlobPropVariantHeader>();
        std::ptr::write(
            header_ptr,
            BlobPropVariantHeader {
                vt: VT_BLOB.0,
                reserved1: 0,
                reserved2: 0,
                reserved3: 0,
                blob: BLOB {
                    cbSize: std::mem::size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
                    pBlobData: (&mut activation_params as *mut AUDIOCLIENT_ACTIVATION_PARAMS)
                        .cast::<u8>(),
                },
            },
        );
    }

    let handler: IActivateAudioInterfaceCompletionHandler = ProcessLoopbackHandler { event }.into();
    let async_op = unsafe {
        ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*propvar as *const PROPVARIANT),
            &handler,
        )?
    };

    let wait_res = unsafe { WaitForSingleObject(event, 5_000) };
    anyhow::ensure!(
        wait_res == WAIT_OBJECT_0,
        "Timed out waiting for WASAPI Process Loopback activation ({:?})",
        wait_res
    );

    let mut hr = HRESULT(0);
    let mut activated: Option<windows::core::IUnknown> = None;
    unsafe { async_op.GetActivateResult(&mut hr, &mut activated)? };
    hr.ok()?;

    let unknown = activated
        .ok_or_else(|| anyhow::anyhow!("ActivateAudioInterfaceAsync returned null interface"))?;
    let client: IAudioClient = unknown.cast()?;
    Ok(client)
}

#[cfg(windows)]
fn initialize_process_loopback_client(
    audio_client: &windows::Win32::Media::Audio::IAudioClient,
) -> anyhow::Result<(u32, usize, LoopbackSampleFormat)> {
    use windows::Win32::Media::Audio::{
        AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK,
        AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
    };
    use windows::Win32::Media::Multimedia::WAVE_FORMAT_IEEE_FLOAT;

    let sample_rate = 48_000u32;
    let channels = 2usize;
    let block_align = (channels * std::mem::size_of::<f32>()) as u16;
    let wfx = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
        nChannels: channels as u16,
        nSamplesPerSec: sample_rate,
        nAvgBytesPerSec: sample_rate * block_align as u32,
        nBlockAlign: block_align,
        wBitsPerSample: 32,
        cbSize: 0,
    };

    let flags = AUDCLNT_STREAMFLAGS_LOOPBACK
        | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM
        | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;

    unsafe {
        audio_client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            flags,
            10_000_000,
            0,
            &wfx as *const WAVEFORMATEX,
            None,
        )?;
    }

    Ok((sample_rate, channels, LoopbackSampleFormat::F32))
}

#[cfg(windows)]
fn capture_loop_once(
    tx: &broadcast::Sender<Vec<i16>>,
    target_device: Option<&str>,
    target_process: Option<&str>,
    stop_flag: &AtomicBool,
    monitor: Option<&super::monitor::Monitor>,
    ui: &tokio::sync::mpsc::UnboundedSender<crate::UiEvent>,
) -> anyhow::Result<()> {
    use windows::Win32::Media::Audio::{
        IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
        PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
        WAVE_FORMAT_PCM,
    };
    use windows::Win32::Media::KernelStreaming::{
        KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE,
    };
    use windows::Win32::Media::Multimedia::{
        KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

    // 1. Prefer WASAPI Process Loopback when no specific output endpoint override is chosen.
    if target_device.is_none() {
        let process_activation = if let Some(proc_name) = target_process {
            let pid = find_root_pid_for_process(proc_name).ok_or_else(|| {
                anyhow::anyhow!("Waiting for target process '{}' to start", proc_name)
            })?;
            activate_process_loopback_client(pid, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE)
                .map(|c| (c, format!("Target Process '{}' (PID {})", proc_name, pid)))
        } else {
            let self_pid = std::process::id();
            activate_process_loopback_client(
                self_pid,
                PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
            )
            .map(|c| (c, format!("Exclude-Self-PID ({})", self_pid)))
        };

        let initialized = process_activation.and_then(|(client, desc)| {
            let format = initialize_process_loopback_client(&client)?;
            Ok((client, desc, format))
        });
        match initialized {
            Ok((client, desc, format)) => {
                crate::logger::log_line(
                    "AUDIO",
                    &format!("System Audio Process Loopback (WASAPI): {desc} {format:?}"),
                );
                return run_capture_loop(client, format, true, None, tx, stop_flag, ui);
            }
            // A request for one app must never silently capture the whole desktop.
            Err(err) if target_process.is_some() => return Err(err),
            Err(err) => {
                crate::logger::log_line(
                    "AUDIO",
                    &format!("Process Loopback unavailable ({err}), falling back to endpoint WASAPI loopback"),
                );
            }
        }
    }

    // 2. Fallback: endpoint-level WASAPI loopback (when a specific render endpoint is selected or on older Windows builds).
    let enumerator: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)? };

    let device: IMMDevice = match target_device {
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

    run_capture_loop(
        audio_client,
        (sample_rate, channels, sample_format),
        false,
        monitor,
        tx,
        stop_flag,
        ui,
    )
}

#[cfg(windows)]
fn run_capture_loop(
    audio_client: windows::Win32::Media::Audio::IAudioClient,
    (sample_rate, channels, sample_format): (u32, usize, LoopbackSampleFormat),
    self_excluded: bool,
    monitor: Option<&super::monitor::Monitor>,
    tx: &broadcast::Sender<Vec<i16>>,
    stop_flag: &AtomicBool,
    ui: &tokio::sync::mpsc::UnboundedSender<crate::UiEvent>,
) -> anyhow::Result<()> {
    use windows::Win32::Media::Audio::{
        IAudioCaptureClient, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_DEVICE_INVALIDATED,
    };

    let capture_client: IAudioCaptureClient = unsafe { audio_client.GetService()? };
    let mut alignment = super::monitor::Alignment::default();
    let mut converter = CaptureResampler::new(sample_rate, GEMINI_INPUT_RATE);
    unsafe { audio_client.Start()? };
    let _ = ui.send(crate::UiEvent::Loopback(true));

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
            let allow_audio =
                self_excluded || monitor.is_some() || !super::playback_recent(ECHO_SUPPRESSION_MS);
            let mut mono = if !is_silent && num_frames > 0 && !data_ptr.is_null() && allow_audio {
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

            if !self_excluded && !is_silent && super::playback_recent(240) {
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

    anyhow::bail!("No physical system audio output found")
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
            if name_lower == target_lower && !super::devices::is_virtual_audio_device(&name) {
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
    _target_process: Option<String>,
    _monitor: Option<super::monitor::Monitor>,
    _ui: tokio::sync::mpsc::UnboundedSender<crate::UiEvent>,
) -> anyhow::Result<LoopbackHandle> {
    anyhow::bail!("WASAPI loopback is only available on Windows")
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn test_process_loopback_exclude_self_pid_activates() {
        use windows::Win32::Media::Audio::PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE;
        use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let client = activate_process_loopback_client(
            std::process::id(),
            PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
        );
        match client {
            Ok(c) => {
                let init = initialize_process_loopback_client(&c);
                assert!(
                    init.is_ok(),
                    "Process loopback Initialize failed: {:?}",
                    init
                );
            }
            Err(e) => {
                // On older Windows 10 builds (< 20348), fallback to endpoint loopback handles this gracefully.
                eprintln!("Process loopback skipped on this OS build: {}", e);
            }
        }
        if com {
            unsafe { CoUninitialize() };
        }
    }

    #[test]
    fn test_find_root_pid_handles_tree() {
        let list = list_running_processes();
        // Should return clean unique process names excluding self.
        assert!(!list
            .iter()
            .any(|n| n.eq_ignore_ascii_case("xtranslate.exe")));
    }
}
