use logpouch_core::error::LogPouchError;

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiError {
    #[error("io error: {msg}")]
    Io { msg: String },
    #[error("config error: {msg}")]
    Config { msg: String },
    #[error("not configured")]
    NotConfigured,
    #[error("operation failed: {msg}")]
    Failed { msg: String },
}

impl From<LogPouchError> for FfiError {
    fn from(e: LogPouchError) -> Self {
        match e {
            LogPouchError::Io(io) => FfiError::Io { msg: io.to_string() },
            LogPouchError::DirUnavailable(m) => FfiError::Io { msg: m },
            LogPouchError::Config(m) => FfiError::Config { msg: m },
            LogPouchError::NotConfigured => FfiError::NotConfigured,
            LogPouchError::RotationFailed(m) | LogPouchError::BundleFailed(m) => {
                FfiError::Failed { msg: m }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_core_errors() {
        let e: FfiError = LogPouchError::NotConfigured.into();
        assert!(matches!(e, FfiError::NotConfigured));
        let e: FfiError = LogPouchError::Config("bad".into()).into();
        assert!(matches!(e, FfiError::Config { .. }));
    }
}
