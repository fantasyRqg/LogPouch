//! Process-global engine singleton and the function bodies behind the
//! `#[uniffi::export]` wrappers in `lib.rs`.
//!
//! A single `static Mutex<Option<Engine>>` holds the configured engine for the
//! lifetime of the process. The `lock()` helper recovers from a poisoned mutex
//! so a panicked holder cannot permanently wedge the SDK (FR-THR-3).

use crate::console::{into_core_callback, ConsoleSink};
use crate::error::FfiError;
use crate::types::{FfiBundleMetadata, FfiBundleOptions, FfiConfig, FfiLevel, FfiLogEvent, FfiStatus};
use logpouch_core::Engine;
use std::path::PathBuf;
use std::sync::Mutex;

static ENGINE: Mutex<Option<Engine>> = Mutex::new(None);

// Recover the guard even if a prior holder panicked — logging must not wedge the app.
fn lock() -> std::sync::MutexGuard<'static, Option<Engine>> {
    match ENGINE.lock() {
        Ok(g) => g,
        Err(poisoned) => poisoned.into_inner(),
    }
}

pub fn configure(cfg: FfiConfig, console: Option<Box<dyn ConsoleSink>>) -> Result<(), FfiError> {
    let core_cfg = cfg.to_core();
    let cb = into_core_callback(console);
    let engine = Engine::configure(core_cfg, cb)?;
    // Swap the engine under the lock, but shut the old one down only AFTER
    // releasing the guard: `shutdown()` joins the writer thread, which can
    // block, and we must not stall concurrent `log_event`/`status`/`flush`
    // callers waiting on the same global lock (finding D).
    let old = {
        let mut guard = lock();
        let old = guard.take();
        *guard = Some(engine);
        old
    };
    if let Some(old) = old {
        let _ = old.shutdown(); // replace existing engine cleanly
    }
    Ok(())
}

pub fn log_event(event: FfiLogEvent) {
    let core_ev = event.to_core();
    if let Some(e) = lock().as_ref() {
        e.log(core_ev);
    }
}

pub fn set_minimum_level(level: FfiLevel) {
    if let Some(e) = lock().as_ref() {
        e.set_minimum_level(level.to_core());
    }
}

pub fn flush() -> Result<(), FfiError> {
    match lock().as_ref() {
        Some(e) => Ok(e.flush()?),
        None => Err(FfiError::NotConfigured),
    }
}

pub fn create_support_bundle(
    out_dir: String,
    opts: FfiBundleOptions,
    meta: FfiBundleMetadata,
) -> Result<String, FfiError> {
    match lock().as_ref() {
        Some(e) => {
            let path = e.create_support_bundle(&PathBuf::from(out_dir), opts.to_core(), meta.to_core())?;
            Ok(path.to_string_lossy().to_string())
        }
        None => Err(FfiError::NotConfigured),
    }
}

pub fn delete_all_logs() -> Result<(), FfiError> {
    match lock().as_ref() {
        Some(e) => Ok(e.delete_all_logs()?),
        None => Err(FfiError::NotConfigured),
    }
}

pub fn status() -> FfiStatus {
    match lock().as_ref() {
        Some(e) => FfiStatus::from_core(e.status()),
        None => FfiStatus {
            enabled: false,
            queue_depth: 0,
            dropped_log_count: 0,
            last_error: None,
        },
    }
}

pub fn shutdown() -> Result<(), FfiError> {
    let taken = lock().take();
    if let Some(e) = taken {
        e.shutdown()?;
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::types::{FfiFormat, FfiOverflowPolicy, FfiRedaction};
    use std::collections::HashMap;

    fn cfg(dir: &str) -> FfiConfig {
        FfiConfig {
            minimum_level: FfiLevel::Trace,
            log_directory: dir.into(),
            platform: "ios".into(),
            app_version: "test".into(),
            app_build: "0".into(),
            file_name_prefix: "logpouch".into(),
            file_extension: "jsonl".into(),
            format: FfiFormat::Jsonl,
            max_file_size_bytes: 2 * 1024 * 1024,
            max_files: 10,
            max_total_size_bytes: 20 * 1024 * 1024,
            max_file_age_secs: 604800,
            compression_enabled: true,
            mirror_to_native_console: false,
            flush_interval_ms: 1000,
            queue_size: 4096,
            overflow_policy: FfiOverflowPolicy::DropLowestLevel,
            journal_size_bytes: 512 * 1024,
            session_tracking_enabled: true,
            crash_marker_enabled: true,
            redaction: FfiRedaction::MobileSafe,
        }
    }

    #[test]
    fn configure_log_flush_status_shutdown() {
        let dir = std::env::temp_dir().join(format!("lp_ffi_engine_configure_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        configure(cfg(dir.to_str().unwrap()), None).unwrap();
        let ev = FfiLogEvent {
            ts_millis: 1,
            level: FfiLevel::Info,
            tag: "T".into(),
            message: "secret user@x.com".into(),
            thread: None,
            source: None,
            error: None,
            metadata: HashMap::new(),
            session_id: "S".into(),
        };
        log_event(ev);
        flush().unwrap();
        let active = std::fs::read_to_string(dir.join("logpouch-active.jsonl")).unwrap();
        assert!(!active.contains("user@x.com"), "redaction applied through FFI");

        let st: FfiStatus = status();
        assert!(st.enabled);

        shutdown().unwrap();
        // after shutdown, flush errors with NotConfigured
        assert!(matches!(flush(), Err(FfiError::NotConfigured)));
    }
}
