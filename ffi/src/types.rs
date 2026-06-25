//! UniFFI scalar & enum DTOs over `logpouch_core` types.
//!
//! The `to_core`/`from_core` conversions are consumed by later FFI tasks, so
//! they are not yet referenced within this crate.
#![allow(dead_code)]

use logpouch_core::config::{Format, OverflowPolicy};
use logpouch_core::level::Level;
use logpouch_core::redaction::RedactionPolicy;
use logpouch_core::value::{LogValue, Value};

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
