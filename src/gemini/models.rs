//! Gemini Live audio models. Listing a model does not guarantee access or quota.
use anyhow::{ensure, Result};
use serde::Deserialize;

pub const DEFAULT: &str = "models/gemini-3.1-flash-live-preview";
pub const PRESETS: &[(&str, &str)] = &[
    (DEFAULT, "3.1 Flash Live Preview"),
    ("models/gemini-4-live", "4 Live"),
    ("models/gemini-4-live-translate", "4 Live Translate"),
    ("models/gemini-3.8-live", "3.8 Live"),
    (
        "models/gemini-3.8-live-extended-thinking",
        "3.8 Live Extended Thinking",
    ),
    (
        "models/gemini-3.5-live-translate-preview",
        "3.5 Live Translate Preview",
    ),
    (
        "models/gemini-2.5-flash-native-audio-latest",
        "2.5 Flash Native Audio Latest",
    ),
    (
        "models/gemini-2.5-flash-native-audio-preview-12-2025",
        "2.5 Flash Native Audio Dec 2025",
    ),
    (
        "models/gemini-2.5-flash-native-audio-preview-09-2025",
        "2.5 Flash Native Audio Sep 2025",
    ),
];

pub fn canonical(id: &str) -> String {
    format!(
        "models/{}",
        id.trim().strip_prefix("models/").unwrap_or(id.trim())
    )
}

pub fn label(id: &str) -> &str {
    PRESETS
        .iter()
        .find(|(name, _)| *name == id)
        .map_or(id, |(_, title)| *title)
}

pub fn is_translate(id: &str) -> bool {
    id.contains("-live-translate")
}

pub fn is_legacy_translate(id: &str) -> bool {
    id.contains("3.5-live-translate")
}

fn compatible(id: &str) -> bool {
    id.starts_with("models/gemini-")
        && (id.contains("-live") || id.contains("-native-audio"))
        && ![
            "transcribe",
            "robotics",
            "-tts",
            "embedding",
            "image",
            "lyria",
        ]
        .iter()
        .any(|s| id.contains(s))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    #[serde(default)]
    models: Vec<Entry>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Entry {
    name: String,
    #[serde(default)]
    supported_generation_methods: Vec<String>,
}

fn parse_page(body: &str, ids: &mut Vec<String>) -> Result<Option<String>> {
    let page: Page = serde_json::from_str(body)?;
    for entry in page.models {
        if compatible(&entry.name)
            && entry
                .supported_generation_methods
                .iter()
                .any(|m| m.eq_ignore_ascii_case("bidiGenerateContent"))
            && !ids.contains(&entry.name)
        {
            ids.push(entry.name);
        }
    }
    Ok(page.next_page_token.filter(|t| !t.is_empty()))
}

#[cfg(windows)]
pub fn discover(key: &str) -> Result<Vec<String>> {
    use windows::{
        core::HSTRING,
        Foundation::Uri,
        Web::Http::{Filters::*, HttpClient},
    };
    ensure!(!key.trim().is_empty(), "Enter your API key first.");
    let filter = HttpBaseProtocolFilter::new()?;
    filter.SetAllowAutoRedirect(false)?;
    filter.SetAllowUI(false)?;
    filter.SetCookieUsageBehavior(HttpCookieUsageBehavior::NoCookies)?;
    filter
        .CacheControl()?
        .SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
    filter
        .CacheControl()?
        .SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
    let client = HttpClient::Create(&filter)?;
    client
        .DefaultRequestHeaders()?
        .Append(&"x-goog-api-key".into(), &HSTRING::from(key.trim()))?;
    let root = "https://generativelanguage.googleapis.com/v1beta/models?pageSize=1000";
    let mut url = root.to_owned();
    let mut ids = Vec::new();
    for _ in 0..10 {
        let uri = Uri::CreateUri(&HSTRING::from(&url))?;
        let res = client.GetAsync(&uri)?.get()?;
        let code = res.StatusCode()?.0;
        ensure!(
            code == 200,
            "Model list unavailable (HTTP {code}). Check the key and quota."
        );
        let body = res.Content()?.ReadAsStringAsync()?.get()?.to_string_lossy();
        let Some(next) = parse_page(&body, &mut ids)? else {
            ids.sort_by_key(|id| {
                PRESETS
                    .iter()
                    .position(|(p, _)| p == id)
                    .unwrap_or(usize::MAX)
            });
            return Ok(ids);
        };
        let escaped = Uri::EscapeComponent(&HSTRING::from(next))?;
        url = format!("{root}&pageToken={escaped}");
    }
    anyhow::bail!("Too many model pages")
}

/// Translate accepts language codes, while general Live prompts also accept names.
pub fn language_code(value: &str) -> String {
    let value = value.trim();
    let code = crate::languages::LANGUAGES
        .iter()
        .find(|(_, label)| label.eq_ignore_ascii_case(value))
        .map_or(value, |(code, _)| *code)
        .replace('_', "-")
        .to_ascii_lowercase();
    match code.as_str() {
        "zh-tw" | "zh-hk" | "zh-hant" => "zh-Hant".into(),
        "zh" | "zh-cn" | "zh-hans" => "zh-Hans".into(),
        "pt-br" => "pt-BR".into(),
        "pt" | "pt-pt" => "pt-PT".into(),
        _ => code.split('-').next().unwrap_or("").to_owned(),
    }
}

pub fn supports_target(code: &str) -> bool {
    // Google Live Translate target codes. General Live models use a free-text prompt.
    const TARGETS: &[&str] = &[
        "af", "ak", "am", "ar", "az", "be", "bg", "bn", "ca", "cs", "da", "de", "el", "en", "es",
        "et", "eu", "fa", "fi", "fil", "fr", "gl", "gu", "ha", "he", "hi", "hr", "hu", "hy", "id",
        "is", "it", "ja", "jv", "ka", "kk", "km", "kn", "ko", "lo", "lt", "lv", "mk", "ml", "mn",
        "mr", "ms", "my", "nb", "ne", "nl", "no", "pa", "pl", "pt-BR", "pt-PT", "ro", "ru", "rw",
        "sd", "si", "sk", "sl", "sq", "sr", "su", "sv", "sw", "ta", "te", "th", "tr", "uk", "ur",
        "uz", "vi", "zh-Hans", "zh-Hant", "zu",
    ];
    TARGETS.contains(&language_code(code).as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translation_locales_map_to_supported_codes() {
        assert_eq!(language_code("Hindi"), "hi");
        assert_eq!(language_code("hi_IN"), "hi");
        assert_eq!(language_code("en-IN"), "en");
        assert_eq!(language_code("zh-TW"), "zh-Hant");
        assert_eq!(language_code("pt-BR"), "pt-BR");
        assert!(supports_target("hi") && supports_target("English"));
        assert!(!supports_target("unknown"));
    }

    #[test]
    fn only_voice_models_with_streaming_are_offered() {
        let mut ids = Vec::new();
        let mut models:Vec<_>=PRESETS.iter().map(|(id,_)|serde_json::json!({"name":id,"supportedGenerationMethods":["bidiGenerateContent"]})).collect();
        for id in [
            "gemini-3.5-transcribe-live",
            "gemini-transcribe-live-1",
            "gemini-robotics-er-2-streaming-preview",
            "gemini-tts",
            "gemini-4-live",
        ] {
            models.push(serde_json::json!({"name":format!("models/{id}"),"supportedGenerationMethods":["bidiGenerateContent"]}));
        }
        models.push(serde_json::json!({"name":"models/gemini-next-live","supportedGenerationMethods":["generateContent"]}));
        let body = serde_json::json!({"models":models,"nextPageToken":"page2"}).to_string();
        assert_eq!(
            parse_page(&body, &mut ids).unwrap().as_deref(),
            Some("page2")
        );
        assert_eq!(ids.len(), PRESETS.len());
        assert_eq!(parse_page("{}", &mut ids).unwrap(), None);
    }
}
