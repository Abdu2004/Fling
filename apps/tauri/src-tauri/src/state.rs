//! Managed shell state: one node, one orchestrator, one server, plus the
//! settings/history/connection data the UI reads.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use fling_core::discovery::Discovery;
use fling_core::qr::ConnectionDescriptor;
use fling_core::sync::{ConflictPolicy, SyncPlan};
use fling_core::transfer::SendFile;
use fling_core::{HistoryStore, Node, NodeConfig, Orchestrator, PendingUpload, Settings};
use tauri::{AppHandle, Manager};

use crate::dto::UiDevice;

pub const APP_PORT: u16 = 53317;
pub const JOIN_TTL_SECS: u64 = 600;

#[derive(Debug, Clone)]
pub struct PeerRecord {
    pub info: fling_core::DeviceInfo,
    pub addr: SocketAddr,
}

#[derive(Debug, Clone)]
pub struct ReceiveState {
    pub descriptor: ConnectionDescriptor,
}

#[derive(Debug, Clone)]
pub struct InboundMeta {
    pub peer_alias: String,
    pub peer_fingerprint: String,
    pub file_name: String,
    pub size: u64,
}

#[derive(Debug, Clone)]
pub struct OutboundMeta {
    pub peer_alias: String,
    pub peer_fingerprint: String,
    pub files: Vec<SendFile>,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub node: Arc<Node>,
    pub orchestrator: Arc<Orchestrator>,
    pub settings: Mutex<Settings>,
    pub history: Mutex<HistoryStore>,
    pub connection: Mutex<fling_core::ConnectionFlow>,
    pub receiving: Mutex<Option<ReceiveState>>,
    /// Why the receiver is on shared Wi-Fi instead of its own hotspot.
    pub receive_note: Mutex<Option<String>>,
    /// Hotspot this app joined as a sender (SSID), cleared on disconnect.
    pub joined_hotspot: Mutex<Option<String>>,
    pub peers: Mutex<HashMap<String, PeerRecord>>,
    /// QR join tokens learned by scanning, keyed by the peer fingerprint.
    pub join_tokens: Mutex<HashMap<String, String>>,
    pub pending: Mutex<HashMap<String, PendingUpload>>,
    /// Incoming file id → metadata, for history on `FileReceived`.
    pub inbound_meta: Mutex<HashMap<String, InboundMeta>>,
    pub outbound: Mutex<HashMap<String, OutboundMeta>>,
    pub discovery: Option<Arc<Discovery>>,
    /// Why discovery is unavailable, if it is. Shown in Settings → Debug and
    /// emitted once at startup instead of being silently swallowed.
    pub discovery_error: Option<String>,
    pub server_addr: Option<SocketAddr>,
    pub server_error: Option<String>,
    pub sync_plan: Mutex<Option<SyncPlan>>,
}

impl AppState {
    pub fn new(app: &AppHandle) -> Result<Arc<Self>, String> {
        let data_dir = std::env::var_os("FLING_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| app.path().app_data_dir().ok())
            .ok_or_else(|| "cannot resolve app data dir".to_string())?;
        let port = std::env::var("FLING_PORT")
            .ok()
            .and_then(|value| value.parse::<u16>().ok())
            .unwrap_or(APP_PORT);
        tauri::async_runtime::block_on(Self::build(data_dir, port, Some(APP_PORT), false))
    }

    /// Build a shell instance without Tauri. Used by the app (through [`new`])
    /// and by the two-instance integration test.
    pub async fn build(
        data_dir: PathBuf,
        http_port: u16,
        discovery_port: Option<u16>,
        auto_accept: bool,
    ) -> Result<Arc<Self>, String> {
        std::fs::create_dir_all(&data_dir).map_err(|err| err.to_string())?;

        let mut settings = Settings::load(&data_dir);
        if settings.validate().is_err() {
            settings = Settings::default();
        }
        let _ = settings.save(&data_dir);

        let auto_accept = auto_accept || settings.auto_accept;
        let mut config = NodeConfig::default()
            .with_alias(settings.alias.clone())
            .with_dirs(&data_dir)
            .with_port(http_port);
        config.auto_accept = auto_accept;

        // Android: received files belong in public shared storage so the file
        // manager and gallery can see them. Probe before committing: if the
        // folder is not writable yet (permission prompt pending, work profile,
        // or a locked-down OEM build) fall back to app storage so Fling still
        // starts and can receive.
        #[cfg(target_os = "android")]
        if let Some(root) = fling_core::storage::android_public_root() {
            let staging = root.join(".incoming");
            if std::fs::create_dir_all(root.join("Images")).is_ok()
                && std::fs::create_dir_all(&staging).is_ok()
            {
                config.download_dir = root;
                config.staging_dir = staging;
                config.categorize_downloads = true;
            } else {
                tracing::warn!(
                    dir = %root.display(),
                    "public downloads not writable; received files use app storage"
                );
            }
        }
        let node = Arc::new(Node::new(config).map_err(|err| err.to_string())?);

        let (server_addr, server_error) = match fling_core::serve(node.clone()).await {
            Ok(running) => (Some(running.local_addr), None),
            Err(err) => (
                None,
                Some(format!("Fling could not listen on port {http_port}: {err}")),
            ),
        };

        let history = HistoryStore::open(data_dir.join(fling_core::history::HISTORY_FILE))
            .map_err(|err| format!("cannot open history: {err}"))?;

        let mut discovery_error = None;
        let discovery = match discovery_port {
            Some(port) => match Discovery::bind(port).await {
                Ok(discovery) => Some(Arc::new(discovery)),
                Err(err) => {
                    // Do not fall back to another port: peers announce on 53317,
                    // so a silent fallback would look like "nothing is nearby".
                    let message = format!(
                        "Device discovery is unavailable: cannot listen on UDP {port} ({err}). \
                         Close other Fling or LocalSend instances and restart the app."
                    );
                    tracing::error!("{message}");
                    discovery_error = Some(message);
                    None
                }
            },
            None => None,
        };

        let orchestrator = Arc::new(Orchestrator::new(node.clone()));

        Ok(Arc::new(Self {
            data_dir,
            node,
            orchestrator,
            settings: Mutex::new(settings),
            history: Mutex::new(history),
            connection: Mutex::new(fling_core::ConnectionFlow::with_default_timeout()),
            receiving: Mutex::new(None),
            receive_note: Mutex::new(None),
            joined_hotspot: Mutex::new(None),
            peers: Mutex::new(HashMap::new()),
            join_tokens: Mutex::new(HashMap::new()),
            pending: Mutex::new(HashMap::new()),
            inbound_meta: Mutex::new(HashMap::new()),
            outbound: Mutex::new(HashMap::new()),
            discovery,
            discovery_error,
            server_addr,
            server_error,
            sync_plan: Mutex::new(None),
        }))
    }

    pub fn device_list(&self) -> Vec<UiDevice> {
        let mut devices: Vec<UiDevice> = self
            .peers
            .lock()
            .unwrap()
            .values()
            .map(|peer| UiDevice::from_info(&peer.info, Some(peer.addr)))
            .collect();
        devices.sort_by_key(|device| device.alias.to_lowercase());
        devices
    }

    pub fn peer(&self, id: &str) -> Option<PeerRecord> {
        self.peers.lock().unwrap().get(id).cloned()
    }

    pub fn expand_path(input: &str) -> PathBuf {
        let home = std::env::var("HOME").ok();
        if input == "~" {
            if let Some(home) = home {
                return PathBuf::from(home);
            }
        }
        if let (Some(rest), Some(home)) = (input.strip_prefix("~/"), home) {
            return PathBuf::from(home).join(rest);
        }
        PathBuf::from(input)
    }

    /// Address to embed in the connection QR code and advertise.
    ///
    /// A UDP "connect" only reports the default route, which on a phone can be
    /// cellular (especially on a hotspot without internet) even though the
    /// peer is on Wi-Fi. Prefer an interface that looks like Wi-Fi/Ethernet.
    pub fn local_ip() -> String {
        if let Some(ip) = fling_core::discovery::local_ipv4() {
            return ip.to_string();
        }
        std::net::UdpSocket::bind("0.0.0.0:0")
            .and_then(|socket| {
                // Connecting a UDP socket does not send packets; it only picks
                // the interface the OS would use.
                socket.connect("8.8.8.8:80")?;
                socket.local_addr()
            })
            .map(|addr| addr.ip().to_string())
            .unwrap_or_else(|_| "127.0.0.1".to_string())
    }

    pub fn connection_dto(&self) -> crate::dto::UiConnection {
        let flow = self.connection.lock().unwrap();
        let descriptor = flow.descriptor().cloned().or_else(|| {
            self.receiving
                .lock()
                .unwrap()
                .as_ref()
                .map(|receiving| receiving.descriptor.clone())
        });
        let time_left = descriptor
            .as_ref()
            .map(|d| d.seconds_left(fling_core::qr::now_unix()))
            .unwrap_or(0);
        let note = match flow.state() {
            fling_core::ConnectionState::SameWifiFallback { .. } => {
                self.receive_note.lock().unwrap().clone().or_else(|| {
                    Some("Using this Wi-Fi. Both devices must be on the same network.".to_string())
                })
            }
            fling_core::ConnectionState::Failed(error) => Some(error.to_string()),
            _ => None,
        };
        let mut dto = crate::dto::UiConnection::from_state(flow.state(), note, time_left);
        if let Some(descriptor) = descriptor {
            dto.qr_payload = descriptor.to_payload().unwrap_or_default();
            dto.ssid = descriptor.ssid;
            dto.password = descriptor.password;
        }
        dto
    }

    pub fn record_history(
        &self,
        direction: fling_core::history::TransferDirection,
        peer_alias: &str,
        peer_fingerprint: &str,
        file_name: &str,
        bytes: u64,
        status: fling_core::history::TransferStatus,
    ) {
        let (enabled, limit) = {
            let settings = self.settings.lock().unwrap();
            (settings.history_enabled, settings.history_limit)
        };
        if !enabled {
            return;
        }
        let store = self.history.lock().unwrap();
        if let Err(err) = store.record(
            direction,
            peer_alias,
            peer_fingerprint,
            file_name,
            bytes,
            status,
            None,
        ) {
            tracing::warn!("history record failed: {err}");
            return;
        }
        let _ = store.prune(limit);
    }

    pub fn history_entries(&self) -> Vec<crate::dto::UiHistoryEntry> {
        let store = self.history.lock().unwrap();
        store
            .recent(500)
            .unwrap_or_default()
            .into_iter()
            .map(crate::dto::UiHistoryEntry::from)
            .collect()
    }

    pub async fn build_plan(
        &self,
        peer_id: &str,
        folder: &str,
        policy: ConflictPolicy,
        metered: bool,
    ) -> Result<SyncPlan, String> {
        let peer = self
            .peer(peer_id)
            .ok_or_else(|| "choose a sync target first".to_string())?;
        let rules = fling_core::sync::IgnoreRules::default();
        let folder = Self::expand_path(folder);
        let local = fling_core::sync::scan_folder(&folder, &rules).map_err(|e| e.to_string())?;
        let root_name = fling_core::sync::sync_root_name(&folder).map_err(|e| e.to_string())?;
        let client = fling_core::PeerClient::from_device(&peer.info, peer.addr)
            .map_err(|e| e.to_string())?
            .with_pinned_fingerprint(peer.info.fingerprint.clone());
        let remote = client
            .sync_index(&root_name)
            .await
            .map_err(|e| e.to_string())?;
        let metered_policy = self.settings.lock().unwrap().metered_policy;
        Ok(SyncPlan::build_with_network(
            folder,
            &local,
            &remote,
            policy,
            metered,
            metered_policy,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_home_paths_only_at_the_start() {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/home/test".into());
        assert_eq!(AppState::expand_path("~"), PathBuf::from(&home));
        assert_eq!(
            AppState::expand_path("~/Downloads"),
            PathBuf::from(&home).join("Downloads")
        );
        assert_eq!(AppState::expand_path("/tmp/x"), PathBuf::from("/tmp/x"));
        assert_eq!(AppState::expand_path("rel/~/x"), PathBuf::from("rel/~/x"));
    }
}
