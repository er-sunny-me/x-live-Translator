use anyhow::Result;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

fn default_model() -> String {
    "models/gemini-3.1-flash-live-preview".to_string()
}

fn default_my_language() -> String {
    "hi".to_string()
}

fn default_target_language() -> String {
    "en".to_string()
}

fn legacy_incoming_prompt() -> String {
    "You are a strict realtime voice translator.\nYour ONLY job is to translate the incoming speech into {TARGET_LANG}.\nCRITICAL: Do NOT answer the speaker. Do NOT converse. Do NOT say 'Okay' or 'I understand'.\nTranslate EXACTLY what the speaker says, keeping a casual, natural, and modern tone.\nDo not summarize or explain.\nReturn the {TARGET_LANG} translation as natural spoken audio.".to_string()
}

fn legacy_outgoing_prompt() -> String {
    "You are a strict realtime voice translator.\nYour ONLY job is to translate the user's speech into {TARGET_LANG}.\nCRITICAL: Do NOT answer the user. Do NOT converse. Do NOT say 'Okay' or 'I understand'.\nTranslate EXACTLY what the user says, but use a strong 'Generation Z' conversational style, accent, and vocabulary (e.g., using slang like 'bro', 'no cap', 'literally', 'vibes', 'fr', 'bet', 'slay').\nSound like a natural Gen-Z person speaking casually, but keep the exact original meaning.\nReturn the translation as natural spoken audio.".to_string()
}

fn default_incoming_prompt() -> String {
    "Translate speech into {TARGET_LANG} faithfully. Keep the speaker's wording, tone, names, numbers, negations and questions. Never add slang, greetings, explanations or replies. Stay silent for noise, silence or unintelligible speech.".into()
}

fn default_outgoing_prompt() -> String {
    default_incoming_prompt()
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    #[default]
    TwoWay,
    TargetToUser,
    UserToTarget,
}

impl Direction {
    pub fn system(self) -> bool {
        self != Self::UserToTarget
    }
    pub fn mic(self) -> bool {
        self != Self::TargetToUser
    }
    pub fn ready(self, [system, mic]: [bool; 2]) -> bool {
        (!self.system() || system) && (!self.mic() || mic)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub direction: Direction,
    pub mic_threshold: u16,
    pub echo_protection: bool,
    pub hear_translation: bool,
    #[cfg_attr(windows, serde(with = "protected_key"))]
    pub gemini_api_key: String,
    pub gemini_model: String,
    pub my_language: String,
    pub target_language: String,
    pub incoming_prompt: String,
    pub outgoing_prompt: String,
    pub mic_device: Option<String>,
    pub system_audio_device: Option<String>,
    pub output_device: Option<String>,
    /// Optional Virtual Mic Mode (OFF by default for Zero-Driver out-of-the-box usage).
    pub virtual_mic_mode: bool,
    pub virtual_mic_device: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            direction: Direction::default(),
            mic_threshold: 80,
            echo_protection: true,
            hear_translation: true,
            gemini_api_key: String::new(),
            gemini_model: default_model(),
            my_language: default_my_language(),
            target_language: default_target_language(),
            incoming_prompt: default_incoming_prompt(),
            outgoing_prompt: default_outgoing_prompt(),
            mic_device: None,
            system_audio_device: None,
            output_device: None,
            virtual_mic_mode: false,
            virtual_mic_device: None,
        }
    }
}

#[derive(PartialEq, Eq, Debug)]
pub enum MicOutput {
    Off,
    Captions,
    Speakers,
    VirtualMic,
}

impl Config {
    pub fn mic_output(&self) -> MicOutput {
        if !self.direction.mic() {
            MicOutput::Off
        } else if self.virtual_mic_mode {
            MicOutput::VirtualMic
        } else if self.hear_translation {
            MicOutput::Speakers
        } else {
            MicOutput::Captions
        }
    }

    /// Resolves `%APPDATA%\x-live-Translator` (never the read-only installation folder)
    /// so the app complies with Microsoft Store (MSIX) packaging rules.
    pub fn resolve_app_data_dir() -> PathBuf {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            PathBuf::from(appdata).join("x-live-Translator")
        } else if let Some(proj_dirs) =
            ProjectDirs::from("com", "x-live-Translator", "x-live-Translator")
        {
            proj_dirs.config_dir().to_path_buf()
        } else {
            PathBuf::from("x-live-Translator")
        }
    }

    pub fn app_data_dir() -> Result<PathBuf> {
        let dir = Self::resolve_app_data_dir();
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    pub fn get_config_path() -> Result<PathBuf> {
        Ok(Self::app_data_dir()?.join("config.json"))
    }

    pub fn get_logs_dir() -> Result<PathBuf> {
        let dir = Self::app_data_dir()?.join("logs");
        fs::create_dir_all(&dir)?;
        Ok(dir)
    }

    fn migrate_prompts(&mut self) {
        if self.outgoing_prompt == legacy_outgoing_prompt() {
            self.outgoing_prompt = default_outgoing_prompt();
        }
        if self.incoming_prompt == legacy_incoming_prompt() {
            self.incoming_prompt = default_incoming_prompt();
        }
    }
    pub fn load() -> Result<Self> {
        let path = Self::get_config_path()?;
        if path.exists() {
            let content = fs::read_to_string(&path)?;
            let mut config: Self = serde_json::from_str(&content)?;
            config.migrate_prompts();
            Ok(config)
        } else {
            Ok(Config::default())
        }
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::get_config_path()?;
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        if self.my_language.trim().is_empty() || self.target_language.trim().is_empty() {
            anyhow::bail!("Enter both languages.");
        }
        if self.gemini_api_key.trim().is_empty() {
            anyhow::bail!("Gemini API key is empty. Please enter your API key in Settings.");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_app_data_dir_resolves_to_x_live_translator() {
        let dir = Config::resolve_app_data_dir();
        assert!(dir.ends_with("x-live-Translator"));
    }

    #[test]
    fn outgoing_audio_follows_route() {
        let mut cfg = Config::default();
        assert_eq!(cfg.mic_output(), MicOutput::Speakers);
        cfg.direction = Direction::UserToTarget;
        assert_eq!(cfg.mic_output(), MicOutput::Speakers);
        cfg.hear_translation = false;
        assert_eq!(cfg.mic_output(), MicOutput::Captions);
        cfg.virtual_mic_mode = true;
        assert_eq!(cfg.mic_output(), MicOutput::VirtualMic);
        cfg.direction = Direction::TargetToUser;
        assert_eq!(cfg.mic_output(), MicOutput::Off);
    }
    #[test]
    fn direction_defaults_and_roundtrips() {
        let legacy: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.direction, Direction::TwoWay);
        assert!(legacy.echo_protection);
        for (direction, system, mic) in [
            (Direction::TwoWay, true, true),
            (Direction::TargetToUser, true, false),
            (Direction::UserToTarget, false, true),
        ] {
            let cfg = Config {
                direction,
                ..Default::default()
            };
            let loaded: Config =
                serde_json::from_str(&serde_json::to_string(&cfg).unwrap()).unwrap();
            assert_eq!(loaded.direction, direction);
            assert_eq!((direction.system(), direction.mic()), (system, mic));
            assert!(direction.ready([system, mic]));
            assert!(!direction.ready([!system, !mic]));
        }
    }
    #[test]
    fn test_default_config_is_zero_driver() {
        let cfg = Config::default();
        assert!(!cfg.virtual_mic_mode);
        assert!(cfg.virtual_mic_device.is_none());
    }
    #[test]
    fn migrate_only_old_defaults() {
        let mut c = Config {
            outgoing_prompt: legacy_outgoing_prompt(),
            incoming_prompt: "custom".into(),
            ..Default::default()
        };
        c.migrate_prompts();
        assert_eq!(c.outgoing_prompt, default_outgoing_prompt());
        assert!(!c.outgoing_prompt.contains("no cap"));
        assert_eq!(c.incoming_prompt, "custom");
    }
}

#[cfg(windows)]
mod protected_key {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde::{Deserialize, Deserializer, Serializer};
    use windows::Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };

    const PREFIX: &str = "dpapi:";
    fn transform(bytes: &[u8], encrypt: bool) -> anyhow::Result<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len().try_into()?,
            pbData: bytes.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
        // Both calls read the input synchronously. Windows allocates the result with LocalAlloc.
        unsafe {
            if encrypt {
                CryptProtectData(
                    &input,
                    None,
                    None,
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )?;
            } else {
                CryptUnprotectData(
                    &input,
                    None,
                    None,
                    None,
                    None,
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )?;
            }
            anyhow::ensure!(!output.pbData.is_null(), "Missing DPAPI output");
            let result = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
            let _ = LocalFree(HLOCAL(output.pbData.cast()));
            Ok(result)
        }
    }
    pub fn serialize<S: Serializer>(value: &str, s: S) -> Result<S::Ok, S::Error> {
        if value.is_empty() {
            return s.serialize_str("");
        }
        let blob = transform(value.as_bytes(), true).map_err(serde::ser::Error::custom)?;
        s.serialize_str(&format!("{PREFIX}{}", STANDARD.encode(blob)))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
        let value = String::deserialize(d)?;
        let Some(encoded) = value.strip_prefix(PREFIX) else {
            return Ok(value);
        };
        let blob = STANDARD.decode(encoded).map_err(serde::de::Error::custom)?;
        String::from_utf8(transform(&blob, false).map_err(serde::de::Error::custom)?)
            .map_err(serde::de::Error::custom)
    }
    #[test]
    fn legacy_key_roundtrip() {
        let cfg: super::Config =
            serde_json::from_str(r#"{"gemini_api_key":"test-key-123"}"#).unwrap();
        let saved = serde_json::to_string(&cfg).unwrap();
        assert!(!saved.contains("test-key-123"));
        assert_eq!(
            serde_json::from_str::<super::Config>(&saved)
                .unwrap()
                .gemini_api_key,
            "test-key-123"
        );
    }
}
