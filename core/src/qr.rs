//! QR connection descriptors (Stage 3).
//!
//! A payload carries everything a joining device needs *before* it can talk to
//! the host: hotspot credentials (when Fling created one), the host address,
//! the TLS fingerprint to pin, and a one-time join token. It is signed with a
//! plain integrity tag so a corrupted or edited QR is rejected before any
//! network action.
//!
//! Format: `fling://connect/<base64url(json)>.<tag>` where `<tag>` is the
//! first 16 hex chars of `sha256("fling-qr-v1:" || json)`.
//!
//! The tag detects corruption and casual tampering, not a determined attacker:
//! the TLS fingerprint inside the payload is what authenticates the host.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{FlingError, Result};

pub const QR_SCHEME_PREFIX: &str = "fling://connect/";
pub const QR_VERSION: u8 = 1;
const TAG_DOMAIN: &str = "fling-qr-v1:";
/// Tokens shorter than this are rejected outright.
pub const MIN_TOKEN_LEN: usize = 32;
pub const MAX_SSID_LEN: usize = 32;
pub const MAX_PASSWORD_LEN: usize = 63;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionDescriptor {
    pub v: u8,
    /// Hotspot SSID; empty when the peers share an existing network.
    #[serde(default)]
    pub ssid: String,
    /// Hotspot password; empty for open/same-network connections.
    #[serde(default)]
    pub password: String,
    pub host: String,
    pub port: u16,
    /// Lowercase hex SHA-256 of the host certificate (64 chars).
    pub fingerprint: String,
    /// Join token. Reserved for the host-side join gate; the current server
    /// does not verify it yet, so treat it as a correlation id rather than an
    /// access control mechanism (see `docs/reports/stage-3-report.md`).
    pub token: String,
    pub expires_unix: u64,
}

impl ConnectionDescriptor {
    /// Build a descriptor valid for `ttl_secs`, generating a fresh join token.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        ssid: impl Into<String>,
        password: impl Into<String>,
        host: impl Into<String>,
        port: u16,
        fingerprint: impl Into<String>,
        ttl_secs: u64,
    ) -> Result<Self> {
        let now = now_unix();
        let descriptor = Self {
            v: QR_VERSION,
            ssid: ssid.into(),
            password: password.into(),
            host: host.into(),
            port,
            fingerprint: fingerprint.into().to_ascii_lowercase(),
            token: uuid::Uuid::new_v4().simple().to_string(),
            expires_unix: now.saturating_add(ttl_secs),
        };
        descriptor.validate()?;
        Ok(descriptor)
    }

    pub fn validate(&self) -> Result<()> {
        if self.v != QR_VERSION {
            return Err(FlingError::BadRequest(format!(
                "unsupported QR version {}",
                self.v
            )));
        }
        if self.ssid.chars().count() > MAX_SSID_LEN {
            return Err(FlingError::BadRequest("hotspot SSID too long".into()));
        }
        if self.password.chars().count() > MAX_PASSWORD_LEN {
            return Err(FlingError::BadRequest("hotspot password too long".into()));
        }
        if self.host.trim().is_empty()
            || self.host.contains(char::is_whitespace)
            || self.host.contains('/')
        {
            return Err(FlingError::BadRequest("invalid host in QR".into()));
        }
        if self.port == 0 {
            return Err(FlingError::BadRequest("invalid port in QR".into()));
        }
        if self.fingerprint.len() != 64 || !self.fingerprint.chars().all(|c| c.is_ascii_hexdigit())
        {
            return Err(FlingError::BadRequest(
                "QR fingerprint must be 64 hex characters".into(),
            ));
        }
        if self.token.len() < MIN_TOKEN_LEN {
            return Err(FlingError::BadRequest("QR join token too short".into()));
        }
        Ok(())
    }

    pub fn is_expired(&self, now: u64) -> bool {
        now >= self.expires_unix
    }

    pub fn to_payload(&self) -> Result<String> {
        self.validate()?;
        let json = serde_json::to_vec(self)?;
        let tag = Self::tag(&json);
        Ok(format!(
            "{QR_SCHEME_PREFIX}{}.{}",
            URL_SAFE_NO_PAD.encode(&json),
            tag
        ))
    }

    /// Parse and authenticate a scanned payload.
    pub fn parse(payload: &str, now: u64) -> Result<Self> {
        let rest = payload
            .strip_prefix(QR_SCHEME_PREFIX)
            .ok_or_else(|| FlingError::BadRequest("not a Fling QR code".into()))?;
        let (encoded, tag) = rest
            .rsplit_once('.')
            .ok_or_else(|| FlingError::BadRequest("QR payload is missing its tag".into()))?;
        let json = URL_SAFE_NO_PAD
            .decode(encoded)
            .map_err(|_| FlingError::BadRequest("QR payload is not valid base64".into()))?;
        if tag != Self::tag(&json) {
            return Err(FlingError::BadRequest(
                "QR payload failed integrity check".into(),
            ));
        }
        let descriptor: Self = serde_json::from_slice(&json)
            .map_err(|_| FlingError::BadRequest("QR payload is not valid JSON".into()))?;
        descriptor.validate()?;
        if descriptor.is_expired(now) {
            return Err(FlingError::BadRequest("QR code has expired".into()));
        }
        Ok(descriptor)
    }

    /// Seconds until expiry, or 0 once expired.
    pub fn seconds_left(&self, now: u64) -> u64 {
        self.expires_unix.saturating_sub(now)
    }

    fn tag(json: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(TAG_DOMAIN.as_bytes());
        hasher.update(json);
        hex::encode(hasher.finalize())[..16].to_string()
    }
}

pub fn now_unix() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn descriptor() -> ConnectionDescriptor {
        ConnectionDescriptor::new(
            "Fling-1234",
            "correct horse",
            "192.168.43.1",
            53317,
            "a".repeat(64),
            600,
        )
        .unwrap()
    }

    #[test]
    fn round_trips_through_payload() {
        let d = descriptor();
        let payload = d.to_payload().unwrap();
        assert!(payload.starts_with(QR_SCHEME_PREFIX));
        let parsed = ConnectionDescriptor::parse(&payload, now_unix()).unwrap();
        assert_eq!(parsed, d);
        assert!(parsed.seconds_left(now_unix()) > 0);
    }

    #[test]
    fn rejects_tampered_payloads() {
        let d = descriptor();
        let payload = d.to_payload().unwrap();
        // Flip one character inside the base64 body.
        let mut bytes = payload.clone().into_bytes();
        let idx = QR_SCHEME_PREFIX.len() + 3;
        bytes[idx] = if bytes[idx] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(bytes).unwrap();
        assert!(ConnectionDescriptor::parse(&tampered, now_unix()).is_err());
    }

    #[test]
    fn rejects_expired_and_foreign_payloads() {
        let d = descriptor();
        let payload = d.to_payload().unwrap();
        assert!(ConnectionDescriptor::parse(&payload, d.expires_unix).is_err());
        assert!(ConnectionDescriptor::parse("https://example.com", 0).is_err());
        assert!(ConnectionDescriptor::parse("fling://connect/abc", 0).is_err());
    }

    #[test]
    fn validation_rejects_bad_fields() {
        let mut d = descriptor();
        d.port = 0;
        assert!(d.validate().is_err());
        let mut d = descriptor();
        d.fingerprint = "xyz".into();
        assert!(d.validate().is_err());
        let mut d = descriptor();
        d.token = "short".into();
        assert!(d.validate().is_err());
        let mut d = descriptor();
        d.host = "bad host".into();
        assert!(d.validate().is_err());
        let mut d = descriptor();
        d.v = 99;
        assert!(d.validate().is_err());
    }
}
