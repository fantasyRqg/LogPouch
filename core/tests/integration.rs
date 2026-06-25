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
