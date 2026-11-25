//! Wire types for the LocalSend protocol v2.2 plus Fling's private capability
//! extension. Field names follow the spec's JSON (camelCase) exactly.
//!
//! Spec: https://github.com/localsend/protocol

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Protocol version we announce. LocalSend peers ignore unknown patch versions.
pub const PROTOCOL_VERSION: &str = "2.2";
/// Default multicast group (spec §1).
pub const MULTICAST_ADDR: &str = "224.0.0.167";
/// Default UDP/TCP port (spec §1).
pub const DEFAULT_PORT: u16 = 53317;
/// Fling's private protocol marker embedded in device info.
pub const FLING_MARKER: &str = "fling";

/// `deviceType` values defined by the spec (§7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceType {
    Mobile,
    Desktop,
    Web,
    Headless,
    Server,
    /// Any value a future spec adds; the reference implementation falls back to
    /// `desktop`, so we preserve the raw string instead of failing.
    #[serde(untagged)]
    Other,
}

impl DeviceType {
    pub fn as_str(&self) -> &'static str {
        match self {
            DeviceType::Mobile => "mobile",
            DeviceType::Desktop => "desktop",
            DeviceType::Web => "web",
            DeviceType::Headless => "headless",
            DeviceType::Server => "server",
            DeviceType::Other => "desktop",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Http,
    Https,
}

impl Protocol {
    pub fn scheme(&self) -> &'static str {
        match self {
            Protocol::Http => "http",
            Protocol::Https => "https",
        }
    }
}

/// Fling's private extension block. Other LocalSend clients ignore unknown
/// keys, so advertising it is backwards compatible.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FlingCapabilities {
    /// Marker so peers can detect a Fling node without guessing by version.
    pub name: String,
    #[serde(default)]
    pub version: String,
    /// Parallel chunked transfers + resume are available on this node.
    #[serde(default)]
    pub fast_mode: bool,
    #[serde(default)]
    pub features: Vec<String>,
}

impl Default for FlingCapabilities {
    fn default() -> Self {
        Self {
            name: FLING_MARKER.to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            fast_mode: true,
            features: vec!["parallel".into(), "resume".into(), "multi-recipient".into()],
        }
    }
}

/// Device descriptor used by discovery, `register`, and the `info` field of
/// `prepare-upload` (spec §3, §4.1, §6.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub alias: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_type: Option<String>,
    pub fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub protocol: Option<Protocol>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<bool>,
    /// Only present in multicast announcements (spec §3.1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub announce: Option<bool>,
    /// Optional PIN challenge echoed by some clients.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<String>,
    /// Fling private extension (absent for reference LocalSend peers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fling: Option<FlingCapabilities>,
}

impl DeviceInfo {
    /// True when the peer speaks Fling's fast extension channel.
    pub fn supports_fast_mode(&self) -> bool {
        self.fling
            .as_ref()
            .is_some_and(|f| f.name == FLING_MARKER && f.fast_mode)
    }

    /// Base URL a sender should use to reach this device.
    pub fn base_url(&self) -> Option<String> {
        let port = self.port?;
        let scheme = self.protocol.unwrap_or(Protocol::Https).scheme();
        Some(format!("{scheme}://{port}"))
    }
}

/// File metadata for `prepare-upload` (spec §4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDto {
    pub id: String,
    pub file_name: String,
    pub size: u64,
    #[serde(default = "default_file_type")]
    pub file_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<FileMetadata>,
}

fn default_file_type() -> String {
    "application/octet-stream".to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMetadata {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessed: Option<String>,
}

/// Body of `POST /api/localsend/v2/prepare-upload` (spec §4.1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareUploadRequest {
    pub info: DeviceInfo,
    pub files: BTreeMap<String, FileDto>,
}

/// Successful `prepare-upload` response: per-file upload tokens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PrepareUploadResponse {
    pub session_id: String,
    pub files: BTreeMap<String, String>,
}

/// Body used by `register` and `info` (spec §3, §6.1).
pub type RegisterRequest = DeviceInfo;

/// One entry of `GET /api/localsend/v2/info` for debugging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InfoResponse {
    pub alias: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_type: Option<String>,
    pub fingerprint: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub download: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fling: Option<FlingCapabilities>,
}

/// Error payload returned by Fling on non-2xx responses. The spec only fixes
/// HTTP status codes; a body is a harmless extension understood by humans.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ErrorResponse {
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> DeviceInfo {
        DeviceInfo {
            alias: "Nice Orange".into(),
            version: "2.0".into(),
            device_model: Some("Samsung".into()),
            device_type: Some("mobile".into()),
            fingerprint: "random string".into(),
            port: Some(53317),
            protocol: Some(Protocol::Https),
            download: Some(true),
            announce: Some(true),
            pin: None,
            fling: None,
        }
    }

    #[test]
    fn device_info_matches_spec_field_names() {
        let json = serde_json::to_value(sample()).unwrap();
        assert_eq!(json["deviceModel"], "Samsung");
        assert_eq!(json["deviceType"], "mobile");
        assert_eq!(json["fingerprint"], "random string");
        assert_eq!(json["protocol"], "https");
        assert_eq!(json["announce"], true);
        // Absent optional values must not appear as null.
        assert!(json.get("pin").is_none());
        assert!(json.get("fling").is_none());
    }

    #[test]
    fn parses_reference_localsend_announcement() {
        // Exact shape from the protocol README §3.1.
        let raw = r#"{
          "alias": "Nice Orange",
          "version": "2.0",
          "deviceModel": "Samsung",
          "deviceType": "mobile",
          "fingerprint": "random string",
          "port": 53317,
          "protocol": "https",
          "download": true,
          "announce": true
        }"#;
        let info: DeviceInfo = serde_json::from_str(raw).unwrap();
        assert_eq!(info.alias, "Nice Orange");
        assert_eq!(info.base_url().as_deref(), Some("https://53317"));
        assert!(!info.supports_fast_mode());
    }

    #[test]
    fn unknown_device_type_and_extra_fields_are_tolerated() {
        let raw =
            r#"{"alias":"X","version":"2.1","deviceType":"tv","fingerprint":"f","futureField":42}"#;
        let info: DeviceInfo = serde_json::from_str(raw).unwrap();
        assert_eq!(info.device_type.as_deref(), Some("tv"));
        assert_eq!(info.fingerprint, "f");
    }

    #[test]
    fn prepare_upload_round_trip() {
        let req = PrepareUploadRequest {
            info: sample(),
            files: BTreeMap::from([(
                "some file id".to_string(),
                FileDto {
                    id: "some file id".into(),
                    file_name: "my image.png".into(),
                    size: 324242,
                    file_type: "image/jpeg".into(),
                    sha256: Some("abc".into()),
                    preview: None,
                    metadata: None,
                },
            )]),
        };
        let json = serde_json::to_value(&req).unwrap();
        assert_eq!(json["files"]["some file id"]["fileName"], "my image.png");
        assert_eq!(json["files"]["some file id"]["fileType"], "image/jpeg");
        assert_eq!(json["info"]["alias"], "Nice Orange");
        let back: PrepareUploadRequest = serde_json::from_value(json).unwrap();
        assert_eq!(back, req);
    }

    #[test]
    fn file_dto_accepts_minimal_body() {
        let raw = r#"{"id":"1","fileName":"a.txt","size":3}"#;
        let dto: FileDto = serde_json::from_str(raw).unwrap();
        assert_eq!(dto.file_type, "application/octet-stream");
        assert!(dto.sha256.is_none());
    }
}
