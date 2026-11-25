//! User settings (Stage 4).
//!
//! Settings live in `<data_dir>/settings.json` and are written atomically
//! (temp file + rename) so a crash mid-save cannot leave a truncated file.
//! Unknown fields are preserved on disk by ignoring them on read: a newer
//! build's settings survive a downgrade without being wiped.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{FlingError, Result};

pub const SETTINGS_FILE: &str = "settings.json";
pub const MIN_ALIAS_LEN: usize = 1;
pub const MAX_ALIAS_LEN: usize = 32;
pub const MAX_HISTORY_LIMIT: u32 = 10_000;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    #[default]
    System,
    Light,
    Dark,
}

/// Whether sync may run on a connection the OS reports as metered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MeteredPolicy {
    /// Never sync on a metered link.
    Never,
    /// Sync only when the user asked for it explicitly.
    #[default]
    Ask,
    /// Sync regardless.
    Always,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub alias: String,
    pub theme: ThemeMode,
    /// Empty means "use the platform default downloads folder".
    pub download_dir: String,
    pub auto_accept: bool,
    pub history_enabled: bool,
    pub history_limit: u32,
    pub sync_enabled: bool,
    pub metered_policy: MeteredPolicy,
    /// Show received files in the gallery / media scanner (Android).
    pub save_to_gallery: bool,
    /// Keep a foreground service alive while receiving (Android).
    pub keep_screen_awake: bool,
    /// Fingerprints of devices that skip the accept prompt.
    pub trusted_devices: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            alias: crate::config::random_alias(),
            theme: ThemeMode::System,
            download_dir: String::new(),
            auto_accept: false,
            history_enabled: true,
            history_limit: 500,
            sync_enabled: false,
            metered_policy: MeteredPolicy::Ask,
            save_to_gallery: true,
            keep_screen_awake: false,
            trusted_devices: Vec::new(),
        }
    }
}

impl Settings {
    /// Trim and validate user-editable fields.
    pub fn validate(&mut self) -> Result<()> {
        self.alias = self.alias.trim().to_string();
        let alias_len = self.alias.chars().count();
        if !(MIN_ALIAS_LEN..=MAX_ALIAS_LEN).contains(&alias_len) {
            return Err(FlingError::BadRequest(format!(
                "device name must be {MIN_ALIAS_LEN}-{MAX_ALIAS_LEN} characters"
            )));
        }
        if self.history_limit == 0 || self.history_limit > MAX_HISTORY_LIMIT {
            return Err(FlingError::BadRequest(format!(
                "history limit must be between 1 and {MAX_HISTORY_LIMIT}"
            )));
        }
        for fingerprint in &self.trusted_devices {
            if fingerprint.len() != 64 || !fingerprint.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(FlingError::BadRequest(
                    "trusted device fingerprints must be 64 hex characters".into(),
                ));
            }
        }
        self.trusted_devices.sort();
        self.trusted_devices.dedup();
        Ok(())
    }

    pub fn is_trusted(&self, fingerprint: &str) -> bool {
        self.trusted_devices
            .iter()
            .any(|f| f.eq_ignore_ascii_case(fingerprint))
    }

    pub fn trust(&mut self, fingerprint: &str) -> Result<()> {
        if fingerprint.len() != 64 || !fingerprint.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(FlingError::BadRequest("invalid fingerprint".into()));
        }
        let fingerprint = fingerprint.to_ascii_lowercase();
        if !self.trusted_devices.contains(&fingerprint) {
            self.trusted_devices.push(fingerprint);
            self.trusted_devices.sort();
        }
        Ok(())
    }

    pub fn untrust(&mut self, fingerprint: &str) {
        self.trusted_devices
            .retain(|f| !f.eq_ignore_ascii_case(fingerprint));
    }

    pub fn download_dir_or(&self, fallback: &Path) -> PathBuf {
        if self.download_dir.trim().is_empty() {
            fallback.to_path_buf()
        } else {
            PathBuf::from(self.download_dir.trim())
        }
    }

    /// Load settings, falling back to defaults with a warning when the file is
    /// missing or corrupt. A corrupt file is renamed to `.corrupt` rather than
    /// deleted so the user can inspect it.
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join(SETTINGS_FILE);
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(_) => return Self::default(),
        };
        match serde_json::from_str::<Self>(&raw) {
            Ok(mut settings) => {
                if settings.validate().is_ok() {
                    settings
                } else {
                    tracing::warn!(path = %path.display(), "settings invalid; using defaults");
                    let _ = fs::rename(&path, path.with_extension("json.corrupt"));
                    Self::default()
                }
            }
            Err(_) => {
                tracing::warn!(path = %path.display(), "settings unreadable; using defaults");
                let backup = path.with_extension("json.corrupt");
                let _ = fs::rename(&path, backup);
                Self::default()
            }
        }
    }

    /// Atomically persist settings, creating `data_dir` if needed.
    pub fn save(&mut self, data_dir: &Path) -> Result<()> {
        self.validate()?;
        fs::create_dir_all(data_dir)?;
        let path = data_dir.join(SETTINGS_FILE);
        let tmp = data_dir.join(format!("{SETTINGS_FILE}.tmp"));
        let json = serde_json::to_vec_pretty(self)?;
        {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(&json)?;
            file.sync_all()?;
        }
        restrict_permissions(&tmp);
        fs::rename(&tmp, &path)?;
        Ok(())
    }
}

#[cfg(unix)]
fn restrict_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn restrict_permissions(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn settings() -> Settings {
        Settings {
            alias: "Test Device".into(),
            ..Default::default()
        }
    }

    #[test]
    fn round_trips_and_creates_dirs() {
        let dir = TempDir::new().unwrap();
        let data = dir.path().join("nested/data");
        let mut s = settings();
        s.history_limit = 42;
        s.trust("A".repeat(64).as_str()).unwrap();
        s.save(&data).unwrap();
        assert!(data.join(SETTINGS_FILE).exists());
        let loaded = Settings::load(&data);
        assert_eq!(loaded.alias, "Test Device");
        assert_eq!(loaded.history_limit, 42);
        assert!(loaded.is_trusted(&"a".repeat(64)));
        // Temp file is not left behind.
        assert!(!data.join(format!("{SETTINGS_FILE}.tmp")).exists());
    }

    #[cfg(unix)]
    #[test]
    fn saved_file_is_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = TempDir::new().unwrap();
        settings().save(dir.path()).unwrap();
        let meta = fs::metadata(dir.path().join(SETTINGS_FILE)).unwrap();
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn missing_file_yields_defaults() {
        let dir = TempDir::new().unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.theme, ThemeMode::System);
        assert!(s.history_enabled);
    }

    #[test]
    fn corrupt_file_is_quarantined_not_deleted() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join(SETTINGS_FILE), "{ not json").unwrap();
        let mut s = Settings::load(dir.path());
        assert!(s.validate().is_ok());
        assert!(dir.path().join("settings.json.corrupt").exists());
    }

    #[test]
    fn unknown_fields_are_tolerated() {
        let dir = TempDir::new().unwrap();
        fs::write(
            dir.path().join(SETTINGS_FILE),
            r#"{"alias":"Keep Me","futureOption":true,"historyLimit":77}"#,
        )
        .unwrap();
        let s = Settings::load(dir.path());
        assert_eq!(s.alias, "Keep Me");
        assert_eq!(s.history_limit, 77);
    }

    #[test]
    fn validation_rejects_bad_values() {
        let mut s = settings();
        s.alias = "   ".into();
        assert!(s.validate().is_err());
        let mut s = settings();
        s.alias = "x".repeat(MAX_ALIAS_LEN + 1);
        assert!(s.validate().is_err());
        let mut s = settings();
        s.history_limit = 0;
        assert!(s.validate().is_err());
        let mut s = settings();
        s.history_limit = MAX_HISTORY_LIMIT + 1;
        assert!(s.validate().is_err());
        let mut s = settings();
        s.trusted_devices = vec!["nope".into()];
        assert!(s.validate().is_err());
    }

    #[test]
    fn trust_is_idempotent_and_case_insensitive() {
        let mut s = settings();
        let fp = "C".repeat(64);
        s.trust(&fp).unwrap();
        s.trust(&fp.to_lowercase()).unwrap();
        assert_eq!(s.trusted_devices.len(), 1);
        assert!(s.is_trusted(&fp));
        s.untrust(&fp.to_lowercase());
        assert!(!s.is_trusted(&fp));
        assert!(s.trust("short").is_err());
    }

    #[test]
    fn download_dir_falls_back_when_blank() {
        let mut s = settings();
        let fallback = Path::new("/tmp/downloads");
        assert_eq!(s.download_dir_or(fallback), fallback);
        s.download_dir = "  /data/fling  ".into();
        assert_eq!(s.download_dir_or(fallback), PathBuf::from("/data/fling"));
    }
}
