//! Typed errors with stable HTTP mappings and human-readable text.

use thiserror::Error;

#[derive(Debug, Error)]
pub enum FlingError {
    #[error("network error: {0}")]
    Network(String),
    /// The peer address did not answer at the TCP/TLS layer. Kept separate
    /// from other network failures so the shell can show one clean message
    /// ("same Wi-Fi or Hotspot") instead of a socket error.
    #[error("device unreachable: {0}")]
    Unreachable(String),
    #[error("invalid request: {0}")]
    BadRequest(String),
    #[error("authentication failed: {0}")]
    Unauthorized(String),
    #[error("request rejected: {0}")]
    Forbidden(String),
    #[error("session conflict: {0}")]
    Conflict(String),
    #[error("too many requests: {0}")]
    TooManyRequests(String),
    #[error("checksum mismatch: {0}")]
    ChecksumMismatch(String),
    #[error("receiving side failed: {0}")]
    Receiver(String),
    #[error("protocol error: {0}")]
    Protocol(String),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("storage error: {0}")]
    Storage(String),
    #[error("certificate error: {0}")]
    Certificate(String),
    #[error("TLS error: {0}")]
    Tls(String),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

impl FlingError {
    /// HTTP status the protocol spec prescribes for this failure (§4.1, §4.2).
    pub fn status_code(&self) -> u16 {
        match self {
            FlingError::BadRequest(_) => 400,
            FlingError::Unauthorized(_) => 401,
            FlingError::Forbidden(_) => 403,
            FlingError::Conflict(_) => 409,
            FlingError::ChecksumMismatch(_) => 422,
            FlingError::TooManyRequests(_) => 429,
            _ => 500,
        }
    }
}

pub type Result<T> = std::result::Result<T, FlingError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_codes_follow_spec() {
        assert_eq!(FlingError::BadRequest("x".into()).status_code(), 400);
        assert_eq!(FlingError::Unauthorized("x".into()).status_code(), 401);
        assert_eq!(FlingError::Forbidden("x".into()).status_code(), 403);
        assert_eq!(FlingError::Conflict("x".into()).status_code(), 409);
        assert_eq!(FlingError::ChecksumMismatch("x".into()).status_code(), 422);
        assert_eq!(FlingError::TooManyRequests("x".into()).status_code(), 429);
        assert_eq!(FlingError::Network("x".into()).status_code(), 500);
        assert_eq!(FlingError::Unreachable("x".into()).status_code(), 500);
    }

    #[test]
    fn unreachable_reads_cleanly() {
        assert_eq!(
            FlingError::Unreachable("192.168.43.1:53317".into()).to_string(),
            "device unreachable: 192.168.43.1:53317"
        );
    }

    #[test]
    fn messages_are_human_readable() {
        assert_eq!(
            FlingError::Forbidden("device declined".into()).to_string(),
            "request rejected: device declined"
        );
    }
}
