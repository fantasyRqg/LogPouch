//! Output formatters: JSONL (stable schema) and human-readable text.

use crate::event::LogEvent;
use crate::time_util::format_iso8601_millis;
use crate::value::Value;

pub trait Formatter {
    fn format(&self, ev: &LogEvent, platform: &str, out: &mut String);
}

pub struct JsonlFormatter;
pub struct TextFormatter;

impl Formatter for JsonlFormatter {
    fn format(&self, ev: &LogEvent, platform: &str, out: &mut String) {
        out.push('{');
        push_kv_str(out, "ts", &format_iso8601_millis(ev.ts_millis), true);
        push_kv_str(out, "level", ev.level.as_str(), false);
        push_kv_str(out, "platform", platform, false);
        push_kv_str(out, "tag", &ev.tag, false);
        push_kv_str(out, "message", &ev.message, false);
        push_kv_str(out, "session_id", &ev.session_id, false);
        if let Some(t) = &ev.thread {
            push_kv_str(out, "thread", t, false);
        }
        if !ev.metadata.is_empty() {
            out.push_str(",\"metadata\":{");
            for (i, (k, v)) in ev.metadata.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&serde_json::to_string(k).unwrap_or_default());
                out.push(':');
                out.push_str(&value_to_json(v.inner()));
            }
            out.push('}');
        }
        out.push('}');
    }
}

fn push_kv_str(out: &mut String, key: &str, val: &str, first: bool) {
    if !first {
        out.push(',');
    }
    out.push_str(&serde_json::to_string(key).unwrap_or_default());
    out.push(':');
    out.push_str(&serde_json::to_string(val).unwrap_or_default());
}

fn value_to_json(v: &Value) -> String {
    match v {
        Value::Str(s) => serde_json::to_string(s).unwrap_or_else(|_| "\"\"".into()),
        Value::I64(n) => n.to_string(),
        Value::F64(n) => serde_json::Number::from_f64(*n)
            .map(|num| num.to_string())
            .unwrap_or_else(|| "null".into()),
        Value::Bool(b) => b.to_string(),
    }
}

impl Formatter for TextFormatter {
    fn format(&self, ev: &LogEvent, _platform: &str, out: &mut String) {
        out.push_str(&format_iso8601_millis(ev.ts_millis));
        out.push(' ');
        out.push_str(&ev.level.as_str().to_uppercase());
        out.push_str(&format!(" [{}] {}", ev.tag, ev.message));
        for (k, v) in &ev.metadata {
            out.push_str(&format!(" {}={}", k, v.inner().as_display()));
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::level::Level;
    use crate::value::{LogValue, Value};

    fn sample() -> LogEvent {
        let mut ev = LogEvent::new(
            1_782_762_072_381,
            Level::Info,
            "Checkout",
            "Payment submitted",
            "01JZ",
        );
        ev.thread = Some("main".into());
        ev.metadata
            .insert("cartId".into(), LogValue::Public(Value::Str("<redacted>".into())));
        ev.metadata
            .insert("itemCount".into(), LogValue::Public(Value::I64(3)));
        ev
    }

    #[test]
    fn jsonl_matches_golden() {
        let mut out = String::new();
        JsonlFormatter.format(&sample(), "android", &mut out);
        let golden = include_str!("../tests/golden/event.jsonl");
        assert_eq!(out, golden.trim_end_matches('\n'));
    }

    #[test]
    fn jsonl_is_single_line() {
        let mut out = String::new();
        JsonlFormatter.format(&sample(), "android", &mut out);
        assert_eq!(out.matches('\n').count(), 0);
    }

    #[test]
    fn f64_serializes_as_json_number() {
        let mut ev = LogEvent::new(0, Level::Info, "T", "m", "S");
        ev.metadata
            .insert("ratio".into(), LogValue::Public(Value::F64(3.0)));
        let mut out = String::new();
        JsonlFormatter.format(&ev, "android", &mut out);
        assert!(out.contains("\"ratio\":3.0"), "expected float number, got: {out}");
        // must be valid JSON
        let _: serde_json::Value = serde_json::from_str(&out).unwrap();
    }

    #[test]
    fn f64_non_finite_serializes_as_null() {
        let mut ev = LogEvent::new(0, Level::Info, "T", "m", "S");
        ev.metadata
            .insert("bad".into(), LogValue::Public(Value::F64(f64::NAN)));
        let mut out = String::new();
        JsonlFormatter.format(&ev, "android", &mut out);
        assert!(!out.contains("NaN"), "NaN token must never appear: {out}");
        assert!(out.contains("\"bad\":null"), "expected null, got: {out}");
        let _: serde_json::Value = serde_json::from_str(&out).unwrap();
    }

    #[test]
    fn text_format_human_readable() {
        let mut out = String::new();
        TextFormatter.format(&sample(), "android", &mut out);
        assert!(out.starts_with("2026-"));
        assert!(out.contains("INFO [Checkout] Payment submitted"));
        assert!(out.contains("itemCount=3"));
    }
}
