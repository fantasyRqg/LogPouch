use crate::error::LogPouchError;
use crate::level::Level;
use crate::redaction::RedactionPolicy;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format {
    Jsonl,
    Text,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RotationPolicy {
    Size,
} // Time/SizeOrTime deferred to v0.2

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OverflowPolicy {
    Block,
    DropNewest,
    DropOldest,
    DropLowestLevel,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub minimum_level: Level,
    pub log_directory: PathBuf,
    pub platform: String,
    pub app_version: String,
    pub build_number: String,
    pub file_name_prefix: String,
    pub file_extension: String,
    pub format: Format,
    pub max_file_size_bytes: u64,
    pub max_files: u32,
    pub max_total_size_bytes: u64,
    pub max_file_age_secs: u64,
    pub rotation_policy: RotationPolicy,
    pub compression_enabled: bool,
    pub mirror_to_native_console: bool,
    pub async_writer_enabled: bool,
    pub flush_interval_ms: u64,
    pub queue_size: usize,
    pub overflow_policy: OverflowPolicy,
    pub journal_size_bytes: usize,
    pub session_tracking_enabled: bool,
    pub crash_marker_enabled: bool,
    pub redaction: RedactionPolicy,
}

impl Config {
    fn base(dir: PathBuf, level: Level, max_files: u32) -> Self {
        Config {
            minimum_level: level,
            log_directory: dir,
            platform: "unknown".into(),
            app_version: "unknown".to_string(),
            build_number: "0".to_string(),
            file_name_prefix: "logpouch".into(),
            file_extension: "jsonl".into(),
            format: Format::Jsonl,
            max_file_size_bytes: 2 * 1024 * 1024,
            max_files,
            max_total_size_bytes: 20 * 1024 * 1024,
            max_file_age_secs: 7 * 24 * 3600,
            rotation_policy: RotationPolicy::Size,
            compression_enabled: true,
            mirror_to_native_console: matches!(level, Level::Debug),
            async_writer_enabled: true,
            flush_interval_ms: 1000,
            queue_size: 4096,
            overflow_policy: OverflowPolicy::DropLowestLevel,
            journal_size_bytes: 512 * 1024,
            session_tracking_enabled: true,
            crash_marker_enabled: true,
            redaction: RedactionPolicy::mobile_safe(),
        }
    }
    pub fn release_default(dir: PathBuf) -> Self {
        Self::base(dir, Level::Info, 10)
    }
    pub fn debug_default(dir: PathBuf) -> Self {
        Self::base(dir, Level::Debug, 5)
    }

    pub fn validate(&self) -> Result<(), LogPouchError> {
        if self.max_file_size_bytes == 0 {
            return Err(LogPouchError::Config(
                "max_file_size_bytes must be > 0".into(),
            ));
        }
        if self.max_total_size_bytes < self.max_file_size_bytes {
            return Err(LogPouchError::Config(
                "max_total_size_bytes must be >= max_file_size_bytes".into(),
            ));
        }
        if self.queue_size == 0 {
            return Err(LogPouchError::Config("queue_size must be > 0".into()));
        }
        if self.journal_size_bytes <= 64 {
            return Err(LogPouchError::Config("journal_size_bytes too small".into()));
        }
        if self.file_name_prefix.is_empty() {
            return Err(LogPouchError::Config("file_name_prefix must not be empty".into()));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> PathBuf {
        std::env::temp_dir().join("lp_cfg")
    }

    #[test]
    fn release_default_values() {
        let c = Config::release_default(dir());
        assert_eq!(c.minimum_level, Level::Info);
        assert_eq!(c.max_file_size_bytes, 2 * 1024 * 1024);
        assert_eq!(c.max_files, 10);
        assert_eq!(c.max_total_size_bytes, 20 * 1024 * 1024);
        assert_eq!(c.overflow_policy, OverflowPolicy::DropLowestLevel);
        assert!(c.validate().is_ok());
    }

    #[test]
    fn debug_default_uses_debug_level() {
        assert_eq!(Config::debug_default(dir()).minimum_level, Level::Debug);
    }

    #[test]
    fn validate_rejects_total_smaller_than_file() {
        let mut c = Config::release_default(dir());
        c.max_total_size_bytes = c.max_file_size_bytes - 1;
        assert!(matches!(c.validate(), Err(LogPouchError::Config(_))));
    }

    #[test]
    fn validate_rejects_zero_file_size() {
        let mut c = Config::release_default(dir());
        c.max_file_size_bytes = 0;
        assert!(c.validate().is_err());
    }

    #[test]
    fn validate_accepts_hyphenated_prefix() {
        let mut c = Config::release_default(dir());
        c.file_name_prefix = "my-app".into();
        assert!(
            c.validate().is_ok(),
            "a hyphenated prefix is now supported (parser strips the known prefix)"
        );
    }

    #[test]
    fn validate_rejects_empty_prefix() {
        let mut c = Config::release_default(dir());
        c.file_name_prefix = String::new();
        assert!(matches!(c.validate(), Err(LogPouchError::Config(_))));
    }
}
