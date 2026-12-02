//! Node configuration and defaults.

use std::collections::HashSet;
use std::net::SocketAddr;
use std::path::PathBuf;

use crate::model::{DeviceType, DEFAULT_PORT};

#[derive(Debug, Clone)]
pub struct NodeConfig {
    /// Friendly name shown to peers. Randomised by [`random_alias`] if empty.
    pub alias: String,
    pub device_model: Option<String>,
    pub device_type: DeviceType,
    /// TCP port of the local HTTP(S) server.
    pub port: u16,
    /// Shared UDP port used for multicast announcements. Distinct from `port`
    /// so several nodes on one host can listen on the same group.
    pub discovery_port: u16,
    /// Address the server binds to.
    pub bind_addr: SocketAddr,
    /// Where received files are written.
    pub download_dir: PathBuf,
    /// Where the device certificate and session manifests live.
    pub data_dir: PathBuf,
    /// Scratch space for in-flight transfers. Kept apart from `download_dir`
    /// so a half-written file never appears in the user's Downloads folder.
    pub staging_dir: PathBuf,
    /// Sort received files into `Images`/`Videos`/`Audio`/`Documents` under
    /// `download_dir`. Enabled by the Android shell, which points
    /// `download_dir` at public shared storage.
    pub categorize_downloads: bool,
    /// Accept transfers from any peer without a prompt (dev/tests only).
    pub auto_accept: bool,
    /// Fingerprints that skip the accept prompt.
    pub trusted_devices: HashSet<String>,
    /// Concurrent receiving sessions allowed at once.
    pub max_sessions: usize,
    /// How long an unknown device's request waits for a user decision.
    pub accept_timeout: std::time::Duration,
    /// QR join token. When set, every upload endpoint requires the client to
    /// send it in the `x-fling-join-token` header.
    pub join_token: Option<String>,
}

impl Default for NodeConfig {
    fn default() -> Self {
        let data_dir = PathBuf::from(".fling");
        Self {
            alias: random_alias(),
            device_model: Some(std::env::consts::OS.to_string()),
            device_type: if cfg!(target_os = "android") {
                DeviceType::Mobile
            } else {
                DeviceType::Desktop
            },
            port: DEFAULT_PORT,
            discovery_port: DEFAULT_PORT,
            bind_addr: SocketAddr::from(([0, 0, 0, 0], DEFAULT_PORT)),
            download_dir: data_dir.join("downloads"),
            staging_dir: data_dir.join("incoming"),
            data_dir,
            categorize_downloads: false,
            auto_accept: false,
            trusted_devices: HashSet::new(),
            max_sessions: 16,
            accept_timeout: std::time::Duration::from_secs(45),
            join_token: None,
        }
    }
}

impl NodeConfig {
    pub fn with_port(mut self, port: u16) -> Self {
        self.port = port;
        self.bind_addr = SocketAddr::from(([0, 0, 0, 0], port));
        self
    }

    pub fn with_dirs(mut self, data_dir: impl Into<PathBuf>) -> Self {
        let data = data_dir.into();
        self.download_dir = data.join("downloads");
        self.staging_dir = data.join("incoming");
        self.data_dir = data;
        self
    }

    pub fn with_alias(mut self, alias: impl Into<String>) -> Self {
        self.alias = alias.into();
        self
    }

    /// Require this QR token on upload requests.
    pub fn with_join_token(mut self, token: impl Into<String>) -> Self {
        self.join_token = Some(token.into());
        self
    }
}

/// Friendly default device name in the spirit of LocalSend's "Nice Orange".
pub fn random_alias() -> String {
    const ADJECTIVES: &[&str] = &[
        "Swift", "Quiet", "Bright", "Lucky", "Brave", "Calm", "Clever", "Cosmic", "Amber", "Vivid",
    ];
    const NOUNS: &[&str] = &[
        "Falcon", "Maple", "Comet", "Otter", "Pixel", "Cedar", "Lynx", "Harbor", "Willow", "Nova",
    ];
    use rand::Rng;
    let mut rng = rand::thread_rng();
    let a = ADJECTIVES[rng.gen_range(0..ADJECTIVES.len())];
    let n = NOUNS[rng.gen_range(0..NOUNS.len())];
    format!("{a} {n}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn random_alias_is_two_words() {
        let alias = random_alias();
        assert_eq!(alias.split_whitespace().count(), 2, "{alias}");
    }

    #[test]
    fn every_port_keeps_the_wildcard_bind() {
        // Asymmetric hotspot transfers came from a server bound to one LAN IP.
        // The default and every builder must stay on 0.0.0.0 so the hotspot
        // subnet (192.168.43.x) reaches the same listener.
        let cfg = NodeConfig::default();
        assert!(cfg.bind_addr.ip().is_unspecified());
        assert_eq!(cfg.bind_addr.port(), crate::model::DEFAULT_PORT);
        let cfg = cfg.with_port(41000);
        assert!(cfg.bind_addr.ip().is_unspecified());
        assert_eq!(cfg.bind_addr.port(), 41000);
    }

    #[test]
    fn builders_keep_dirs_consistent() {
        let cfg = NodeConfig::default().with_port(1234).with_dirs("/tmp/x");
        assert_eq!(cfg.port, 1234);
        assert_eq!(cfg.bind_addr.port(), 1234);
        assert_eq!(cfg.download_dir, PathBuf::from("/tmp/x/downloads"));
        assert_eq!(cfg.staging_dir, PathBuf::from("/tmp/x/incoming"));
    }
}
