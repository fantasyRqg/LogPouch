//! Log event model.

use crate::level::Level;
use crate::value::LogValue;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Source {
    pub file: String,
    pub line: u32,
    pub function: String,
}

#[derive(Clone, Debug)]
pub struct ErrorInfo {
    pub kind: String,
    pub message: String,
    pub stack: Option<String>,
}

#[derive(Clone, Debug)]
pub struct LogEvent {
    pub ts_millis: u64,
    pub level: Level,
    pub tag: String,
    pub message: String,
    pub thread: Option<String>,
    pub source: Option<Source>,
    pub error: Option<ErrorInfo>,
    pub metadata: BTreeMap<String, LogValue>,
    pub session_id: String,
}

impl LogEvent {
    pub fn new(ts_millis: u64, level: Level, tag: &str, message: &str, session_id: &str) -> Self {
        LogEvent {
            ts_millis,
            level,
            tag: tag.to_string(),
            message: message.to_string(),
            thread: None,
            source: None,
            error: None,
            metadata: BTreeMap::new(),
            session_id: session_id.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_event_has_required_fields_and_empty_metadata() {
        let ev = LogEvent::new(1_776_297_600_000, Level::Info, "Net", "ok", "01JZ");
        assert_eq!(ev.level, Level::Info);
        assert_eq!(ev.tag, "Net");
        assert_eq!(ev.message, "ok");
        assert_eq!(ev.session_id, "01JZ");
        assert!(ev.metadata.is_empty());
        assert!(ev.error.is_none());
    }
}
