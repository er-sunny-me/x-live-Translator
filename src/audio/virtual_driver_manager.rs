use std::path::{Path, PathBuf};

/// Preferred friendly name and hardware ID for our SysVAD-based virtual microphone.
pub const VIRTUAL_MIC_DEVICE_NAME: &str = "x-live-Translator Virtual Microphone";

#[allow(dead_code)]
pub const VIRTUAL_MIC_HARDWARE_ID: &str = "ROOT\\XLiveTranslatorVAD";

pub const KNOWN_VIRTUAL_MIC_KEYWORDS: &[&str] = &[
    "x-live-translator virtual microphone",
    "x-live-translator",
    "xlivetranslator",
    "translator virtual",
    "xtranslate virtual",
    "sysvad",
    "virtual microphone",
    "virtual audio",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VirtualDriverState {
    /// A virtual microphone audio endpoint is installed and visible to Windows audio.
    Installed { device_name: String },
    /// No virtual microphone endpoint is installed, but a bundled `.inf` is present locally.
    NotInstalledDriverBundled { inf_path: PathBuf },
    /// Neither installed nor bundled in the local `driver/` directory yet.
    NotBundled { expected_dir: PathBuf },
}

impl VirtualDriverState {
    pub fn is_installed(&self) -> bool {
        matches!(self, VirtualDriverState::Installed { .. })
    }

    pub fn summary_message(&self) -> String {
        match self {
            VirtualDriverState::Installed { device_name } => {
                format!("Virtual Mic Driver installed ({})", device_name)
            }
            VirtualDriverState::NotInstalledDriverBundled { inf_path } => {
                format!(
                    "Driver package found ({}), not yet installed. Click 'Install Virtual Mic Driver' to install.",
                    inf_path.file_name().and_then(|n| n.to_str()).unwrap_or("driver.inf")
                )
            }
            VirtualDriverState::NotBundled { expected_dir } => {
                format!(
                    "No virtual mic driver installed and no signed .inf/.sys bundle found in '{}'. Zero-Driver Mode remains fully functional.",
                    expected_dir.display()
                )
            }
        }
    }
}

/// Detects whether a virtual microphone endpoint is installed on Windows, or
/// whether a bundled `.inf` driver package exists in `<exe_dir>/driver` (or `./driver`).
pub fn inspect_virtual_driver() -> VirtualDriverState {
    if let Some(device_name) = detect_installed_virtual_mic() {
        return VirtualDriverState::Installed { device_name };
    }

    let driver_dir = resolve_driver_directory();
    if let Some(inf_path) = find_bundled_inf(&driver_dir) {
        return VirtualDriverState::NotInstalledDriverBundled { inf_path };
    }

    VirtualDriverState::NotBundled {
        expected_dir: driver_dir,
    }
}

/// Checks active audio endpoints (plus Windows PnP status on Windows) for a virtual mic.
pub fn detect_installed_virtual_mic() -> Option<String> {
    use cpal::traits::{DeviceTrait, HostTrait};

    let host = cpal::default_host();
    if let Ok(inputs) = host.input_devices() {
        for dev in inputs {
            if let Ok(name) = dev.name() {
                let lower = name.to_lowercase();
                if KNOWN_VIRTUAL_MIC_KEYWORDS
                    .iter()
                    .any(|kw| lower.contains(kw))
                {
                    return Some(name);
                }
            }
        }
    }

    if let Ok(outputs) = host.output_devices() {
        for dev in outputs {
            if let Ok(name) = dev.name() {
                let lower = name.to_lowercase();
                if KNOWN_VIRTUAL_MIC_KEYWORDS
                    .iter()
                    .any(|kw| lower.contains(kw))
                {
                    return Some(name);
                }
            }
        }
    }

    #[cfg(windows)]
    {
        if let Some(pnp_name) = detect_pnp_virtual_mic() {
            return Some(pnp_name);
        }
    }

    None
}

#[cfg(windows)]
fn detect_pnp_virtual_mic() -> Option<String> {
    use std::process::Command;

    let output = Command::new("pnputil")
        .args(["/enum-devices", "/class", "MEDIA", "/connected"])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        let lower = line.to_lowercase();
        if KNOWN_VIRTUAL_MIC_KEYWORDS
            .iter()
            .any(|kw| lower.contains(kw))
        {
            let trimmed = line
                .split(':')
                .nth(1)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(VIRTUAL_MIC_DEVICE_NAME);
            return Some(trimmed.to_string());
        }
    }

    None
}

/// Resolves the directory where an optional signed virtual mic driver (`.inf`/`.sys`)
/// would be bundled alongside the executable (MSIX-safe read-only lookup).
pub fn resolve_driver_directory() -> PathBuf {
    if let Ok(exe_path) = std::env::current_exe() {
        if let Some(exe_dir) = exe_path.parent() {
            let candidate = exe_dir.join("driver");
            if candidate.exists() {
                return candidate;
            }
        }
    }
    PathBuf::from("driver")
}

/// Searches `driver_dir` for a bundled `.inf` file (and warns cleanly if none exists).
pub fn find_bundled_inf(driver_dir: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(driver_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("inf"))
        {
            return Some(path);
        }
    }
    None
}

/// Launches `pnputil /add-driver "<inf_path>" /install` via Windows UAC elevation
/// (`ShellExecuteW` with `"runas"`). Only invoke in response to explicit user action.
#[cfg(windows)]
pub fn install_virtual_mic_driver() -> anyhow::Result<String> {
    let driver_dir = resolve_driver_directory();
    let inf_path = find_bundled_inf(&driver_dir).ok_or_else(|| {
        anyhow::anyhow!(
            "No virtual mic driver .inf file found in '{}'. Place the signed SysVAD .inf/.sys package there first.",
            driver_dir.display()
        )
    })?;

    // Verify at least one .sys binary accompanies the .inf package
    let has_sys = std::fs::read_dir(&driver_dir)
        .ok()
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| {
            e.path()
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("sys"))
        });

    if !has_sys {
        anyhow::bail!(
            "Found '{}' but no accompanying .sys driver binary in '{}'.",
            inf_path.display(),
            driver_dir.display()
        );
    }

    let abs_inf = std::fs::canonicalize(&inf_path).unwrap_or(inf_path);
    let params = format!("/add-driver \"{}\" /install", abs_inf.display());

    use std::os::windows::ffi::OsStrExt;
    use windows::core::PCWSTR;
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let verb: Vec<u16> = std::ffi::OsStr::new("runas")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let file: Vec<u16> = std::ffi::OsStr::new("pnputil.exe")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let args: Vec<u16> = std::ffi::OsStr::new(&params)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    let hinst = unsafe {
        ShellExecuteW(
            None,
            PCWSTR(verb.as_ptr()),
            PCWSTR(file.as_ptr()),
            PCWSTR(args.as_ptr()),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };

    // ShellExecuteW returns > 32 on success.
    if (hinst.0 as isize) <= 32 {
        anyhow::bail!(
            "Driver installation was cancelled or failed to elevate (ShellExecuteW code {}).",
            hinst.0 as isize
        );
    }

    Ok(format!(
        "Launched elevated driver installer for '{}'. Click 'Refresh Status' after Windows finishes.",
        abs_inf.display()
    ))
}

#[cfg(not(windows))]
pub fn install_virtual_mic_driver() -> anyhow::Result<String> {
    anyhow::bail!("Virtual microphone driver installation is only supported on Windows.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_missing_driver_dir_does_not_panic() {
        let missing = PathBuf::from("non_existent_driver_dir_for_test");
        assert!(find_bundled_inf(&missing).is_none());
        let state = VirtualDriverState::NotBundled {
            expected_dir: missing,
        };
        assert!(!state.is_installed());
        assert!(state.summary_message().contains("Zero-Driver Mode"));
    }

    #[test]
    fn test_inspect_virtual_driver_runs_cleanly() {
        let state = inspect_virtual_driver();
        assert!(!state.summary_message().is_empty());
    }

    #[test]
    fn test_bundled_driver_inf_detected() {
        let inf = find_bundled_inf(Path::new("driver"));
        assert!(
            inf.as_ref().is_some_and(|p| p
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("XLiveTranslatorVAD.inf"))),
            "Expected bundled driver/XLiveTranslatorVAD.inf, found {:?}",
            inf
        );
    }
}
