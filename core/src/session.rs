//! Session tracking and crash marker.

use crate::error::LogPouchError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SessionInfo {
    pub session_id: String,
    pub started_at_ms: u64,
    pub platform: String,
    pub app_version: String,
    pub build_number: String,
    pub crash_suspected: bool,
}

fn current_path(dir: &Path) -> std::path::PathBuf {
    dir.join("session-current.json")
}
fn last_path(dir: &Path) -> std::path::PathBuf {
    dir.join("session-last.json")
}

/// Returns true if a `session-current.json` from a prior run is still present.
pub fn previous_crashed(dir: &Path) -> bool {
    current_path(dir).exists()
}

/// Starts a new session, writing `session-current.json`. If a prior current
/// file exists (an unclean shutdown), it is promoted to `session-last.json`
/// with `crash_suspected = true` and the new session is flagged as well.
pub fn start_session(
    dir: &Path,
    platform: &str,
    app_version: &str,
    build: &str,
    now_ms: u64,
) -> Result<SessionInfo, LogPouchError> {
    let crashed = previous_crashed(dir);
    if crashed {
        // promote the stale current to last, marked suspected
        if let Ok(txt) = fs::read_to_string(current_path(dir)) {
            if let Ok(mut prev) = serde_json::from_str::<SessionInfo>(&txt) {
                prev.crash_suspected = true;
                if let Ok(out) = serde_json::to_string_pretty(&prev) {
                    let _ = fs::write(last_path(dir), out);
                }
            }
        }
        let _ = fs::remove_file(current_path(dir));
    }
    let info = SessionInfo {
        session_id: ulid::Ulid::new().to_string(),
        started_at_ms: now_ms,
        platform: platform.into(),
        app_version: app_version.into(),
        build_number: build.into(),
        crash_suspected: crashed,
    };
    let out =
        serde_json::to_string_pretty(&info).map_err(|e| LogPouchError::Config(e.to_string()))?;
    fs::write(current_path(dir), out)?;
    Ok(info)
}

/// Ends the current session by renaming `session-current.json` to
/// `session-last.json`, marking a clean shutdown.
pub fn end_session(dir: &Path) -> Result<(), LogPouchError> {
    if current_path(dir).exists() {
        fs::rename(current_path(dir), last_path(dir))?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lp_sess_{}_{}", n, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn clean_lifecycle_has_no_crash_flag() {
        let d = tmp("clean");
        let s = start_session(&d, "android", "1.0", "1", 1000).unwrap();
        assert!(!s.crash_suspected);
        assert!(d.join("session-current.json").exists());
        end_session(&d).unwrap();
        assert!(!d.join("session-current.json").exists());
        assert!(d.join("session-last.json").exists());
    }

    #[test]
    fn unclean_prior_run_flags_crash() {
        let d = tmp("crash");
        let _ = start_session(&d, "ios", "1.0", "1", 1000).unwrap(); // no end_session = crash
        let s2 = start_session(&d, "ios", "1.0", "1", 2000).unwrap();
        assert!(s2.crash_suspected, "previous session left current file behind");
    }
}
