mod art;
pub mod crypto;
pub mod http;
pub mod loopback;
pub mod providers;
pub mod ui;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::sync::{mpsc, oneshot};

pub type Timestamp = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AuthProvider {
    Google,
    GitHub,
    Microsoft,
    Guest,
}

impl AuthProvider {
    pub fn label(self) -> &'static str {
        match self {
            Self::Google => "Google",
            Self::GitHub => "GitHub",
            Self::Microsoft => "Microsoft",
            Self::Guest => "Guest",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuthSession {
    pub id: String,
    pub name: String,
    pub email: Option<String>,
    pub avatar_url: Option<String>,
    pub provider: AuthProvider,
    pub is_guest: bool,
    #[cfg_attr(windows, serde(with = "protected_opt_token"))]
    pub access_token: Option<String>,
    #[cfg_attr(windows, serde(with = "protected_opt_token"))]
    pub refresh_token: Option<String>,
    pub expires_at: Option<Timestamp>,
}

impl AuthSession {
    pub fn guest() -> Self {
        Self {
            id: "guest".to_string(),
            name: "Guest".to_string(),
            email: None,
            avatar_url: None,
            provider: AuthProvider::Guest,
            is_guest: true,
            access_token: None,
            refresh_token: None,
            expires_at: None,
        }
    }

    fn can_resume(&self, now: Timestamp) -> bool {
        if self.is_guest || self.provider == AuthProvider::Guest {
            return self.is_guest && self.provider == AuthProvider::Guest && self.id == "guest";
        }
        !self.id.trim().is_empty()
            && self.access_token.as_ref().is_some_and(|s| !s.is_empty())
            && self.expires_at.is_none_or(|deadline| deadline > now)
    }

    pub fn load_from_path(path: &Path) -> Result<Option<Self>> {
        match fs::read_to_string(path) {
            Ok(content) => Ok(Some(serde_json::from_str(&content)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save_to_path(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        let mut temp =
            tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| Path::new(".")))?;
        std::io::Write::write_all(&mut temp, json.as_bytes())?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }

    fn clear_saved(path: &Path) -> Result<()> {
        match fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

pub fn now_unix_secs() -> Timestamp {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as Timestamp)
        .unwrap_or(0)
}

#[derive(Clone, Default)]
pub struct OAuthConfig {
    pub google_client_id: String,
    pub google_client_secret: String,
    pub github_client_id: String,
    pub github_client_secret: String,
    pub microsoft_client_id: String,
    pub redirect_port: u16,
}

impl OAuthConfig {
    pub fn enabled(&self, provider: AuthProvider) -> bool {
        match provider {
            AuthProvider::Google => !self.google_client_id.is_empty(),
            AuthProvider::GitHub => !self.github_client_id.is_empty(),
            AuthProvider::Microsoft => !self.microsoft_client_id.is_empty(),
            AuthProvider::Guest => true,
        }
    }
    pub fn load() -> Self {
        let mut file_vars = HashMap::new();
        // A packaged desktop app can include public client IDs, never client secrets.
        for (key, value) in [
            (
                "GOOGLE_CLIENT_ID",
                option_env!("XTRANSLATE_GOOGLE_CLIENT_ID"),
            ),
            (
                "GITHUB_CLIENT_ID",
                option_env!("XTRANSLATE_GITHUB_CLIENT_ID"),
            ),
            (
                "MICROSOFT_CLIENT_ID",
                option_env!("XTRANSLATE_MICROSOFT_CLIENT_ID"),
            ),
        ] {
            if let Some(value) = value {
                file_vars.insert(key.into(), value.trim().to_owned());
            }
        }
        for path in candidate_env_paths() {
            if let Ok(content) = fs::read_to_string(&path) {
                parse_dotenv_into(&content, &mut file_vars);
            }
        }
        let read = |key: &str| -> String {
            std::env::var(key)
                .ok()
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .or_else(|| file_vars.get(key).cloned())
                .unwrap_or_default()
        };
        let redirect_port = read("OAUTH_REDIRECT_PORT")
            .parse::<u16>()
            .ok()
            .unwrap_or(54321);

        Self {
            google_client_id: read("GOOGLE_CLIENT_ID"),
            google_client_secret: read("GOOGLE_CLIENT_SECRET"),
            github_client_id: read("GITHUB_CLIENT_ID"),
            github_client_secret: read("GITHUB_CLIENT_SECRET"),
            microsoft_client_id: read("MICROSOFT_CLIENT_ID"),
            redirect_port,
        }
    }
}

fn candidate_env_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    paths.push(crate::config::Config::resolve_app_data_dir().join(".env"));
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join(".env"));
        }
    }
    // Cargo builds also accept a project .env. Never load from an arbitrary launch folder.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(target) = exe
            .parent()
            .and_then(Path::parent)
            .filter(|p| p.ends_with("target"))
        {
            if let Some(root) = target.parent().filter(|p| p.join("Cargo.toml").is_file()) {
                paths.push(root.join(".env"));
            }
        }
    }
    paths
}

fn parse_dotenv_into(content: &str, out: &mut HashMap<String, String>) {
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").map(str::trim).unwrap_or(line);
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim();
        if key.is_empty() {
            continue;
        }
        let mut val = v.trim();
        if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
            || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
        {
            val = &val[1..val.len() - 1];
        }
        out.insert(key.to_owned(), val.to_owned());
    }
}

#[derive(Debug, Clone)]
pub enum AuthEvent {
    WaitingBrowser(AuthProvider),
    DeviceCode {
        provider: AuthProvider,
        user_code: String,
        verification_uri: String,
        deadline: std::time::Instant,
    },
    Exchanging(AuthProvider),
    Completed(AuthSession),
    Failed(String),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum AuthPhase {
    #[default]
    Idle,
    Setup(AuthProvider),
    Starting(AuthProvider),
    WaitingBrowser(AuthProvider),
    DeviceCode {
        provider: AuthProvider,
        user_code: String,
        verification_uri: String,
        deadline: std::time::Instant,
    },
    Exchanging(AuthProvider),
}

impl AuthPhase {
    pub fn is_busy(&self) -> bool {
        !matches!(self, Self::Idle | Self::Setup(_))
    }
}

pub struct AuthState {
    pub session: Option<AuthSession>,
    session_path: PathBuf,
    pub show_login: bool,
    pub phase: AuthPhase,
    pub error: Option<String>,
    pub notice: Option<String>,
    pub remember: bool,
    pub copied: bool,
    pub config: OAuthConfig,
    last_provider: Option<AuthProvider>,
    task: Option<tokio::task::AbortHandle>,
    cancel_tx: Option<oneshot::Sender<()>>,
    events_rx: Option<mpsc::UnboundedReceiver<AuthEvent>>,
}

impl Default for AuthState {
    fn default() -> Self {
        Self {
            session: None,
            session_path: crate::config::Config::resolve_app_data_dir().join("auth_session.json"),
            show_login: true,
            phase: AuthPhase::Idle,
            error: None,
            notice: None,
            remember: true,
            copied: false,
            config: OAuthConfig::default(),
            last_provider: None,
            task: None,
            cancel_tx: None,
            events_rx: None,
        }
    }
}

impl AuthState {
    pub fn load_or_default() -> Self {
        Self {
            config: OAuthConfig::load(),
            ..Default::default()
        }
        .restore()
    }

    fn restore(mut self) -> Self {
        match AuthSession::load_from_path(&self.session_path) {
            Ok(Some(session)) if session.can_resume(now_unix_secs()) => {
                self.session = Some(session);
                self.show_login = false;
            }
            Ok(Some(_)) => {
                self.error = Some("Your session expired. Sign in again or use guest mode.".into());
            }
            Ok(None) => {}
            Err(_) => {
                self.error =
                    Some("We couldn't read your saved session. Please sign in again.".into())
            }
        }
        self
    }

    pub fn needs_gate(&self) -> bool {
        self.session.is_none() || self.show_login
    }

    pub fn start_login(
        &mut self,
        rt: &tokio::runtime::Runtime,
        provider: AuthProvider,
        ctx: &eframe::egui::Context,
    ) {
        if self.phase.is_busy() {
            return;
        }
        if provider == AuthProvider::Guest {
            self.continue_as_guest();
            return;
        }
        self.cancel();
        self.error = None;
        self.last_provider = Some(provider);
        self.config = OAuthConfig::load();
        if !self.config.enabled(provider) {
            self.phase = AuthPhase::Setup(provider);
            return;
        }
        self.phase = AuthPhase::Starting(provider);
        let config = self.config.clone();
        let (event_tx, event_rx) = mpsc::unbounded_channel();
        let (cancel_tx, cancel_rx) = oneshot::channel();
        self.cancel_tx = Some(cancel_tx);
        self.events_rx = Some(event_rx);
        let repaint = ctx.clone();

        let task = rt.spawn(async move {
            let res =
                providers::run_oauth_flow(provider, config, event_tx.clone(), cancel_rx).await;
            match res {
                Ok(session) => {
                    let _ = event_tx.send(AuthEvent::Completed(session));
                }
                Err(err) => {
                    let _ = event_tx.send(AuthEvent::Failed(err.to_string()));
                }
            }
            repaint.request_repaint();
        });
        self.task = Some(task.abort_handle());
    }

    pub fn continue_as_guest(&mut self) {
        self.cancel();
        self.finish(AuthSession::guest());
    }

    fn finish(&mut self, session: AuthSession) {
        if !session.can_resume(now_unix_secs()) {
            self.error = Some(
                "The provider returned an incomplete or expired session. Please try again.".into(),
            );
            return;
        }
        self.error = None;
        self.notice = None;
        if self.remember {
            if session.save_to_path(&self.session_path).is_err() {
                self.notice = Some(
                    "Couldn't remember this session. Check access to your app data folder.".into(),
                );
            }
        } else if AuthSession::clear_saved(&self.session_path).is_err() {
            self.error = Some(
                "Couldn't remove the previous session. Check access to your app data folder."
                    .into(),
            );
            return;
        }
        self.session = Some(session);
        self.config = OAuthConfig::default();
        self.show_login = false;
        self.last_provider = None;
    }

    pub fn open_sign_in(&mut self) {
        self.cancel();
        self.config = OAuthConfig::load();
        self.error = None;
        self.show_login = true;
    }

    pub fn return_to_guest(&mut self) {
        self.cancel();
        self.error = None;
        if self.session.is_some() {
            self.show_login = false;
        }
    }

    pub fn cancel(&mut self) {
        self.last_provider = None;
        self.copied = false;
        self.error = None;
        if let Some(task) = self.task.take() {
            task.abort();
        }
        if let Some(tx) = self.cancel_tx.take() {
            let _ = tx.send(());
        }
        self.events_rx = None;
        self.phase = AuthPhase::Idle;
    }

    pub fn sign_out(&mut self) {
        self.cancel();
        self.error = None;
        if AuthSession::clear_saved(&self.session_path).is_err() {
            self.notice = Some(
                "Sign-out failed. Check access to your app data folder, then try again.".into(),
            );
            return;
        }
        self.notice = None;
        self.config = OAuthConfig::load();
        self.session = None;
        self.show_login = true;
    }

    pub fn poll(&mut self, ctx: &eframe::egui::Context) {
        let Some(mut rx) = self.events_rx.take() else {
            return;
        };
        let mut finished = false;
        loop {
            let ev = match rx.try_recv() {
                Ok(ev) => ev,
                Err(mpsc::error::TryRecvError::Empty) => break,
                Err(mpsc::error::TryRecvError::Disconnected) => {
                    AuthEvent::Failed("Sign-in was interrupted. Please try again.".into())
                }
            };
            match ev {
                AuthEvent::WaitingBrowser(provider) => {
                    self.phase = AuthPhase::WaitingBrowser(provider);
                }
                AuthEvent::DeviceCode {
                    provider,
                    user_code,
                    verification_uri,
                    deadline,
                } => {
                    self.phase = AuthPhase::DeviceCode {
                        provider,
                        user_code,
                        verification_uri,
                        deadline,
                    };
                }
                AuthEvent::Exchanging(provider) => {
                    self.phase = AuthPhase::Exchanging(provider);
                }
                AuthEvent::Completed(session) => {
                    self.finish(session);
                    finished = true;
                    break;
                }
                AuthEvent::Failed(message) => {
                    self.error = Some(message);
                    finished = true;
                    break;
                }
            }
        }
        if finished {
            self.phase = AuthPhase::Idle;
            self.cancel_tx = None;
            self.task = None;
        } else {
            self.events_rx = Some(rx);
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }
}

#[cfg(windows)]
mod protected_opt_token {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use serde::{Deserialize, Deserializer, Serializer};
    use windows::Win32::{
        Foundation::{LocalFree, HLOCAL},
        Security::Cryptography::{
            CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
        },
    };

    const DPAPI_PREFIX: &str = "dpapi:";
    const FALLBACK_PREFIX: &str = "plain:";

    fn transform(bytes: &[u8], encrypt: bool) -> anyhow::Result<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: bytes.len().try_into()?,
            pbData: bytes.as_ptr().cast_mut(),
        };
        let mut output = CRYPT_INTEGER_BLOB::default();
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

    pub fn serialize<S: Serializer>(value: &Option<String>, s: S) -> Result<S::Ok, S::Error> {
        let Some(token) = value.as_deref() else {
            return s.serialize_none();
        };
        if token.is_empty() {
            return s.serialize_some("");
        }
        match transform(token.as_bytes(), true) {
            Ok(blob) => s.serialize_some(&format!("{DPAPI_PREFIX}{}", STANDARD.encode(blob))),
            Err(e) => Err(serde::ser::Error::custom(e)),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
        let Some(value) = Option::<String>::deserialize(d)? else {
            return Ok(None);
        };
        if let Some(encoded) = value.strip_prefix(DPAPI_PREFIX) {
            let blob = STANDARD.decode(encoded).map_err(serde::de::Error::custom)?;
            let plain = transform(&blob, false).map_err(serde::de::Error::custom)?;
            return String::from_utf8(plain)
                .map(Some)
                .map_err(serde::de::Error::custom);
        }
        if let Some(plain) = value.strip_prefix(FALLBACK_PREFIX) {
            return Ok(Some(plain.to_owned()));
        }
        Ok(Some(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotenv_parser_ignores_comments_and_unquotes_values() {
        let mut map = HashMap::new();
        parse_dotenv_into(
            "# comment\nGOOGLE_CLIENT_ID=\"abc-123\"\nexport GITHUB_CLIENT_ID='gh_456'\nOAUTH_REDIRECT_PORT=54321\n",
            &mut map,
        );
        assert_eq!(
            map.get("GOOGLE_CLIENT_ID").map(String::as_str),
            Some("abc-123")
        );
        assert_eq!(
            map.get("GITHUB_CLIENT_ID").map(String::as_str),
            Some("gh_456")
        );
        assert_eq!(
            map.get("OAUTH_REDIRECT_PORT").map(String::as_str),
            Some("54321")
        );
    }

    #[test]
    fn auth_session_roundtrips_with_encrypted_tokens_and_guest_mode() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("auth_session.json");

        let session = AuthSession {
            id: "123".into(),
            name: "Alex".into(),
            email: Some("alex@example.com".into()),
            avatar_url: Some("https://example.com/avatar.png".into()),
            provider: AuthProvider::Google,
            is_guest: false,
            access_token: Some("secret-access-token".into()),
            refresh_token: Some("secret-refresh-token".into()),
            expires_at: Some(1_800_000_000),
        };
        session.save_to_path(&path).unwrap();
        let raw = fs::read_to_string(&path).unwrap();
        assert!(!raw.contains("secret-access-token"));
        assert!(!raw.contains("secret-refresh-token"));

        let loaded = AuthSession::load_from_path(&path).unwrap().unwrap();
        assert_eq!(loaded.id, "123");
        assert_eq!(loaded.provider, AuthProvider::Google);
        assert_eq!(loaded.access_token.as_deref(), Some("secret-access-token"));
        assert_eq!(
            loaded.refresh_token.as_deref(),
            Some("secret-refresh-token")
        );

        let guest = AuthSession::guest();
        assert!(guest.is_guest);
        assert_eq!(guest.provider, AuthProvider::Guest);
        assert_eq!(guest.name, "Guest");
    }

    #[test]
    fn guest_can_return_or_forget_without_affecting_other_settings() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let fresh = || {
            AuthState {
                session_path: path.clone(),
                ..Default::default()
            }
            .restore()
        };
        let mut a = fresh();
        assert!(a.needs_gate());
        a.continue_as_guest();
        assert!(!a.needs_gate());
        let mut a = fresh();
        assert!(a.session.as_ref().unwrap().is_guest);
        a.open_sign_in();
        assert!(a.needs_gate());
        a.return_to_guest();
        assert!(!a.needs_gate());
        a.sign_out();
        assert!(!path.exists() && fresh().needs_gate());
        a.remember = false;
        a.continue_as_guest();
        assert!(!a.needs_gate() && fresh().needs_gate());
    }

    #[test]
    fn cancelled_attempt_cannot_replace_a_later_session() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = AuthState {
            session_path: dir.path().join("session.json"),
            ..Default::default()
        };
        let ctx = eframe::egui::Context::default();
        let (tx, rx) = mpsc::unbounded_channel();
        a.events_rx = Some(rx);
        tx.send(AuthEvent::WaitingBrowser(AuthProvider::Google))
            .unwrap();
        a.poll(&ctx);
        assert!(a.phase.is_busy());
        tx.send(AuthEvent::Completed(AuthSession::guest())).unwrap();
        a.cancel();
        a.poll(&ctx);
        assert!(a.needs_gate() && !a.session_path.exists());
        let (tx, rx) = mpsc::unbounded_channel();
        a.events_rx = Some(rx);
        drop(tx);
        a.poll(&ctx);
        assert!(a.error.is_some() && !a.phase.is_busy());
    }

    #[test]
    fn expired_and_unreadable_profiles_return_to_the_welcome_screen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("session.json");
        let fresh = || {
            AuthState {
                session_path: path.clone(),
                ..Default::default()
            }
            .restore()
        };
        let mut profile = AuthSession {
            provider: AuthProvider::Google,
            is_guest: false,
            id: "abc".into(),
            access_token: Some("sample".into()),
            expires_at: Some(now_unix_secs() - 1),
            ..AuthSession::guest()
        };
        profile.save_to_path(&path).unwrap();
        assert!(fresh().needs_gate());
        profile.expires_at = Some(now_unix_secs() + 300);
        profile.save_to_path(&path).unwrap();
        assert!(!fresh().needs_gate());
        fs::write(&path, "broken").unwrap();
        assert!(fresh().needs_gate());
        assert_eq!(fs::read_to_string(&path).unwrap(), "broken");
    }
}
