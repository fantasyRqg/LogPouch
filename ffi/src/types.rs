//! UniFFI scalar & enum DTOs over `logpouch_core` types.
//!
//! The `to_core`/`from_core` conversions are consumed by later FFI tasks, so
//! they are not yet referenced within this crate.
#![allow(dead_code)]

use logpouch_core::bundle::{BundleMetadata, BundleOptions};
use logpouch_core::config::{Config, Format, OverflowPolicy, RotationPolicy};
use logpouch_core::event::{ErrorInfo, LogEvent, Source};
use logpouch_core::level::Level;
use logpouch_core::redaction::RedactionPolicy;
use logpouch_core::value::{LogValue, Value};
use logpouch_core::writer::Status;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum FfiLevel {
    Trace,
    Debug,
    Info,
    Notice,
    Warning,
    Error,
    Critical,
    Fault,
}

#[derive(uniffi::Enum, Clone, PartialEq, Debug)]
pub enum FfiValue {
    Str { v: String },
    I64 { v: i64 },
    F64 { v: f64 },
    Bool { v: bool },
}

#[derive(uniffi::Enum, Clone, PartialEq, Debug)]
pub enum FfiLogValue {
    Public { v: FfiValue },
    Private { v: FfiValue },
    Secret { v: FfiValue },
}

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum FfiFormat {
    Jsonl,
    Text,
}

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum FfiOverflowPolicy {
    Block,
    DropNewest,
    DropOldest,
    DropLowestLevel,
}

#[derive(uniffi::Enum, Clone, Copy, PartialEq, Debug)]
pub enum FfiRedaction {
    MobileSafe,
    None,
}

impl FfiLevel {
    pub fn to_core(self) -> Level {
        match self {
            FfiLevel::Trace => Level::Trace,
            FfiLevel::Debug => Level::Debug,
            FfiLevel::Info => Level::Info,
            FfiLevel::Notice => Level::Notice,
            FfiLevel::Warning => Level::Warning,
            FfiLevel::Error => Level::Error,
            FfiLevel::Critical => Level::Critical,
            FfiLevel::Fault => Level::Fault,
        }
    }

    pub fn from_core(l: Level) -> Self {
        match l {
            Level::Trace => FfiLevel::Trace,
            Level::Debug => FfiLevel::Debug,
            Level::Info => FfiLevel::Info,
            Level::Notice => FfiLevel::Notice,
            Level::Warning => FfiLevel::Warning,
            Level::Error => FfiLevel::Error,
            Level::Critical => FfiLevel::Critical,
            Level::Fault => FfiLevel::Fault,
        }
    }
}

impl FfiValue {
    // Consumes the DTO; `self`-by-value is intentional for the FFI handoff.
    #[allow(clippy::wrong_self_convention)]
    pub fn to_core(self) -> Value {
        match self {
            FfiValue::Str { v } => Value::Str(v),
            FfiValue::I64 { v } => Value::I64(v),
            FfiValue::F64 { v } => Value::F64(v),
            FfiValue::Bool { v } => Value::Bool(v),
        }
    }
}

impl FfiLogValue {
    // Consumes the DTO; `self`-by-value is intentional for the FFI handoff.
    #[allow(clippy::wrong_self_convention)]
    pub fn to_core(self) -> LogValue {
        match self {
            FfiLogValue::Public { v } => LogValue::Public(v.to_core()),
            FfiLogValue::Private { v } => LogValue::Private(v.to_core()),
            FfiLogValue::Secret { v } => LogValue::Secret(v.to_core()),
        }
    }
}

impl FfiFormat {
    pub fn to_core(self) -> Format {
        match self {
            FfiFormat::Jsonl => Format::Jsonl,
            FfiFormat::Text => Format::Text,
        }
    }
}

impl FfiOverflowPolicy {
    pub fn to_core(self) -> OverflowPolicy {
        match self {
            FfiOverflowPolicy::Block => OverflowPolicy::Block,
            FfiOverflowPolicy::DropNewest => OverflowPolicy::DropNewest,
            FfiOverflowPolicy::DropOldest => OverflowPolicy::DropOldest,
            FfiOverflowPolicy::DropLowestLevel => OverflowPolicy::DropLowestLevel,
        }
    }
}

impl FfiRedaction {
    pub fn to_core(self) -> RedactionPolicy {
        match self {
            FfiRedaction::MobileSafe => RedactionPolicy::mobile_safe(),
            FfiRedaction::None => RedactionPolicy::none(),
        }
    }
}

#[derive(uniffi::Record, Clone)]
pub struct FfiConfig {
    pub minimum_level: FfiLevel,
    pub log_directory: String,
    pub platform: String,
    pub app_version: String,
    pub app_build: String,
    pub file_name_prefix: String,
    pub file_extension: String,
    pub format: FfiFormat,
    pub max_file_size_bytes: u64,
    pub max_files: u32,
    pub max_total_size_bytes: u64,
    pub max_file_age_secs: u64,
    pub compression_enabled: bool,
    pub mirror_to_native_console: bool,
    pub flush_interval_ms: u64,
    pub queue_size: u32,
    pub overflow_policy: FfiOverflowPolicy,
    pub journal_size_bytes: u32,
    pub session_tracking_enabled: bool,
    pub crash_marker_enabled: bool,
    pub redaction: FfiRedaction,
}

#[derive(uniffi::Record, Clone)]
pub struct FfiSource {
    pub file: String,
    pub line: u32,
    pub function: String,
}

#[derive(uniffi::Record, Clone)]
pub struct FfiErrorInfo {
    pub kind: String,
    pub message: String,
    pub stack: Option<String>,
}

#[derive(uniffi::Record, Clone)]
pub struct FfiLogEvent {
    pub ts_millis: u64,
    pub level: FfiLevel,
    pub tag: String,
    pub message: String,
    pub thread: Option<String>,
    pub source: Option<FfiSource>,
    pub error: Option<FfiErrorInfo>,
    pub metadata: HashMap<String, FfiLogValue>,
    pub session_id: String,
}

#[derive(uniffi::Record, Clone)]
pub struct FfiStatus {
    pub enabled: bool,
    pub queue_depth: u32,
    pub dropped_log_count: u64,
    pub last_error: Option<String>,
}

#[derive(uniffi::Record, Clone)]
pub struct FfiBundleOptions {
    pub include_device_info: bool,
    pub include_session_info: bool,
    pub compress: bool,
}

#[derive(uniffi::Record, Clone)]
pub struct FfiBundleMetadata {
    pub platform: String,
    pub logpouch_version: String,
    pub app_bundle_id: String,
    pub app_version: String,
    pub app_build: String,
}

impl FfiConfig {
    // Consumes the DTO; `self`-by-value is intentional for the FFI handoff.
    #[allow(clippy::wrong_self_convention)]
    pub fn to_core(self) -> Config {
        Config {
            minimum_level: self.minimum_level.to_core(),
            log_directory: PathBuf::from(self.log_directory),
            platform: self.platform,
            app_version: self.app_version,
            build_number: self.app_build,
            file_name_prefix: self.file_name_prefix,
            file_extension: self.file_extension,
            format: self.format.to_core(),
            max_file_size_bytes: self.max_file_size_bytes,
            max_files: self.max_files,
            max_total_size_bytes: self.max_total_size_bytes,
            max_file_age_secs: self.max_file_age_secs,
            rotation_policy: RotationPolicy::Size,
            compression_enabled: self.compression_enabled,
            mirror_to_native_console: self.mirror_to_native_console,
            async_writer_enabled: true,
            flush_interval_ms: self.flush_interval_ms,
            queue_size: self.queue_size as usize,
            overflow_policy: self.overflow_policy.to_core(),
            journal_size_bytes: self.journal_size_bytes as usize,
            session_tracking_enabled: self.session_tracking_enabled,
            crash_marker_enabled: self.crash_marker_enabled,
            redaction: self.redaction.to_core(),
        }
    }
}

impl FfiLogEvent {
    // Consumes the DTO; `self`-by-value is intentional for the FFI handoff.
    #[allow(clippy::wrong_self_convention)]
    pub fn to_core(self) -> LogEvent {
        let mut metadata: BTreeMap<String, LogValue> = BTreeMap::new();
        for (k, v) in self.metadata {
            metadata.insert(k, v.to_core());
        }
        LogEvent {
            ts_millis: self.ts_millis,
            level: self.level.to_core(),
            tag: self.tag,
            message: self.message,
            thread: self.thread,
            source: self.source.map(|s| Source {
                file: s.file,
                line: s.line,
                function: s.function,
            }),
            error: self.error.map(|e| ErrorInfo {
                kind: e.kind,
                message: e.message,
                stack: e.stack,
            }),
            metadata,
            session_id: self.session_id,
        }
    }
}

impl FfiStatus {
    pub fn from_core(s: Status) -> Self {
        FfiStatus {
            enabled: s.enabled,
            queue_depth: u32::try_from(s.queue_depth).unwrap_or(u32::MAX),
            dropped_log_count: s.dropped_log_count,
            last_error: s.last_error,
        }
    }
}

impl FfiBundleOptions {
    // Consumes the DTO; `self`-by-value is intentional for the FFI handoff.
    #[allow(clippy::wrong_self_convention)]
    pub fn to_core(self) -> BundleOptions {
        BundleOptions {
            include_device_info: self.include_device_info,
            include_session_info: self.include_session_info,
            compress: self.compress,
        }
    }
}

impl FfiBundleMetadata {
    // Consumes the DTO; `self`-by-value is intentional for the FFI handoff.
    #[allow(clippy::wrong_self_convention)]
    pub fn to_core(self) -> BundleMetadata {
        BundleMetadata {
            platform: self.platform,
            logpouch_version: self.logpouch_version,
            app_bundle_id: self.app_bundle_id,
            app_version: self.app_version,
            app_build: self.app_build,
            redaction_policy: String::new(), // overridden by Engine at bundle time
            redaction_applied: false,        // overridden by Engine at bundle time
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_roundtrips() {
        assert_eq!(FfiLevel::Error.to_core(), Level::Error);
        assert_eq!(FfiLevel::from_core(Level::Fault), FfiLevel::Fault);
    }

    #[test]
    fn value_converts() {
        assert_eq!(FfiValue::I64 { v: 3 }.to_core(), Value::I64(3));
        let lv = FfiLogValue::Secret {
            v: FfiValue::Str { v: "x".into() },
        }
        .to_core();
        assert!(matches!(lv, LogValue::Secret(_)));
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod record_tests {
    use super::*;
    use logpouch_core::config::Config;

    fn min_cfg(dir: &str) -> FfiConfig {
        FfiConfig {
            minimum_level: FfiLevel::Info,
            log_directory: dir.into(),
            platform: "test".into(),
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
    fn config_converts_and_validates() {
        let dir = std::env::temp_dir().join("lp_ffi_cfg");
        let c: Config = min_cfg(dir.to_str().unwrap()).to_core();
        assert_eq!(c.max_files, 10);
        assert!(c.validate().is_ok());
    }

    #[test]
    fn event_converts_metadata() {
        let mut md = HashMap::new();
        md.insert(
            "k".to_string(),
            FfiLogValue::Public {
                v: FfiValue::I64 { v: 1 },
            },
        );
        let ev = FfiLogEvent {
            ts_millis: 5,
            level: FfiLevel::Info,
            tag: "T".into(),
            message: "m".into(),
            thread: None,
            source: None,
            error: None,
            metadata: md,
            session_id: "S".into(),
        }
        .to_core();
        assert_eq!(ev.message, "m");
        assert_eq!(ev.metadata.len(), 1);
    }
}
