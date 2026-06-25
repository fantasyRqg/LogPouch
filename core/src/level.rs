use serde::{Deserialize, Serialize};

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Trace = 0, Debug = 1, Info = 2, Notice = 3,
    Warning = 4, Error = 5, Critical = 6, Fault = 7,
}

impl Level {
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Trace => "trace", Level::Debug => "debug", Level::Info => "info",
            Level::Notice => "notice", Level::Warning => "warning", Level::Error => "error",
            Level::Critical => "critical", Level::Fault => "fault",
        }
    }
    pub fn enabled(self, min: Level) -> bool { self >= min }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ordering_and_filtering() {
        assert!(Level::Error > Level::Info);
        assert!(Level::Info.enabled(Level::Info));
        assert!(Level::Error.enabled(Level::Info));
        assert!(!Level::Debug.enabled(Level::Info));
    }

    #[test]
    fn as_str_matches_spec_names() {
        assert_eq!(Level::Trace.as_str(), "trace");
        assert_eq!(Level::Notice.as_str(), "notice");
        assert_eq!(Level::Fault.as_str(), "fault");
    }
}
