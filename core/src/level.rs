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

    /// Map a stored discriminant back to a [`Level`]. Returns `None` for any
    /// value outside `0..=7`. This is the single source of truth for the
    /// `u8 -> Level` direction (the reverse is `level as u8`).
    pub fn from_u8(v: u8) -> Option<Level> {
        match v {
            0 => Some(Level::Trace),
            1 => Some(Level::Debug),
            2 => Some(Level::Info),
            3 => Some(Level::Notice),
            4 => Some(Level::Warning),
            5 => Some(Level::Error),
            6 => Some(Level::Critical),
            7 => Some(Level::Fault),
            _ => None,
        }
    }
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
    fn from_u8_round_trips_every_variant() {
        let all = [
            Level::Trace, Level::Debug, Level::Info, Level::Notice,
            Level::Warning, Level::Error, Level::Critical, Level::Fault,
        ];
        for l in all {
            assert_eq!(Level::from_u8(l as u8), Some(l));
        }
        assert_eq!(Level::from_u8(8), None);
        assert_eq!(Level::from_u8(255), None);
    }

    #[test]
    fn as_str_matches_spec_names() {
        assert_eq!(Level::Trace.as_str(), "trace");
        assert_eq!(Level::Notice.as_str(), "notice");
        assert_eq!(Level::Fault.as_str(), "fault");
    }
}
