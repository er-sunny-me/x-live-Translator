use anyhow::Result;
use cpal::traits::{DeviceTrait, HostTrait};

use super::virtual_driver_manager::KNOWN_VIRTUAL_MIC_KEYWORDS;

const EXTRA_VIRTUAL_KEYWORDS: &[&str] = &[
    "vb-audio",
    "cable input",
    "cable output",
    "voicemeeter",
    "stereo mix",
];

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub name: String,
    #[allow(dead_code)]
    pub is_default: bool,
    pub is_virtual: bool,
}

/// Returns true when `name` looks like a virtual audio cable / loopback driver
/// that must NOT be selected as the physical microphone or physical speakers.
pub fn is_virtual_audio_device(name: &str) -> bool {
    let lower = name.to_lowercase();
    KNOWN_VIRTUAL_MIC_KEYWORDS
        .iter()
        .chain(EXTRA_VIRTUAL_KEYWORDS.iter())
        .any(|kw| lower.contains(kw))
}

/// Pure device-name selector for testability: prefers `default_name` if it is
/// non-virtual, otherwise chooses the best physical device from `candidates`.
pub fn pick_best_physical_name<'a>(
    default_name: Option<&'a str>,
    candidates: &'a [String],
    preferred_keywords: &[&str],
) -> Option<&'a str> {
    if let Some(def) = default_name {
        if !is_virtual_audio_device(def) {
            return Some(def);
        }
    }

    let physical: Vec<&String> = candidates
        .iter()
        .filter(|name| !is_virtual_audio_device(name))
        .collect();

    for kw in preferred_keywords {
        if let Some(found) = physical
            .iter()
            .find(|name| name.to_lowercase().contains(kw))
        {
            return Some(found.as_str());
        }
    }

    physical.first().map(|s| s.as_str()).or(default_name)
}

pub fn list_input_devices() -> Result<Vec<DeviceInfo>> {
    let host = cpal::default_host();
    let default_name = host.default_input_device().and_then(|d| d.name().ok());

    let mut devices = Vec::new();
    if let Ok(device_iter) = host.input_devices() {
        for device in device_iter {
            if let Ok(name) = device.name() {
                let is_default = default_name.as_ref().is_some_and(|dn| dn == &name);
                let is_virtual = is_virtual_audio_device(&name);
                devices.push(DeviceInfo {
                    name,
                    is_default,
                    is_virtual,
                });
            }
        }
    }

    Ok(devices)
}

pub fn list_output_devices() -> Result<Vec<DeviceInfo>> {
    let host = cpal::default_host();
    let default_name = host.default_output_device().and_then(|d| d.name().ok());

    let mut devices = Vec::new();
    if let Ok(device_iter) = host.output_devices() {
        for device in device_iter {
            if let Ok(name) = device.name() {
                let is_default = default_name.as_ref().is_some_and(|dn| dn == &name);
                let is_virtual = is_virtual_audio_device(&name);
                devices.push(DeviceInfo {
                    name,
                    is_default,
                    is_virtual,
                });
            }
        }
    }

    Ok(devices)
}

/// Automatically picks the Windows default physical microphone, skipping virtual
/// audio cables/drivers so outgoing translation never creates a feedback loop.
pub fn select_best_physical_input(host: &cpal::Host) -> Result<cpal::Device> {
    let default_dev = host.default_input_device();
    let default_name = default_dev.as_ref().and_then(|d| d.name().ok());

    if let Some(ref name) = default_name {
        if !is_virtual_audio_device(name) {
            if let Some(dev) = default_dev {
                return Ok(dev);
            }
        }
    }

    let mut names = Vec::new();
    if let Ok(iter) = host.input_devices() {
        for d in iter {
            if let Ok(n) = d.name() {
                names.push(n);
            }
        }
    }

    if let Some(chosen) = pick_best_physical_name(
        default_name.as_deref(),
        &names,
        &["headset", "microphone array", "microphone", "mic"],
    ) {
        if let Ok(dev) = find_device_by_name(chosen, true) {
            return Ok(dev);
        }
    }

    default_dev.ok_or_else(|| anyhow::anyhow!("No physical microphone device found"))
}

/// Automatically picks the Windows default physical speaker/headphone device,
/// skipping virtual audio drivers so incoming audio never routes back into the virtual mic.
pub fn select_best_physical_output(host: &cpal::Host) -> Result<cpal::Device> {
    let default_dev = host.default_output_device();
    let default_name = default_dev.as_ref().and_then(|d| d.name().ok());

    if let Some(ref name) = default_name {
        if !is_virtual_audio_device(name) {
            if let Some(dev) = default_dev {
                return Ok(dev);
            }
        }
    }

    let mut names = Vec::new();
    if let Ok(iter) = host.output_devices() {
        for d in iter {
            if let Ok(n) = d.name() {
                names.push(n);
            }
        }
    }

    if let Some(chosen) = pick_best_physical_name(
        default_name.as_deref(),
        &names,
        &["headphones", "headset", "speakers", "realtek"],
    ) {
        if let Ok(dev) = find_device_by_name(chosen, false) {
            return Ok(dev);
        }
    }

    default_dev.ok_or_else(|| anyhow::anyhow!("No physical speaker/headphone device found"))
}

pub fn resolved_default_physical_input_name() -> Option<String> {
    let host = cpal::default_host();
    select_best_physical_input(&host)
        .ok()
        .and_then(|d| d.name().ok())
}

pub fn resolved_default_physical_output_name() -> Option<String> {
    let host = cpal::default_host();
    select_best_physical_output(&host)
        .ok()
        .and_then(|d| d.name().ok())
}

pub fn find_device_by_name(name: &str, is_input: bool) -> Result<cpal::Device> {
    let host = cpal::default_host();
    let target_lower = name.to_lowercase();

    let devices = if is_input {
        host.input_devices()?
    } else {
        host.output_devices()?
    };

    for device in devices {
        if let Ok(device_name) = device.name() {
            let dev_lower = device_name.to_lowercase();
            if dev_lower == target_lower
                || dev_lower.contains(&target_lower)
                || target_lower.contains(&dev_lower)
            {
                return Ok(device);
            }
        }
    }

    anyhow::bail!("Audio device '{}' not found", name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_virtual_device_detection_filters_out_virtual_endpoints() {
        assert!(is_virtual_audio_device(
            "x-live-Translator Virtual Microphone (x-live-Translator Virtual Microphone)"
        ));
        assert!(is_virtual_audio_device(
            "Speakers (x-live-Translator Virtual Microphone)"
        ));
        assert!(!is_virtual_audio_device(
            "Microphone Array (Realtek(R) Audio)"
        ));
        assert!(!is_virtual_audio_device("Headphones (Realtek(R) Audio)"));
    }

    #[test]
    fn test_pick_best_physical_skips_virtual_default() {
        let candidates = vec![
            "x-live-Translator Virtual Microphone (x-live-Translator Virtual Microphone)"
                .to_string(),
            "Microphone Array (Realtek(R) Audio)".to_string(),
        ];
        let picked = pick_best_physical_name(
            Some("x-live-Translator Virtual Microphone (x-live-Translator Virtual Microphone)"),
            &candidates,
            &["headset", "microphone array", "microphone"],
        );
        assert_eq!(picked, Some("Microphone Array (Realtek(R) Audio)"));
    }
}
