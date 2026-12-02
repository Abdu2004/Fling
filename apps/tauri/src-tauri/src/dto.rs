//! JSON shapes the React UI consumes. Field names are camelCase and mirror
//! `apps/ui/src/types.ts`; keep the two in sync.

use std::net::SocketAddr;

use fling_core::history::{HistoryEntry, TransferStatus};
use fling_core::model::DeviceInfo;
use fling_core::sync::{SyncBlockReason, SyncPlan};
use fling_core::{ConnectionState, PendingUpload, SessionState, Settings, SyncStatus};
use serde::{Deserialize, Serialize};

/// Android network prerequisites. `prompted` is true when Fling opened a
/// system settings panel because the state was missing.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatus {
    pub wifi_enabled: bool,
    pub location_enabled: bool,
    pub hotspot_active: bool,
    pub prompted: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiDevice {
    pub id: String,
    pub alias: String,
    pub model: Option<String>,
    #[serde(rename = "type")]
    pub device_type: String,
    pub fingerprint: String,
    pub address: String,
    pub port: u16,
    pub fast: bool,
}

impl UiDevice {
    pub fn from_info(info: &DeviceInfo, addr: Option<SocketAddr>) -> Self {
        Self {
            id: info.fingerprint.clone(),
            alias: info.alias.clone(),
            model: info.device_model.clone(),
            device_type: info
                .device_type
                .clone()
                .unwrap_or_else(|| "desktop".to_string()),
            fingerprint: info.fingerprint.clone(),
            address: addr
                .map(|a| a.ip().to_string())
                .unwrap_or_else(|| "local".to_string()),
            port: info.port.unwrap_or(53317),
            fast: info.supports_fast_mode(),
        }
    }

    pub fn from_pending(pending: &PendingUpload) -> Self {
        Self::from_info(&pending.info, None)
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiConnection {
    pub stage: String,
    pub ssid: String,
    pub password: String,
    pub qr_payload: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub peers: usize,
    pub time_left_secs: u64,
}

impl UiConnection {
    pub fn idle() -> Self {
        Self {
            stage: "idle".into(),
            ssid: String::new(),
            password: String::new(),
            qr_payload: String::new(),
            note: None,
            peers: 0,
            time_left_secs: 0,
        }
    }

    pub fn from_state(state: &ConnectionState, note: Option<String>, time_left: u64) -> Self {
        let (stage, peers) = match state {
            ConnectionState::Idle => ("idle", 0),
            ConnectionState::StartingHotspot => ("starting-hotspot", 0),
            ConnectionState::WaitingForPeers => ("waiting", 0),
            ConnectionState::PeerJoined { peers } => ("peer-joined", *peers),
            ConnectionState::SameWifiFallback { .. } => ("same-wifi", 0),
            ConnectionState::Failed(_) => ("failed", 0),
        };
        Self {
            stage: stage.into(),
            ssid: String::new(),
            password: String::new(),
            qr_payload: String::new(),
            note,
            peers,
            time_left_secs: time_left,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiIncomingFile {
    /// Sender-assigned file id. Receive-progress events carry the same id, so
    /// the UI can only match progress rows when this is forwarded.
    pub id: String,
    pub name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiIncomingRequest {
    pub id: String,
    pub peer: UiDevice,
    pub files: Vec<UiIncomingFile>,
    pub expires_at: u64,
}

impl UiIncomingRequest {
    pub fn from_pending(pending: &PendingUpload) -> Self {
        let expires_at = std::time::SystemTime::now()
            .checked_add(
                pending
                    .expires_at
                    .saturating_duration_since(std::time::Instant::now()),
            )
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        Self {
            id: pending.id.clone(),
            peer: UiDevice::from_pending(pending),
            files: pending
                .files
                .iter()
                .map(|(id, file)| UiIncomingFile {
                    id: id.clone(),
                    name: file.file_name.clone(),
                    size: file.size,
                })
                .collect(),
            expires_at,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiHistoryEntry {
    pub id: String,
    pub direction: String,
    pub peer_alias: String,
    pub file_name: String,
    pub bytes: u64,
    pub status: String,
    pub timestamp: u64,
}

impl From<HistoryEntry> for UiHistoryEntry {
    fn from(entry: HistoryEntry) -> Self {
        Self {
            id: entry.id.to_string(),
            direction: match entry.direction {
                fling_core::history::TransferDirection::Sent => "send".into(),
                fling_core::history::TransferDirection::Received => "receive".into(),
            },
            peer_alias: entry.peer_alias,
            file_name: entry.file_name,
            bytes: entry.bytes,
            status: match entry.status {
                TransferStatus::Completed => "completed".into(),
                TransferStatus::Failed => "failed".into(),
                TransferStatus::Cancelled => "cancelled".into(),
            },
            timestamp: entry.created_unix * 1000,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiTransferFile {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub transferred: u64,
    pub status: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiTransfer {
    pub id: String,
    pub direction: String,
    pub peer: UiDevice,
    pub files: Vec<UiTransferFile>,
    pub status: String,
    pub bytes_per_second: u64,
    pub started_at: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSendResult {
    pub session_id: String,
    pub transfer: UiTransfer,
}

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum UiTransferEvent {
    State {
        session_id: String,
        peer: String,
        state: String,
        direction: String,
    },
    Progress {
        session_id: String,
        sent_bytes: u64,
        total_bytes: u64,
        speed_bps: u64,
        eta_secs: Option<u64>,
    },
    FileDone {
        session_id: String,
        file_name: String,
    },
    Done {
        session_id: String,
    },
    Failed {
        session_id: String,
        error: String,
    },
}

pub fn state_label(state: SessionState) -> &'static str {
    match state {
        SessionState::Queued => "queued",
        SessionState::WaitingAccept => "waiting",
        SessionState::Sending => "active",
        SessionState::Paused => "paused",
        SessionState::Resumed => "active",
        SessionState::Done => "done",
        SessionState::Failed => "failed",
        SessionState::Cancelled => "cancelled",
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiSyncPlan {
    pub folder: String,
    pub status: String,
    pub files_to_send: u64,
    pub bytes_to_send: u64,
    pub unchanged: u64,
    pub conflicts: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_reason: Option<String>,
}

impl From<SyncPlan> for UiSyncPlan {
    fn from(plan: SyncPlan) -> Self {
        let files_to_send = plan.files_to_send().count() as u64;
        let bytes_to_send = plan.bytes_to_send();
        let unchanged = plan
            .entries
            .iter()
            .filter(|entry| entry.action == fling_core::sync::SyncAction::Same)
            .count() as u64;
        Self {
            folder: plan.root.display().to_string(),
            status: match plan.status() {
                SyncStatus::UpToDate => "up-to-date",
                SyncStatus::Pending => "pending",
                SyncStatus::Blocked => "blocked",
            }
            .into(),
            files_to_send,
            bytes_to_send,
            unchanged,
            conflicts: plan.skipped_conflicts() as u64,
            blocked_reason: plan.blocked.map(|reason| match reason {
                SyncBlockReason::Metered => {
                    "This network looks metered. Allow sync in Settings to continue.".into()
                }
                SyncBlockReason::Unreadable(message) => message,
            }),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiBootstrap {
    pub device: UiDevice,
    pub settings: Settings,
    pub connection: UiConnection,
    pub history: Vec<UiHistoryEntry>,
    pub devices: Vec<UiDevice>,
}

pub fn now_millis() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use fling_core::sync::{ConflictPolicy, RemoteFile, SyncPlan};

    fn device() -> DeviceInfo {
        DeviceInfo {
            alias: "Pixel".into(),
            version: "2.2".into(),
            device_model: Some("Pixel 9".into()),
            device_type: Some("mobile".into()),
            fingerprint: "ab".repeat(32),
            port: Some(53317),
            protocol: None,
            download: None,
            announce: None,
            pin: None,
            fling: Some(Default::default()),
        }
    }

    #[test]
    fn device_dto_matches_ui_shape() {
        let dto = UiDevice::from_info(&device(), Some("192.168.1.5:53317".parse().unwrap()));
        assert_eq!(dto.id, dto.fingerprint);
        assert_eq!(dto.alias, "Pixel");
        assert_eq!(dto.device_type, "mobile");
        assert_eq!(dto.address, "192.168.1.5");
        assert!(dto.fast);
        let json = serde_json::to_value(&dto).unwrap();
        assert_eq!(json["type"], "mobile");
        assert!(json.get("device_type").is_none());
    }

    #[test]
    fn sync_plan_dto_exposes_counts() {
        let local = vec![RemoteFile {
            relative_path: "a.txt".into(),
            size: 10,
            modified_unix: 100,
        }];
        let plan = SyncPlan::build("/tmp/folder", &local, &[], ConflictPolicy::Skip);
        let dto = UiSyncPlan::from(plan);
        assert_eq!(dto.files_to_send, 1);
        assert_eq!(dto.bytes_to_send, 10);
        assert_eq!(dto.status, "pending");
        assert_eq!(dto.unchanged, 0);
        assert!(dto.blocked_reason.is_none());
    }

    #[test]
    fn incoming_request_keeps_sender_file_ids() {
        use fling_core::model::FileDto;
        let pending = PendingUpload {
            id: "req-1".into(),
            info: device(),
            files: std::collections::BTreeMap::from([(
                "file-7".to_string(),
                FileDto {
                    id: "file-7".into(),
                    file_name: "holiday.jpg".into(),
                    size: 42,
                    file_type: "image/jpeg".into(),
                    sha256: None,
                    preview: None,
                    metadata: None,
                },
            )]),
            expires_at: std::time::Instant::now(),
        };
        let dto = UiIncomingRequest::from_pending(&pending);
        assert_eq!(dto.files.len(), 1);
        // Progress events key on the sender's id, so it must survive the DTO.
        assert_eq!(dto.files[0].id, "file-7");
        assert_eq!(dto.files[0].name, "holiday.jpg");
    }

    #[test]
    fn connection_stage_names_match_the_ui_union() {
        let state = ConnectionState::PeerJoined { peers: 2 };
        let dto = UiConnection::from_state(&state, None, 42);
        assert_eq!(dto.stage, "peer-joined");
        assert_eq!(dto.peers, 2);
        assert_eq!(dto.time_left_secs, 42);
        let fallback = UiConnection::from_state(
            &ConnectionState::SameWifiFallback {
                reason: fling_core::connection::FallbackReason::TimedOut,
            },
            Some("note".into()),
            0,
        );
        assert_eq!(fallback.stage, "same-wifi");
        assert_eq!(fallback.note.as_deref(), Some("note"));
    }
}
