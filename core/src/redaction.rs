//! Redaction engine: tag-based value scrubbing plus regex body scanning.

use crate::event::LogEvent;
use crate::value::{LogValue, Value};
use regex::Regex;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PrivateStrategy {
    Redact,
    StableHash,
}

const REDACTED: &str = "<redacted>";

#[derive(Clone, Debug)]
pub struct RedactionPolicy {
    pub scan_message_body: bool,
    pub private_strategy: PrivateStrategy,
    patterns: Vec<Regex>,
}

impl RedactionPolicy {
    pub fn none() -> Self {
        RedactionPolicy {
            scan_message_body: false,
            private_strategy: PrivateStrategy::Redact,
            patterns: vec![],
        }
    }

    pub fn mobile_safe() -> Self {
        let raw = [
            r"[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}", // email
            r"(?i)bearer\s+[A-Za-z0-9._\-]+",                  // bearer token
            r"(?i)basic\s+[A-Za-z0-9+/=]+",                    // basic auth
            r"eyJ[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+\.[A-Za-z0-9_\-]+", // JWT
            r"\b(?:\d[ -]*?){13,16}\b",                        // card-like
            r"(?i)(password|access_token|refresh_token|api[_-]?key)\s*[=:]\s*\S+", // key=value
        ];
        let patterns = raw.iter().filter_map(|p| Regex::new(p).ok()).collect();
        RedactionPolicy {
            scan_message_body: true,
            private_strategy: PrivateStrategy::Redact,
            patterns,
        }
    }

    pub fn redact_event(&self, ev: &mut LogEvent) {
        // value tags first
        let keys: Vec<String> = ev.metadata.keys().cloned().collect();
        for k in keys {
            if let Some(v) = ev.metadata.get(&k) {
                let replacement = match v {
                    LogValue::Public(inner) => Some(LogValue::Public(inner.clone())),
                    LogValue::Secret(_) => Some(LogValue::Public(Value::Str(REDACTED.into()))),
                    LogValue::Private(inner) => match self.private_strategy {
                        PrivateStrategy::Redact => Some(LogValue::Public(Value::Str(REDACTED.into()))),
                        PrivateStrategy::StableHash => {
                            Some(LogValue::Public(Value::Str(stable_hash(&inner.as_display()))))
                        }
                    },
                };
                if let Some(r) = replacement {
                    ev.metadata.insert(k, r);
                }
            }
        }
        // regex body scan
        if self.scan_message_body {
            ev.message = self.scrub(&ev.message);
            if let Some(err) = ev.error.as_mut() {
                err.message = self.scrub(&err.message);
                if let Some(s) = err.stack.as_mut() {
                    *s = self.scrub(s);
                }
            }
        }
    }

    fn scrub(&self, input: &str) -> String {
        let mut out = input.to_string();
        for re in &self.patterns {
            out = re.replace_all(&out, REDACTED).into_owned();
        }
        out
    }
}

fn stable_hash(value: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    h.update(value.as_bytes());
    let digest = h.finalize();
    let full = format!("h:{:x}", digest);
    // A SHA-256 hex digest is always 64 chars, so "h:" + 64 = 66 >= 18.
    // `.get(..18)` avoids the `clippy::indexing_slicing` lint while keeping
    // identical behavior to `[..18]`.
    full.get(..18).unwrap_or(&full).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Level;

    fn ev_with(msg: &str) -> LogEvent {
        LogEvent::new(0, Level::Info, "T", msg, "S")
    }

    #[test]
    // Brief's verbatim assertions use BTreeMap `[]` indexing; the key is
    // inserted immediately above, so the access cannot panic.
    #[allow(clippy::indexing_slicing)]
    fn secret_value_always_redacted() {
        let mut ev = ev_with("x");
        ev.metadata
            .insert("token".into(), LogValue::Secret(Value::Str("abc123".into())));
        RedactionPolicy::mobile_safe().redact_event(&mut ev);
        assert_eq!(
            ev.metadata["token"],
            LogValue::Public(Value::Str("<redacted>".into()))
        );
    }

    #[test]
    // Brief's verbatim assertions use BTreeMap `[]` indexing; the key is
    // inserted immediately above, so the access cannot panic.
    #[allow(clippy::indexing_slicing)]
    fn public_value_passes_through() {
        let mut ev = ev_with("x");
        ev.metadata
            .insert("count".into(), LogValue::Public(Value::I64(3)));
        RedactionPolicy::mobile_safe().redact_event(&mut ev);
        assert_eq!(ev.metadata["count"], LogValue::Public(Value::I64(3)));
    }

    #[test]
    fn email_in_message_redacted() {
        let mut ev = ev_with("contact user@example.com now");
        RedactionPolicy::mobile_safe().redact_event(&mut ev);
        assert!(!ev.message.contains("user@example.com"));
        assert!(ev.message.contains("<redacted>"));
    }

    #[test]
    fn bearer_token_redacted() {
        let mut ev = ev_with("Authorization: Bearer abc.def.ghi");
        RedactionPolicy::mobile_safe().redact_event(&mut ev);
        assert!(!ev.message.contains("abc.def.ghi"));
    }

    #[test]
    fn none_policy_is_passthrough() {
        let mut ev = ev_with("user@example.com");
        RedactionPolicy::none().redact_event(&mut ev);
        assert_eq!(ev.message, "user@example.com");
    }
}
