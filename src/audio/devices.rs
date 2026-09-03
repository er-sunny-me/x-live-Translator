use anyhow::Result;
use cpal::traits::{DeviceTrait, HostTrait};

pub struct DeviceInfo {
    pub name: String,
    pub is_default: bool,
}

pub fn list_input_devices() -> Result<Vec<DeviceInfo>> {
    let host = cpal::default_host();
    let default_device = host.default_input_device();
    let default_name = default_device.as_ref().and_then(|d| d.name().ok());

    let mut devices = Vec::new();

    if let Ok(device_iter) = host.input_devices() {
        for device in device_iter {
            if let Ok(name) = device.name() {
                let is_default = default_name.as_ref().map_or(false, |dn| dn == &name);
                devices.push(DeviceInfo { name, is_default });
            }
        }
    }

    Ok(devices)
}

pub fn list_output_devices() -> Result<Vec<DeviceInfo>> {
    let host = cpal::default_host();
    let default_device = host.default_output_device();
    let default_name = default_device.as_ref().and_then(|d| d.name().ok());

    let mut devices = Vec::new();

    if let Ok(device_iter) = host.output_devices() {
        for device in device_iter {
            if let Ok(name) = device.name() {
                let is_default = default_name.as_ref().map_or(false, |dn| dn == &name);
                devices.push(DeviceInfo { name, is_default });
            }
        }
    }

    Ok(devices)
}

pub fn find_device_by_name(name: &str, is_input: bool) -> Result<cpal::Device> {
    let host = cpal::default_host();

    let devices = if is_input {
        host.input_devices()?
    } else {
        host.output_devices()?
    };

    for device in devices {
        if let Ok(device_name) = device.name() {
            if device_name.contains(name) || name.contains(&device_name) {
                return Ok(device);
            }
        }
    }

    anyhow::bail!("Device '{}' not found", name)
}

pub fn print_devices() {
    println!("========================================");
    println!(" Available Audio Devices");
    println!("========================================");

    println!("\n📥 INPUT DEVICES (Microphones):");
    println!("----------------------------------------");
    match list_input_devices() {
        Ok(devices) => {
            if devices.is_empty() {
                println!("  No input devices found");
            } else {
                for (idx, device) in devices.iter().enumerate() {
                    let default_marker = if device.is_default { " [DEFAULT]" } else { "" };
                    println!("  {}. {}{}", idx + 1, device.name, default_marker);
                }
            }
        }
        Err(e) => {
            eprintln!("  Error listing input devices: {}", e);
        }
    }

    println!("\n📤 OUTPUT DEVICES (Speakers):");
    println!("----------------------------------------");
    match list_output_devices() {
        Ok(devices) => {
            if devices.is_empty() {
                println!("  No output devices found");
            } else {
                for (idx, device) in devices.iter().enumerate() {
                    let default_marker = if device.is_default { " [DEFAULT]" } else { "" };
                    println!("  {}. {}{}", idx + 1, device.name, default_marker);
                }
            }
        }
        Err(e) => {
            eprintln!("  Error listing output devices: {}", e);
        }
    }

    println!("\n========================================");
    println!("Tip: Use device names in .env file");
    println!("Example: MIC_DEVICE=Microphone (Realtek)");
    println!("========================================\n");
}
