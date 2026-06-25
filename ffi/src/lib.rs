#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! LogPouch FFI adapter. UniFFI (proc-macro) boundary over `logpouch_core`.

uniffi::setup_scaffolding!();

mod console;
mod engine;
mod error;
mod types;

use crate::console::ConsoleSink;
use crate::error::FfiError;
use crate::types::{FfiBundleMetadata, FfiBundleOptions, FfiConfig, FfiLevel, FfiLogEvent, FfiStatus};

#[uniffi::export]
pub fn configure(config: FfiConfig, console: Option<Box<dyn ConsoleSink>>) -> Result<(), FfiError> {
    engine::configure(config, console)
}

#[uniffi::export]
pub fn log_event(event: FfiLogEvent) {
    engine::log_event(event)
}

#[uniffi::export]
pub fn set_minimum_level(level: FfiLevel) {
    engine::set_minimum_level(level)
}

#[uniffi::export]
pub fn disable() {
    engine::disable()
}

#[uniffi::export]
pub fn flush() -> Result<(), FfiError> {
    engine::flush()
}

#[uniffi::export]
pub fn create_support_bundle(
    out_dir: String,
    options: FfiBundleOptions,
    metadata: FfiBundleMetadata,
) -> Result<String, FfiError> {
    engine::create_support_bundle(out_dir, options, metadata)
}

#[uniffi::export]
pub fn delete_all_logs() -> Result<(), FfiError> {
    engine::delete_all_logs()
}

#[uniffi::export]
pub fn status() -> FfiStatus {
    engine::status()
}

#[uniffi::export]
pub fn shutdown() -> Result<(), FfiError> {
    engine::shutdown()
}

#[cfg(test)]
mod smoke {
    #[test]
    fn crate_builds() {
        assert_eq!(2 + 2, 4);
    }
}
