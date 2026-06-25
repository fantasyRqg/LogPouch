#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

//! LogPouch FFI adapter. UniFFI (proc-macro) boundary over `logpouch_core`.

uniffi::setup_scaffolding!();

mod console;
mod error;
mod types;

#[cfg(test)]
mod smoke {
    #[test]
    fn crate_builds() {
        assert_eq!(2 + 2, 4);
    }
}
