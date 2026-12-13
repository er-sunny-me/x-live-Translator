use crate::config::Config;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

struct LoggerState {
    files: Vec<(PathBuf, File)>,
}

static LOGGER: OnceLock<Mutex<LoggerState>> = OnceLock::new();

fn open_log_file(path: PathBuf) -> Option<(PathBuf, File)> {
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return None;
        }
    }
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .ok()
        .map(|f| (path, f))
}

fn init_state() -> LoggerState {
    let mut files = Vec::new();

    // 1. MSIX-safe AppData log path (%APPDATA%\x-live-Translator\logs\xtranslate.log)
    if let Ok(appdata_logs) = Config::get_logs_dir() {
        let p = appdata_logs.join("xtranslate.log");
        if let Some(entry) = open_log_file(p) {
            files.push(entry);
        }
    }

    LoggerState { files }
}

fn get_logger() -> &'static Mutex<LoggerState> {
    LOGGER.get_or_init(|| Mutex::new(init_state()))
}

pub fn local_timestamp() -> String {
    #[cfg(windows)]
    {
        let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            st.wYear, st.wMonth, st.wDay, st.wHour, st.wMinute, st.wSecond
        )
    }
    #[cfg(not(windows))]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("{}", secs)
    }
}

pub fn init() {
    let paths = log_paths();
    log_line("SYS", "=== Xtranslate session log initialized ===");
    for path in paths {
        log_line("SYS", &format!("Log file: {}", path.display()));
    }
}

pub fn log_paths() -> Vec<PathBuf> {
    let guard = match get_logger().lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    guard.files.iter().map(|(p, _)| p.clone()).collect()
}

pub fn log_paths_display() -> String {
    let paths = log_paths();
    if paths.is_empty() {
        "Unavailable".to_string()
    } else {
        paths
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(" | ")
    }
}

pub fn log_line(tag: &str, message: &str) {
    let ts = local_timestamp();
    let formatted = format!("[{}] [{}] {}", ts, tag, message);
    println!("{}", formatted);

    if let Ok(mut state) = get_logger().lock() {
        for (_, file) in &mut state.files {
            let _ = writeln!(file, "{}", formatted);
            let _ = file.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_local_timestamp_format() {
        let ts = local_timestamp();
        assert!(!ts.is_empty());
    }
}
