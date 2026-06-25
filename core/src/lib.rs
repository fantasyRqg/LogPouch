#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! LogPouch core engine. Pure Rust, no FFI/platform dependencies.

pub mod bundle;
pub mod config;
pub mod error;
pub mod event;
pub mod formatter;
pub mod journal;
pub mod level;
pub mod naming;
pub mod redaction;
pub mod retention;
pub mod rotation;
pub mod session;
pub mod sink;
pub mod time_util;
pub mod value;
pub mod writer;

use crate::bundle::{BundleMetadata, BundleOptions};
use crate::config::Config;
use crate::error::LogPouchError;
use crate::event::LogEvent;
use crate::sink::{ConsoleCallback, ConsoleSink, FileSink, Sink};
use crate::writer::{Status, Writer};
use std::path::{Path, PathBuf};

pub struct Engine {
    writer: Option<Writer>,
    log_dir: PathBuf,
    file_name_prefix: String,
    file_extension: String,
    redaction_policy: String,
    redaction_applied: bool,
    session_id: String,
}

impl Engine {
    pub fn configure(
        cfg: Config,
        console: Option<ConsoleCallback>,
    ) -> Result<Engine, LogPouchError> {
        cfg.validate()?;
        let log_dir = cfg.log_directory.clone();
        let file_name_prefix = cfg.file_name_prefix.clone();
        let file_extension = cfg.file_extension.clone();
        let redaction_policy = cfg.redaction.policy_name().to_string();
        let redaction_applied = cfg.redaction.is_applied();
        // The configure edge is allowed to read the wall clock; downstream code
        // takes timestamps as inputs.
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let session_id = if cfg.session_tracking_enabled {
            let info = crate::session::start_session(
                &cfg.log_directory,
                &cfg.platform,
                &cfg.app_version,
                &cfg.build_number,
                now_ms,
            )?;
            info.session_id
        } else {
            ulid::Ulid::new().to_string()
        };
        let mut sinks: Vec<Box<dyn Sink>> = vec![Box::new(FileSink::new(cfg.clone())?)];
        if cfg.mirror_to_native_console {
            if let Some(cb) = console {
                sinks.push(Box::new(ConsoleSink::new(cb)));
            }
        }
        let writer = Writer::start(cfg, sinks)?;
        Ok(Engine {
            writer: Some(writer),
            log_dir,
            file_name_prefix,
            file_extension,
            redaction_policy,
            redaction_applied,
            session_id,
        })
    }

    pub fn log(&self, mut ev: LogEvent) {
        if ev.session_id.is_empty() {
            ev.session_id = self.session_id.clone();
        }
        if let Some(w) = &self.writer {
            w.log(ev);
        }
    }
    pub fn flush(&self) -> Result<(), LogPouchError> {
        match &self.writer {
            Some(w) => w.flush(),
            None => Err(LogPouchError::NotConfigured),
        }
    }
    pub fn status(&self) -> Status {
        self.writer.as_ref().map(|w| w.status()).unwrap_or_default()
    }

    /// Raise or lower the runtime minimum level gate (FR-CTL-1).
    pub fn set_minimum_level(&self, level: crate::level::Level) {
        if let Some(w) = &self.writer {
            w.set_minimum_level(level);
        }
    }

    /// Flush, then delete all on-disk log files (active + rotated) for this
    /// engine's directory (FR-CTL-1).
    pub fn delete_all_logs(&self) -> Result<(), LogPouchError> {
        self.flush()?;
        let active = crate::naming::active_name(&self.file_name_prefix, &self.file_extension);
        // Attempt every removal even if one fails, but remember the first hard
        // error (ignoring `NotFound`) and surface it so a privacy caller learns
        // if any log file could not be deleted (finding E).
        let mut first_err: Option<LogPouchError> = None;
        for entry in std::fs::read_dir(&self.log_dir)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().to_string();
            let is_active = name == active;
            let is_rotated =
                crate::naming::is_rotated_log(&name, &self.file_name_prefix, &self.file_extension);
            if is_active || is_rotated {
                if let Err(e) = std::fs::remove_file(entry.path()) {
                    if e.kind() != std::io::ErrorKind::NotFound && first_err.is_none() {
                        first_err = Some(LogPouchError::Io(e));
                    }
                }
            }
        }
        match first_err {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }
    pub fn create_support_bundle(
        &self,
        out_dir: &Path,
        opts: BundleOptions,
        mut meta: BundleMetadata,
    ) -> Result<PathBuf, LogPouchError> {
        // The engine is the source of truth for the applied redaction policy;
        // override whatever the caller supplied so the manifest cannot lie.
        meta.redaction_policy = self.redaction_policy.clone();
        meta.redaction_applied = self.redaction_applied;
        self.flush()?;
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        crate::bundle::create_bundle(
            &self.log_dir,
            out_dir,
            &self.file_name_prefix,
            &self.file_extension,
            opts,
            meta,
            now,
        )
    }
    pub fn shutdown(mut self) -> Result<(), LogPouchError> {
        if let Some(w) = self.writer.take() {
            w.shutdown()?;
        }
        // Mark a clean shutdown; no-op if no current session file exists.
        let _ = crate::session::end_session(&self.log_dir);
        Ok(())
    }
}

#[cfg(test)]
mod smoke {
    #[test]
    fn crate_builds() {
        assert_eq!(2 + 2, 4);
    }
}
