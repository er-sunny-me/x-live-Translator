use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use directories::ProjectDirs;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Mode {
    Test,
    Full,
    Transcript,
}

impl Mode {
    pub fn from_str(s: &str) -> Result<Self> {
        match s.to_lowercase().as_str() {
            "test" => Ok(Mode::Test),
            "full" => Ok(Mode::Full),
            "transcript" => Ok(Mode::Transcript),
            _ => anyhow::bail!("Invalid mode: '{}'", s),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    pub gemini_api_key: String,
    pub gemini_model: String,
    pub my_language: String,
    pub target_language: String,
    pub incoming_prompt: String,
    pub outgoing_prompt: String,
    pub mode: Mode,
    pub mic_device: Option<String>,
    pub system_audio_device: Option<String>,
    pub output_device: Option<String>,
    pub virtual_device: Option<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            gemini_api_key: String::new(),
            gemini_model: "models/gemini-3.1-flash-live-preview".to_string(),
            my_language: "hi".to_string(),
            target_language: "en".to_string(),
            incoming_prompt: "You are a strict realtime voice translator.\nYour ONLY job is to translate the incoming speech into {TARGET_LANG}.\nCRITICAL: Do NOT answer the speaker. Do NOT converse. Do NOT say 'Okay' or 'I understand'.\nTranslate EXACTLY what the speaker says, keeping a casual, natural, and modern tone.\nDo not summarize or explain.\nReturn the {TARGET_LANG} translation as natural spoken audio.".to_string(),
            outgoing_prompt: "You are a strict realtime voice translator.\nYour ONLY job is to translate the user's speech into {TARGET_LANG}.\nCRITICAL: Do NOT answer the user. Do NOT converse. Do NOT say 'Okay' or 'I understand'.\nTranslate EXACTLY what the user says, but use a strong 'Generation Z' conversational style, accent, and vocabulary (e.g., using slang like 'bro', 'no cap', 'literally', 'vibes', 'fr', 'bet', 'slay').\nSound like a natural Gen-Z person speaking casually, but keep the exact original meaning.\nReturn the translation as natural spoken audio.".to_string(),
            mode: Mode::Full,
            mic_device: None,
            system_audio_device: None,
            output_device: None,
            virtual_device: Some("VB-Audio".to_string()),
        }
    }
}

impl Config {
    fn get_config_path() -> Result<PathBuf> {
        if let Some(proj_dirs) = ProjectDirs::from("com", "xtranslate", "xtranslate") {
            let dir = proj_dirs.config_dir();
            fs::create_dir_all(dir)?;
            Ok(dir.join("config.json"))
        } else {
            Ok(PathBuf::from("config.json"))
        }
    }

    pub fn load() -> Result<Self> {
        let path = Self::get_config_path()?;
        if path.exists() {
            let content = fs::read_to_string(&path)?;
            let config = serde_json::from_str(&content)?;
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
        if self.gemini_api_key.is_empty() {
            anyhow::bail!("GEMINI_API_KEY is empty");
        }
        Ok(())
    }

    pub fn get_language_display(&self, code: &str) -> String {
        match code {
            "hi" => format!("Hindi ({})", code),
            "en" => format!("English ({})", code),
            "es" => format!("Spanish ({})", code),
            "fr" => format!("French ({})", code),
            "de" => format!("German ({})", code),
            "ja" => format!("Japanese ({})", code),
            "zh" => format!("Chinese ({})", code),
            "ko" => format!("Korean ({})", code),
            "ar" => format!("Arabic ({})", code),
            "ru" => format!("Russian ({})", code),
            _ => code.to_string(),
        }
    }
}
