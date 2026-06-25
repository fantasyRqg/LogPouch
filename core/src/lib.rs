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

#[cfg(test)]
mod smoke {
    #[test]
    fn crate_builds() {
        assert_eq!(2 + 2, 4);
    }
}
