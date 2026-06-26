#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use logpouch_core::config::Config;
use logpouch_core::event::LogEvent;
use logpouch_core::level::Level;
use logpouch_core::redaction::RedactionPolicy;
use logpouch_core::Engine;
use std::fs;

fn cfg(name: &str) -> Config {
    let d = std::env::temp_dir().join(format!("lp_int_{}_{}", name, std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    let mut c = Config::release_default(d);
    c.minimum_level = Level::Trace;
    c.redaction = RedactionPolicy::mobile_safe();
    c
}

#[test]
fn end_to_end_log_flush_and_bundle() {
    let c = cfg("e2e");
    let dir = c.log_directory.clone();
    let engine = Engine::configure(c, None).unwrap();
    for i in 0..100 {
        engine.log(LogEvent::new(1_776_297_600_000 + i, Level::Info, "Net", &format!("event {i} user@x.com"), "S"));
    }
    engine.flush().unwrap();

    let active = fs::read_to_string(dir.join("logpouch-active.jsonl")).unwrap();
    assert_eq!(active.lines().count(), 100);
    assert!(!active.contains("user@x.com"), "emails must be redacted");

    let out = dir.join("out");
    let meta = logpouch_core::bundle::BundleMetadata {
        platform: "android".into(), logpouch_version: "0.1.0".into(),
        app_bundle_id: "io.logpouch.demo".into(), app_version: "1.0".into(), app_build: "1".into(),
        redaction_policy: "mobileSafe".into(), redaction_applied: true,
    };
    let opts = logpouch_core::bundle::BundleOptions { include_device_info: true, include_session_info: true, compress: true };
    let zip = engine.create_support_bundle(&out, opts, meta).unwrap();
    assert!(zip.exists());

    engine.shutdown().unwrap();
}

#[test]
fn delete_all_logs_removes_files() {
    let c = cfg("control");
    let dir = c.log_directory.clone();
    let engine = Engine::configure(c, None).unwrap();
    engine.log(LogEvent::new(0, Level::Info, "T", "before", "S"));
    engine.flush().unwrap();
    let active_path = dir.join("logpouch-active.jsonl");
    assert!(active_path.exists());
    let active = std::fs::read_to_string(&active_path).unwrap();
    assert!(active.contains("before"), "logged message present in active file");

    engine.delete_all_logs().unwrap();
    assert!(!active_path.exists(), "active log file removed after delete_all_logs");
    engine.shutdown().unwrap();
}

#[test]
fn configured_engine_stamps_session_id() {
    let c = cfg("session_stamp");
    let dir = c.log_directory.clone();
    // Defaults have session_tracking_enabled = true.
    assert!(c.session_tracking_enabled);
    let engine = Engine::configure(c, None).unwrap();

    // Log with an EMPTY session_id: the engine must stamp its own.
    engine.log(LogEvent::new(0, Level::Info, "T", "hi", ""));
    engine.flush().unwrap();

    let active = fs::read_to_string(dir.join("logpouch-active.jsonl")).unwrap();
    assert!(
        !active.contains("\"session_id\":\"\""),
        "log line must not ship an empty session_id (§16): {active}"
    );
    assert!(
        active.contains("\"session_id\":\""),
        "log line must carry a session_id field: {active}"
    );
    // The stamped value must be non-empty: find the field and check the char
    // after the opening quote is not a closing quote.
    let marker = "\"session_id\":\"";
    let idx = active.find(marker).expect("session_id field present");
    let after = &active[idx + marker.len()..];
    assert!(
        !after.starts_with('"'),
        "session_id value must be non-empty: {active}"
    );

    // Crash marker active: session-current.json present while running.
    assert!(
        dir.join("session-current.json").exists(),
        "crash marker (session-current.json) must be active after configure"
    );

    engine.shutdown().unwrap();
}

#[cfg(unix)]
#[test]
fn delete_all_logs_reports_failure() {
    use std::os::unix::fs::PermissionsExt;

    let c = cfg("delfail");
    let dir = c.log_directory.clone();
    let engine = Engine::configure(c, None).unwrap();
    engine.log(LogEvent::new(0, Level::Info, "T", "before", "S"));
    engine.flush().unwrap();
    assert!(dir.join("logpouch-active.jsonl").exists());

    // Make the directory read-only (no write/execute removal of entries) so
    // `remove_file` fails with a hard, non-NotFound error.
    let mut perms = fs::metadata(&dir).unwrap().permissions();
    perms.set_mode(0o500);
    fs::set_permissions(&dir, perms).unwrap();

    let result = engine.delete_all_logs();

    // Restore permissions so the dir can be cleaned up.
    let mut perms = fs::metadata(&dir).unwrap().permissions();
    perms.set_mode(0o700);
    fs::set_permissions(&dir, perms).unwrap();

    assert!(result.is_err(), "deletion failure must be reported, not swallowed");
    engine.shutdown().unwrap();
    let _ = fs::remove_dir_all(&dir);
}

/// Drives the live pipeline (Engine -> writer -> FileSink) through many rotations
/// and asserts the retention caps actually hold on disk — the end-to-end proof
/// that retention is enforced, not just that `enforce_retention` works in isolation.
#[test]
fn retention_caps_enforced_end_to_end() {
    let mut c = cfg("retention");
    c.max_file_size_bytes = 256; // tiny: every log line exceeds it -> rotation per event
    c.max_files = 3;
    c.max_total_size_bytes = 4096;
    c.compression_enabled = false; // rotated segments stay .jsonl (predictable, no .gz)
    c.redaction = RedactionPolicy::none(); // keep message text intact for the content checks
    let dir = c.log_directory.clone();
    let engine = Engine::configure(c, None).unwrap();

    // Increasing ts -> distinct rotated-file timestamps -> deterministic oldest-first eviction.
    for i in 0..60u64 {
        engine.log(LogEvent::new(
            1_776_297_600_000 + i * 1000,
            Level::Info,
            "Net",
            &format!("retention event number {i} with padding to exceed the small max file size"),
            "S",
        ));
        engine.flush().unwrap();
    }
    engine.flush().unwrap();

    let names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();

    // max_files cap: rotated segments (timestamped, exclude the active file) must be <= 3.
    let rotated: Vec<&String> = names
        .iter()
        .filter(|n| n.starts_with("logpouch-2") && n.ends_with(".jsonl"))
        .collect();
    assert!(
        rotated.len() <= 3,
        "max_files cap violated: {} rotated files {:?}",
        rotated.len(),
        rotated
    );

    // The active file is never deleted by retention.
    assert!(
        dir.join("logpouch-active.jsonl").exists(),
        "active file must survive retention"
    );

    // max_total_size cap: all .jsonl segments stay within budget (+ one active-file allowance).
    let total: u64 = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("logpouch-") && n.ends_with(".jsonl")
        })
        .map(|e| e.metadata().map(|m| m.len()).unwrap_or(0))
        .sum();
    assert!(
        total <= 4096 + 256,
        "max_total_size cap violated: {total} bytes on disk exceeds budget + active allowance"
    );

    // Recent events retained, oldest evicted.
    let all_text: String = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_string();
            n.starts_with("logpouch-") && n.ends_with(".jsonl")
        })
        .map(|e| fs::read_to_string(e.path()).unwrap_or_default())
        .collect();
    assert!(
        all_text.contains("number 59 "),
        "most recent event must be retained"
    );
    assert!(
        !all_text.contains("number 0 "),
        "oldest event must have been evicted by retention"
    );

    engine.shutdown().unwrap();
}

/// A custom (even hyphenated) file-name prefix flows through configure -> rotation
/// -> retention end-to-end: segments are named with the custom prefix and the caps
/// still hold (proves the prefix-aware timestamp parser works in the live pipeline).
#[test]
fn custom_file_name_prefix_end_to_end() {
    let mut c = cfg("customprefix");
    c.file_name_prefix = "my-app".into(); // hyphenated prefix
    c.max_file_size_bytes = 256;
    c.max_files = 3;
    c.compression_enabled = false;
    c.redaction = RedactionPolicy::none();
    let dir = c.log_directory.clone();
    assert!(c.validate().is_ok(), "hyphenated prefix must validate");
    let engine = Engine::configure(c, None).unwrap();

    for i in 0..40u64 {
        engine.log(LogEvent::new(
            1_776_297_600_000 + i * 1000,
            Level::Info,
            "Net",
            &format!("custom prefix event number {i} with padding to force rotation"),
            "S",
        ));
        engine.flush().unwrap();
    }
    engine.flush().unwrap();

    let names: Vec<String> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().to_string())
        .collect();

    // Active file uses the custom prefix.
    assert!(
        dir.join("my-app-active.jsonl").exists(),
        "active file must use the custom prefix; saw {names:?}"
    );
    // No default-prefix files were produced.
    assert!(
        !names.iter().any(|n| n.starts_with("logpouch-")),
        "no default-prefix files should exist with a custom prefix"
    );
    // Retention still holds with the hyphenated prefix (parser stripped it correctly).
    let rotated = names
        .iter()
        .filter(|n| n.starts_with("my-app-2") && n.ends_with(".jsonl"))
        .count();
    assert!(
        rotated <= 3,
        "max_files cap must hold for a custom prefix; got {rotated} rotated"
    );

    engine.shutdown().unwrap();
}
