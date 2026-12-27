use std::error::Error;
use std::io;

use rustle_application::error::{AppError, ErrorCode, RecoveryHint};

pub type NcmResult<T> = Result<T, NcmError>;

/// Errors owned by Rustle's music-source adapter.
#[derive(Debug, thiserror::Error)]
pub enum NcmError {
    #[error("music service HTTP request failed")]
    Http(#[from] reqwest::Error),
    #[error("music request `{operation}` timed out")]
    Timeout { operation: &'static str },
    #[error("music session I/O failed")]
    Io(#[from] io::Error),
    #[error("music JSON conversion failed")]
    Json(#[from] serde_json::Error),
    #[error("music protocol response is invalid: {0}")]
    Protocol(String),
    #[error("music protocol operation `{operation}` failed")]
    ProtocolSource {
        operation: &'static str,
        #[source]
        source: Box<dyn Error + Send + Sync>,
    },
    #[error("music authentication is required: {0}")]
    Authentication(String),
    #[error("music service returned no playable audio for song {song_id}")]
    PlaybackUnavailable { song_id: u64 },
    #[error("music service rejected the operation: {0}")]
    Business(String),
    #[error("music service throttled the request")]
    RateLimited,
}

impl NcmError {
    pub fn protocol(message: impl Into<String>) -> Self {
        Self::Protocol(message.into())
    }

    pub fn protocol_source<E>(operation: &'static str, source: E) -> Self
    where
        E: Error + Send + Sync + 'static,
    {
        Self::ProtocolSource {
            operation,
            source: Box::new(source),
        }
    }

    pub fn business(message: impl Into<String>) -> Self {
        Self::Business(message.into())
    }

    pub fn is_rate_limited(&self) -> bool {
        matches!(self, Self::RateLimited)
    }

    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Http(error) if error.is_timeout() => ErrorCode::NetworkTimeout,
            Self::Http(_) => ErrorCode::NetworkRequestFailed,
            Self::Timeout { .. } => ErrorCode::NetworkTimeout,
            Self::Authentication(_) => ErrorCode::AuthenticationRequired,
            Self::RateLimited | Self::PlaybackUnavailable { .. } | Self::Business(_) => {
                ErrorCode::BusinessRejected
            }
            Self::Io(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                ErrorCode::StoragePermissionDenied
            }
            Self::Io(_) => ErrorCode::StorageQueryFailed,
            Self::Json(_) | Self::Protocol(_) | Self::ProtocolSource { .. } => {
                ErrorCode::ProtocolInvalidResponse
            }
        }
    }
}

impl From<NcmError> for AppError {
    fn from(error: NcmError) -> Self {
        let code = error.code();
        if error.is_rate_limited() {
            return AppError::with_source(code, "音乐服务请求过于频繁，请稍后重试", error)
                .with_recovery(RecoveryHint::Retry);
        }
        if matches!(error, NcmError::PlaybackUnavailable { .. }) {
            return AppError::with_source(code, "未获取到可用的音频播放地址", error)
                .with_recovery(RecoveryHint::None);
        }
        let summary = match code {
            ErrorCode::AuthenticationRequired => "Please sign in to continue",
            ErrorCode::BusinessRejected => "The music service rejected the operation",
            ErrorCode::NetworkTimeout => "The music service request timed out",
            ErrorCode::NetworkRequestFailed => "Could not reach the music service",
            _ => code.default_summary(),
        };
        let app_error = AppError::with_source(code, summary, error);
        if code == ErrorCode::BusinessRejected {
            app_error.with_recovery(RecoveryHint::None)
        } else {
            app_error
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_variants_map_by_type() {
        let auth = NcmError::Authentication("expired".into());
        let business = NcmError::Business("forbidden".into());
        let protocol = NcmError::Protocol("bad payload".into());
        assert_eq!(auth.code(), ErrorCode::AuthenticationRequired);
        assert_eq!(business.code(), ErrorCode::BusinessRejected);
        assert_eq!(protocol.code(), ErrorCode::ProtocolInvalidResponse);
    }

    #[test]
    fn throttling_has_safe_feedback_and_a_retry_hint() {
        let error = NcmError::RateLimited;
        assert!(error.is_rate_limited());
        let app: AppError = error.into();
        assert_eq!(app.recovery(), RecoveryHint::Retry);
    }

    #[test]
    fn unavailable_audio_is_distinct_from_a_server_rejection() {
        let unavailable: AppError = NcmError::PlaybackUnavailable { song_id: 7 }.into();
        assert_eq!(unavailable.user_summary(), "未获取到可用的音频播放地址");
        let rejected: AppError = NcmError::Business("private upstream payload".into()).into();
        assert!(!rejected.user_summary().contains("private upstream payload"));
    }
}
