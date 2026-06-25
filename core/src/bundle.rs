use crate::error::LogPouchError;
use crate::time_util::format_iso8601_millis;
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct BundleOptions {
    pub include_device_info: bool,
    pub include_session_info: bool,
    pub compress: bool,
}

#[derive(Clone, Serialize)]
pub struct BundleMetadata {
    pub platform: String,
    pub logpouch_version: String,
    pub app_bundle_id: String,
    pub app_version: String,
    pub app_build: String,
    /// Name of the redaction policy applied to these logs (e.g. "mobileSafe", "none").
    pub redaction_policy: String,
    /// Whether redaction actually scrubbed anything.
    pub redaction_applied: bool,
}

use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use zip::write::SimpleFileOptions;

#[derive(Serialize)]
struct FileEntry { path: String, sha256: String }
#[derive(Serialize)]
struct Manifest {
    schema_version: String,
    created_at: String,
    platform: String,
    logpouch_version: String,
    app: AppMeta,
    files: Vec<FileEntry>,
    redaction: RedactionMeta,
}
#[derive(Serialize)]
struct AppMeta { bundle_id: String, version: String, build: String }
#[derive(Serialize)]
struct RedactionMeta { policy: String, applied: bool }

fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    format!("{:x}", h.finalize())
}

#[allow(clippy::too_many_arguments)]
pub fn create_bundle(
    log_dir: &Path, out_dir: &Path, prefix: &str, ext: &str, _opts: BundleOptions, meta: BundleMetadata, now_ms: u64,
) -> Result<PathBuf, LogPouchError> {
    fs::create_dir_all(out_dir)?;
    let stamp = format_iso8601_millis(now_ms).replace([':', '.'], "-");
    let zip_path = out_dir.join(format!("logpouch-support-{stamp}.zip"));
    let zf = fs::File::create(&zip_path)?;
    let mut zip = zip::ZipWriter::new(zf);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);

    let mut files_meta: Vec<FileEntry> = Vec::new();

    // collect log files (copy active, include rotated)
    let active = crate::naming::active_name(prefix, ext);
    for entry in fs::read_dir(log_dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_string();
        let is_active = name == active;
        let is_rotated = crate::naming::is_rotated_log(&name, prefix, ext);
        if !is_active && !is_rotated { continue; }
        let mut data = Vec::new();
        fs::File::open(entry.path())?.read_to_end(&mut data)?;
        let arc_name = if is_active {
            format!("logs/{prefix}-active-copy.{ext}")
        } else {
            format!("logs/{name}")
        };
        zip.start_file(&arc_name, opts).map_err(|e| LogPouchError::BundleFailed(e.to_string()))?;
        zip.write_all(&data)?;
        files_meta.push(FileEntry { path: arc_name, sha256: sha256_hex(&data) });
    }

    let manifest = Manifest {
        schema_version: "1.0".into(),
        created_at: format_iso8601_millis(now_ms),
        platform: meta.platform.clone(),
        logpouch_version: meta.logpouch_version.clone(),
        app: AppMeta { bundle_id: meta.app_bundle_id, version: meta.app_version, build: meta.app_build },
        files: files_meta,
        redaction: RedactionMeta { policy: meta.redaction_policy.clone(), applied: meta.redaction_applied },
    };
    let manifest_json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| LogPouchError::BundleFailed(e.to_string()))?;
    zip.start_file("manifest.json", opts).map_err(|e| LogPouchError::BundleFailed(e.to_string()))?;
    zip.write_all(manifest_json.as_bytes())?;

    zip.finish().map_err(|e| LogPouchError::BundleFailed(e.to_string()))?;
    Ok(zip_path)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::indexing_slicing)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("lp_bundle_{}_{}", n, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn bundle_contains_logs_and_manifest_and_preserves_active() {
        let dir = tmp("make");
        fs::write(dir.join("logpouch-active.jsonl"), "{\"message\":\"a\"}\n").unwrap();
        fs::write(dir.join("logpouch-2026-04-16T00-00-00-001.jsonl.gz"), vec![1, 2, 3]).unwrap();
        let out = tmp("out");
        let meta = BundleMetadata {
            platform: "ios".into(), logpouch_version: "0.1.0".into(),
            app_bundle_id: "com.example".into(), app_version: "1.2.0".into(), app_build: "120".into(),
            redaction_policy: "mobileSafe".into(), redaction_applied: true,
        };
        let opts = BundleOptions { include_device_info: false, include_session_info: false, compress: true };
        let zip_path = create_bundle(&dir, &out, "logpouch", "jsonl", opts, meta, 1_776_297_600_000).unwrap();

        assert!(zip_path.exists());
        assert!(zip_path.to_string_lossy().ends_with(".zip"));
        // active file still present in source dir (copied, not moved)
        assert!(dir.join("logpouch-active.jsonl").exists());

        // Inspect the zip
        let f = fs::File::open(&zip_path).unwrap();
        let mut zip = zip::ZipArchive::new(f).unwrap();
        let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_string()).collect();
        assert!(names.iter().any(|n| n == "manifest.json"));
        assert!(names.iter().any(|n| n.starts_with("logs/")));
    }

    #[test]
    fn bundle_honors_custom_prefix_and_extension() {
        let dir = tmp("custombundle");
        fs::write(dir.join("myapp-active.log"), "{\"message\":\"a\"}\n").unwrap();
        fs::write(dir.join("myapp-2026-04-16T00-00-00-001.log.gz"), vec![1, 2, 3]).unwrap();
        // a default-prefix file that must NOT be collected
        fs::write(dir.join("logpouch-active.jsonl"), "ignore-me\n").unwrap();
        let out = tmp("customout");
        let meta = BundleMetadata {
            platform: "ios".into(), logpouch_version: "0.1.0".into(),
            app_bundle_id: "com.example".into(), app_version: "1.2.0".into(), app_build: "120".into(),
            redaction_policy: "mobileSafe".into(), redaction_applied: true,
        };
        let opts = BundleOptions { include_device_info: false, include_session_info: false, compress: true };
        let zip_path = create_bundle(&dir, &out, "myapp", "log", opts, meta, 1_776_297_600_000).unwrap();

        let f = fs::File::open(&zip_path).unwrap();
        let mut zip = zip::ZipArchive::new(f).unwrap();
        let names: Vec<String> = (0..zip.len()).map(|i| zip.by_index(i).unwrap().name().to_string()).collect();
        assert!(names.iter().any(|n| n == "logs/myapp-active-copy.log"), "custom active copied: {names:?}");
        assert!(names.iter().any(|n| n == "logs/myapp-2026-04-16T00-00-00-001.log.gz"), "custom rotated collected: {names:?}");
        assert!(!names.iter().any(|n| n.contains("logpouch")), "default-prefix file must be ignored: {names:?}");
    }

    fn read_manifest(zip_path: &Path) -> serde_json::Value {
        let f = fs::File::open(zip_path).unwrap();
        let mut zip = zip::ZipArchive::new(f).unwrap();
        let mut s = String::new();
        zip.by_name("manifest.json").unwrap().read_to_string(&mut s).unwrap();
        serde_json::from_str(&s).unwrap()
    }

    fn meta_with(policy: &str, applied: bool) -> BundleMetadata {
        BundleMetadata {
            platform: "ios".into(), logpouch_version: "0.1.0".into(),
            app_bundle_id: "com.example".into(), app_version: "1.0".into(), app_build: "1".into(),
            redaction_policy: policy.into(), redaction_applied: applied,
        }
    }

    #[test]
    fn manifest_reports_actual_redaction_policy() {
        let dir = tmp("redmanifest");
        fs::write(dir.join("logpouch-active.jsonl"), "{\"m\":1}\n").unwrap();
        let out = tmp("redmanifestout");
        let opts = BundleOptions { include_device_info: false, include_session_info: false, compress: true };

        // none() policy -> applied:false, policy:"none"
        let z1 = create_bundle(&dir, &out, "logpouch", "jsonl", opts.clone(), meta_with("none", false), 1_776_297_600_000).unwrap();
        let m1 = read_manifest(&z1);
        assert_eq!(m1["redaction"]["policy"], "none");
        assert_eq!(m1["redaction"]["applied"], false);

        // mobileSafe -> applied:true, policy:"mobileSafe"
        let z2 = create_bundle(&dir, &out, "logpouch", "jsonl", opts, meta_with("mobileSafe", true), 1_776_297_660_000).unwrap();
        let m2 = read_manifest(&z2);
        assert_eq!(m2["redaction"]["policy"], "mobileSafe");
        assert_eq!(m2["redaction"]["applied"], true);
    }
}
