//! GitHub Releases update check for Xtranslate (direct-download builds).
//!
//! Notify-first by design: this only tells the UI a newer version exists and
//! where to get it. It never downloads or replaces the running exe.
//! Microsoft Store installs update through the Store, not through here.

use serde::Deserialize;

const REPO: &str = "er-sunny-me/x-live-Translator";
pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: String,      // e.g. "0.1.1"
    pub release_url: String,  // GitHub release page to open in the browser
    pub notes: String,        // release notes (may be empty)
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

/// Parse "v1.2.3" / "1.2.3" into (1, 2, 3). Returns None on anything else.
fn parse_version(s: &str) -> Option<(u64, u64, u64)> {
    let s = s.trim().trim_start_matches('v');
    let mut parts = s.split('.');
    let major: u64 = parts.next()?.parse().ok()?;
    let minor: u64 = parts.next().unwrap_or("0").parse().ok()?;
    let patch: u64 = parts
        .next()
        .unwrap_or("0")
        .split(['-', '+'])
        .next()?
        .parse()
        .ok()?;
    Some((major, minor, patch))
}

/// Blocking check — call it from a background thread, never the UI thread.
/// Returns Some(info) only when a strictly newer, non-draft, non-prerelease
/// release exists. Any network/parse failure returns None (silent).
pub fn check_for_update() -> Option<UpdateInfo> {
    let url = format!("https://api.github.com/repos/{REPO}/releases/latest");
    let release: Release = ureq::get(&url)
        .set("User-Agent", "Xtranslate-updater")
        .set("Accept", "application/vnd.github+json")
        .timeout(std::time::Duration::from_secs(8))
        .call()
        .ok()?
        .into_json()
        .ok()?;

    if release.draft || release.prerelease {
        return None;
    }
    let latest = parse_version(&release.tag_name)?;
    let current = parse_version(CURRENT_VERSION)?;
    if latest <= current {
        return None;
    }
    Some(UpdateInfo {
        version: release.tag_name.trim_start_matches('v').to_string(),
        release_url: release.html_url,
        notes: release.body.unwrap_or_default(),
    })
}

/// Spawn the check in the background; `on_update` runs on that thread,
/// so hand the result to the UI through a channel / Arc<Mutex<Option<..>>>.
pub fn check_in_background<F>(on_update: F)
where
    F: FnOnce(UpdateInfo) + Send + 'static,
{
    std::thread::spawn(move || {
        if let Some(info) = check_for_update() {
            on_update(info);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::parse_version;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("v0.1.1"), Some((0, 1, 1)));
        assert_eq!(parse_version("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_version("v2.0.0-beta"), Some((2, 0, 0)));
        assert_eq!(parse_version("latest"), None);
        assert!(parse_version("v0.2.0") > parse_version("v0.1.9"));
    }
}
