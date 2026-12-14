use anyhow::Result;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

pub(crate) fn default_model() -> String {
    crate::gemini::models::DEFAULT.to_owned()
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
    TwoWay,
    #[default]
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
    // Empty overrides inherit the shared model in existing settings.
    pub incoming_model: String,
    pub outgoing_model: String,
    pub incoming_voice: Option<String>,
    pub outgoing_voice: Option<String>,
    pub preview_on_select: bool,
    pub my_language: String,
    pub target_language: String,
    pub incoming_prompt: String,
    pub outgoing_prompt: String,
    pub mic_device: Option<String>,
    pub system_audio_device: Option<String>,
    pub output_device: Option<String>,
    /// Optional target process name for WASAPI Process Loopback (None = exclude self PID, capture all other audio).
    #[serde(default)]
    pub target_process: Option<String>,
    /// Optional Speak to Call / Virtual Mic Mode (OFF by default; routes outgoing TTS to VB-Cable).
    pub virtual_mic_mode: bool,
    /// Whether the 3-step first-launch guided tour has been completed or skipped.
    #[serde(default)]
    pub tour_completed: bool,
    pub popup: crate::popup::Preferences,
    #[serde(skip)]
    pub load_failed: bool,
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
            incoming_model: String::new(),
            outgoing_model: String::new(),
            incoming_voice: None,
            outgoing_voice: None,
            preview_on_select: true,
            my_language: default_my_language(),
            target_language: default_target_language(),
            incoming_prompt: default_incoming_prompt(),
            outgoing_prompt: default_outgoing_prompt(),
            mic_device: None,
            system_audio_device: None,
            output_device: None,
            target_process: None,
            virtual_mic_mode: false,
            tour_completed: false,
            popup: Default::default(),
            load_failed: false,
        }
    }
}

#[derive(PartialEq, Eq, Debug)]
pub enum MicOutput {
    Off,
    Captions,
    Speakers,
    VbCable,
}

impl Config {
    pub fn mic_output(&self) -> MicOutput {
        if !self.direction.mic() {
            MicOutput::Off
        } else if self.virtual_mic_mode {
            MicOutput::VbCable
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
    pub fn load_from_path(path: &std::path::Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(content) => {
                let mut config: Self = serde_json::from_str(&content)?;
                config.migrate_prompts();
                Ok(config)
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn load() -> Result<Self> {
        let path = Self::get_config_path()?;
        Self::load_from_path(&path)
    }

    pub fn save_to_path(&self, path: &std::path::Path) -> Result<()> {
        anyhow::ensure!(
            !self.load_failed,
            "Settings could not be read. Use Recover settings to back up the existing file first."
        );
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        // Never truncate the last good settings if serialization or writing fails.
        let mut temp = tempfile::NamedTempFile::new_in(
            path.parent().unwrap_or_else(|| std::path::Path::new(".")),
        )?;
        std::io::Write::write_all(&mut temp, json.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }

    pub fn recover(&mut self, path: &std::path::Path) -> Result<PathBuf> {
        anyhow::ensure!(self.load_failed, "Settings were already loaded");
        let backup = path.with_extension(format!(
            "json.{}.bak",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        fs::copy(path, &backup)?;
        self.load_failed = false;
        if let Err(err) = self.save_to_path(path) {
            self.load_failed = true;
            return Err(err);
        }
        Ok(backup)
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::get_config_path()?;
        self.save_to_path(&path)
    }

    pub fn model_id(&self, direction_model: &str) -> String {
        let id = if direction_model.trim().is_empty() {
            self.gemini_model.trim()
        } else {
            direction_model.trim()
        };
        crate::gemini::models::canonical(id)
    }

    pub fn voice_label(&self, incoming: bool) -> &str {
        let (model, voice) = if incoming {
            (&self.incoming_model, &self.incoming_voice)
        } else {
            (&self.outgoing_model, &self.outgoing_voice)
        };
        let model = if model.trim().is_empty() {
            &self.gemini_model
        } else {
            model
        };
        if crate::gemini::models::is_legacy_translate(model) {
            "Auto"
        } else {
            voice.as_deref().unwrap_or("Default")
        }
    }

    pub fn validate_models(&self) -> Result<()> {
        for (label, id) in [
            ("Shared", &self.gemini_model),
            ("Target to user", &self.incoming_model),
            ("User to target", &self.outgoing_model),
        ] {
            let full = self.model_id(id);
            let name = &full["models/".len()..];
            anyhow::ensure!(
                !name.is_empty()
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_')),
                "{label} model ID is invalid. Check Settings > API."
            );
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<()> {
        if self.my_language.trim().is_empty() || self.target_language.trim().is_empty() {
            anyhow::bail!("Enter both languages.");
        }
        if self.gemini_api_key.trim().is_empty() {
            anyhow::bail!("Enter your Gemini API key in Settings > API.");
        }
        self.validate_models()?;
        for (enabled, direction, model, target) in [
            (
                self.direction.system(),
                "Incoming",
                &self.incoming_model,
                &self.my_language,
            ),
            (
                self.direction.mic(),
                "Outgoing",
                &self.outgoing_model,
                &self.target_language,
            ),
        ] {
            if enabled && crate::gemini::models::is_translate(&self.model_id(model)) {
                anyhow::ensure!(crate::gemini::models::supports_target(target),
                    "{direction} Live Translate does not support '{target}' as a target. Change the language or select a general Live model in Settings > API.");
            }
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
    fn old_settings_keep_the_shared_model_and_default_voices() {
        let mut cfg: Config =
            serde_json::from_str(r#"{"gemini_model":"models/original"}"#).unwrap();
        assert_eq!(cfg.incoming_voice, None);
        assert_eq!(cfg.outgoing_voice, None);
        assert_eq!(cfg.model_id(&cfg.incoming_model), "models/original");
        assert_eq!(cfg.model_id(&cfg.outgoing_model), "models/original");
        cfg.incoming_voice = Some("Aoede".into());
        cfg.outgoing_voice = Some("Kore".into());
        cfg.outgoing_model = " custom-live ".into();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        cfg.save_to_path(&path).unwrap();
        let saved = Config::load_from_path(&path).unwrap();
        assert_eq!(saved.incoming_voice.as_deref(), Some("Aoede"));
        assert_eq!(saved.outgoing_voice.as_deref(), Some("Kore"));
        assert_eq!(saved.model_id(&saved.incoming_model), "models/original");
        assert_eq!(saved.model_id(&saved.outgoing_model), "models/custom-live");
        cfg.incoming_model = "models/".into();
        assert!(cfg.validate_models().is_err());
    }

    #[test]
    fn outgoing_audio_follows_route() {
        let mut cfg = Config::default();
        assert_eq!(cfg.mic_output(), MicOutput::Off);
        cfg.direction = Direction::TwoWay;
        assert_eq!(cfg.mic_output(), MicOutput::Speakers);
        cfg.direction = Direction::UserToTarget;
        assert_eq!(cfg.mic_output(), MicOutput::Speakers);
        cfg.hear_translation = false;
        assert_eq!(cfg.mic_output(), MicOutput::Captions);
        cfg.virtual_mic_mode = true;
        assert_eq!(cfg.mic_output(), MicOutput::VbCable);
        cfg.direction = Direction::TargetToUser;
        assert_eq!(cfg.mic_output(), MicOutput::Off);
    }
    #[test]
    fn legacy_output_selection_cannot_override_the_cable() {
        let mut cfg: Config = serde_json::from_str(
            r#"{
                "direction":"two_way",
                "virtual_mic_mode":true,
                "virtual_mic_device":"Speakers (Other Virtual Microphone)"
            }"#,
        )
        .unwrap();
        assert_eq!(cfg.mic_output(), MicOutput::VbCable);
        assert!(!serde_json::to_string(&cfg)
            .unwrap()
            .contains("virtual_mic_device"));
        cfg.direction = Direction::TargetToUser;
        assert_eq!(cfg.mic_output(), MicOutput::Off);
        cfg.direction = Direction::UserToTarget;
        assert_eq!(cfg.mic_output(), MicOutput::VbCable);
    }
    #[test]
    fn direction_defaults_and_roundtrips() {
        let legacy: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.direction, Direction::TargetToUser);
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
        assert_eq!(cfg.mic_output(), MicOutput::Off);
    }
    #[test]
    fn tour_completed_defaults_false_and_persists_in_config_json() {
        let legacy: Config = serde_json::from_str("{}").unwrap();
        assert!(!legacy.tour_completed);
        assert!(!Config::default().tour_completed);

        let config_path = Config::resolve_app_data_dir().join("config.json");
        assert!(
            config_path.ends_with(std::path::Path::new("x-live-Translator").join("config.json"))
        );

        let temp_dir = std::env::temp_dir().join(format!(
            "x_live_translator_tour_test_{}",
            std::process::id()
        ));
        let temp_cfg_path = temp_dir.join("x-live-Translator").join("config.json");
        let _ = fs::remove_dir_all(&temp_dir);

        let cfg = Config {
            tour_completed: true,
            ..Default::default()
        };
        cfg.save_to_path(&temp_cfg_path).unwrap();

        let reloaded = Config::load_from_path(&temp_cfg_path).unwrap();
        assert!(reloaded.tour_completed);

        let _ = fs::remove_dir_all(&temp_dir);
    }
    #[test]
    fn saved_overlay_and_language_survive_an_atomic_update() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        let mut cfg = Config {
            my_language: "ta".into(),
            target_language: "ja".into(),
            ..Default::default()
        };
        cfg.save_to_path(&path).unwrap();
        cfg.popup.compact = true;
        cfg.popup.opacity = 0.64;
        cfg.popup.filter = crate::popup::PopupFilter::Incoming;
        cfg.save_to_path(&path).unwrap();
        let loaded = Config::load_from_path(&path).unwrap();
        assert_eq!(loaded.popup.filter, crate::popup::PopupFilter::Incoming);
        assert_eq!(loaded.popup.opacity, 0.64);
        assert!(loaded.popup.compact);
        assert_eq!(loaded.my_language, "ta");
        assert_eq!(loaded.target_language, "ja");
    }
    #[test]
    fn cannot_overwrite_unreadable_settings_without_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.json");
        fs::write(&path, "broken").unwrap();
        assert!(Config::load_from_path(&path).is_err());
        let mut cfg = Config {
            load_failed: true,
            tour_completed: true,
            ..Default::default()
        };
        assert!(cfg.save_to_path(&path).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "broken");
        let backup = cfg.recover(&path).unwrap();
        assert_eq!(fs::read_to_string(backup).unwrap(), "broken");
        assert!(Config::load_from_path(&path).unwrap().tour_completed);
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
