use thiserror::Error;

#[derive(Error, Debug)]
pub enum LogPouchError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("log directory unavailable: {0}")]
    DirUnavailable(String),
    #[error("invalid config: {0}")]
    Config(String),
    #[error("rotation failed: {0}")]
    RotationFailed(String),
    #[error("bundle creation failed: {0}")]
    BundleFailed(String),
    #[error("engine not configured")]
    NotConfigured,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn io_error_converts_and_displays() {
        let io = std::io::Error::new(std::io::ErrorKind::NotFound, "nope");
        let e: LogPouchError = io.into();
        assert!(matches!(e, LogPouchError::Io(_)));
        assert!(e.to_string().contains("io error"));
    }

    #[test]
    fn config_error_message() {
        let e = LogPouchError::Config("bad".into());
        assert_eq!(e.to_string(), "invalid config: bad");
    }
}
