// Driver detection module for Translator Virtual Microphone
// Detects if the custom driver is installed and available

use anyhow::{Result, anyhow};

#[cfg(target_os = "windows")]
use std::process::Command;

/// Status of the Translator Virtual Microphone driver
#[derive(Debug, Clone, PartialEq)]
pub enum DriverStatus {
    /// Driver is installed and device is running
    Installed,
    /// Driver is installed but device is not working
    InstalledNotWorking,
    /// Driver is not installed
    NotInstalled,
    /// Cannot determine status (Windows-only feature)
    Unknown,
}

impl DriverStatus {
    pub fn is_available(&self) -> bool {
        matches!(self, DriverStatus::Installed)
    }

    pub fn status_text(&self) -> &'static str {
        match self {
            DriverStatus::Installed => "INSTALLED",
            DriverStatus::InstalledNotWorking => "ERROR",
            DriverStatus::NotInstalled => "NOT INSTALLED",
            DriverStatus::Unknown => "UNKNOWN",
        }
    }

    pub fn color_code(&self) -> &'static str {
        match self {
            DriverStatus::Installed => "\x1b[32m",        // Green
            DriverStatus::InstalledNotWorking => "\x1b[33m", // Yellow
            DriverStatus::NotInstalled => "\x1b[31m",     // Red
            DriverStatus::Unknown => "\x1b[90m",          // Gray
        }
    }
}

/// Device name for our custom virtual microphone
pub const VIRTUAL_MIC_DEVICE_NAME: &str = "Translator Virtual Microphone";

/// Hardware ID for the driver
pub const HARDWARE_ID: &str = "Root\\TranslatorVirtualMicrophone";

/// Check if the Translator Virtual Microphone driver is installed
#[cfg(target_os = "windows")]
pub fn check_driver_status() -> DriverStatus {
    // Try using devcon to check device status
    if let Ok(status) = check_with_devcon() {
        return status;
    }

    // Fallback: try using PowerShell Get-PnpDevice
    if let Ok(status) = check_with_powershell() {
        return status;
    }

    // Fallback: check if device name exists in audio devices
    if device_exists_in_audio_list() {
        return DriverStatus::Installed;
    }

    DriverStatus::NotInstalled
}

#[cfg(not(target_os = "windows"))]
pub fn check_driver_status() -> DriverStatus {
    DriverStatus::Unknown
}

#[cfg(target_os = "windows")]
fn check_with_devcon() -> Result<DriverStatus> {
    // DevCon path (if WDK is installed)
    let devcon_path = r"C:\Program Files (x86)\Windows Kits\10\Tools\x64\devcon.exe";
    
    if !std::path::Path::new(devcon_path).exists() {
        return Err(anyhow!("DevCon not found"));
    }

    let output = Command::new(devcon_path)
        .args(&["status", HARDWARE_ID])
        .output()?;

    let stdout = String::from_utf8_lossy(&output.stdout);

    if output.status.success() {
        // Device found
        if stdout.contains("running") || stdout.contains("started") {
            Ok(DriverStatus::Installed)
        } else {
            Ok(DriverStatus::InstalledNotWorking)
        }
    } else {
        // Device not found
        Ok(DriverStatus::NotInstalled)
    }
}

#[cfg(target_os = "windows")]
fn check_with_powershell() -> Result<DriverStatus> {
    let output = Command::new("powershell")
        .args(&[
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            &format!(
                "Get-PnpDevice | Where-Object {{ $_.FriendlyName -like '*{}*' }} | Select-Object -First 1 Status",
                VIRTUAL_MIC_DEVICE_NAME
            ),
        ])
        .output()?;

    if !output.status.success() {
        return Err(anyhow!("PowerShell command failed"));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);

    if stdout.contains("OK") {
        Ok(DriverStatus::Installed)
    } else if stdout.contains("Error") || stdout.contains("Problem") {
        Ok(DriverStatus::InstalledNotWorking)
    } else if stdout.trim().is_empty() {
        Ok(DriverStatus::NotInstalled)
    } else {
        Err(anyhow!("Unexpected PowerShell output"))
    }
}

#[cfg(target_os = "windows")]
fn device_exists_in_audio_list() -> bool {
    // Check if the device exists in cpal's device list
    use cpal::traits::{DeviceTrait, HostTrait};

    let host = cpal::default_host();
    if let Ok(devices) = host.input_devices() {
        for device in devices {
            if let Ok(name) = device.name() {
                if name.contains(VIRTUAL_MIC_DEVICE_NAME) {
                    return true;
                }
            }
        }
    }

    false
}

/// Get a user-friendly status message about the driver
pub fn get_driver_info() -> (DriverStatus, String) {
    let status = check_driver_status();

    let message = match &status {
        DriverStatus::Installed => {
            "Custom driver is installed and ready.".to_string()
        }
        DriverStatus::InstalledNotWorking => {
            "Driver is installed but not working properly. Check Device Manager.".to_string()
        }
        DriverStatus::NotInstalled => {
            "Custom driver not installed. Using VB-CABLE or physical devices.".to_string()
        }
        DriverStatus::Unknown => {
            "Cannot detect driver status (Windows-only feature).".to_string()
        }
    };

    (status, message)
}

/// Print driver status to console
pub fn print_driver_status() {
    let (status, message) = get_driver_info();

    println!();
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!("  Virtual Microphone Driver Status");
    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!();
    println!(
        "  Status: {}{}{}",
        status.color_code(),
        status.status_text(),
        "\x1b[0m"
    );
    println!("  Device: {}", VIRTUAL_MIC_DEVICE_NAME);
    println!();
    println!("  {}", message);
    println!();

    if status == DriverStatus::NotInstalled {
        println!("  To install the driver:");
        println!("    1. cd driver");
        println!("    2. .\\scripts\\build-driver.ps1");
        println!("    3. .\\scripts\\install-driver.ps1");
        println!();
        println!("  See: driver/README.md for details");
        println!();
    } else if status == DriverStatus::InstalledNotWorking {
        println!("  Troubleshooting:");
        println!("    1. Open Device Manager (devmgmt.msc)");
        println!("    2. Look for device with warning icon");
        println!("    3. Right-click → Properties → View error");
        println!();
        println!("  See: driver/docs/TROUBLESHOOTING.md");
        println!();
    }

    println!("━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━");
    println!();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_status_display() {
        let status = DriverStatus::Installed;
        assert_eq!(status.status_text(), "INSTALLED");
        assert!(status.is_available());
    }

    #[test]
    fn test_not_installed() {
        let status = DriverStatus::NotInstalled;
        assert_eq!(status.status_text(), "NOT INSTALLED");
        assert!(!status.is_available());
    }
}
