//! Forwards core events to the webview and keeps history/connection state in
//! sync. Everything emitted here is JSON matching `apps/ui/src/types.ts`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use fling_core::history::{TransferDirection, TransferStatus};
use fling_core::{NodeEvent, TransferEvent};
use serde::Serialize;
use tauri::{AppHandle, Emitter};

use crate::dto::{state_label, UiHistoryEntry, UiIncomingRequest, UiTransferEvent};
use crate::state::{AppState, PeerRecord};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UiReceiveProgress {
    session_id: String,
    file_id: String,
    received: u64,
    total: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UiUploadAccepted {
    request_id: String,
    session_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UiReceiveSession {
    session_id: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct UiReceiveFailed {
    session_id: String,
    file_id: String,
    error: String,
}

pub fn spawn(app: AppHandle, state: Arc<AppState>) {
    spawn_discovery(app.clone(), state.clone());
    spawn_node_events(app.clone(), state.clone());
    spawn_transfer_events(app.clone(), state.clone());
    spawn_connection_ticker(app, state);
}

fn spawn_discovery(app: AppHandle, state: Arc<AppState>) {
    let Some(discovery) = state.discovery.clone() else {
        if let Some(error) = &state.discovery_error {
            let _ = app.emit("fling://error", error.clone());
        }
        return;
    };

    {
        let app = app.clone();
        let discovery = discovery.clone();
        let state = state.clone();
        tauri::async_runtime::spawn(async move {
            // Re-announce every 3s while running: a peer that opens later, or a
            // phone whose Wi-Fi stack dropped a packet, still finds us quickly.
            let mut ticker = tokio::time::interval(Duration::from_secs(3));
            loop {
                ticker.tick().await;
                if let Err(err) = discovery.announce(&state.node.device_info()).await {
                    tracing::debug!("discovery announce failed: {err}");
                }
                let _ = app.emit("fling://discovery", discovery.diagnostic());
            }
        });
    }

    tauri::async_runtime::spawn(async move {
        // When we last answered a given peer, so a peer that announces every 3s
        // does not get a unicast reply on every single packet.
        let mut last_reply: std::collections::HashMap<String, Instant> =
            std::collections::HashMap::new();
        loop {
            match discovery.recv().await {
                Ok((info, addr)) => {
                    // Self-filtering compares fingerprints: aliases are shared
                    // and IPs are reused, the certificate fingerprint is unique
                    // per install.
                    if info.fingerprint == state.node.fingerprint() {
                        continue;
                    }
                    let known = state.peers.lock().unwrap().contains_key(&info.fingerprint);
                    state.peers.lock().unwrap().insert(
                        info.fingerprint.clone(),
                        PeerRecord {
                            info: info.clone(),
                            addr,
                        },
                    );
                    if !known {
                        let _ = app.emit("fling://devices", state.device_list());
                    }
                    // Answer a fresh announcement with a unicast reply so the
                    // phone that opened second sees the one already open even
                    // if its own broadcast never got through.
                    let due = last_reply
                        .get(&info.fingerprint)
                        .is_none_or(|at| at.elapsed() > Duration::from_secs(2));
                    if info.announce == Some(true) && due {
                        last_reply.insert(info.fingerprint.clone(), Instant::now());
                        if let Err(err) = discovery.reply(&state.node.device_info(), addr).await {
                            tracing::debug!(%addr, "discovery reply failed: {err}");
                        }
                    }
                }
                Err(err) => {
                    tracing::debug!("discovery receive failed: {err}");
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        }
    });
}

fn spawn_node_events(app: AppHandle, state: Arc<AppState>) {
    let mut rx = state.node.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let event = match rx.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::warn!("node event stream lagged by {skipped}");
                    continue;
                }
                Err(_) => break,
            };
            match event {
                NodeEvent::DeviceDiscovered { info, addr } => {
                    if info.fingerprint == state.node.fingerprint() {
                        continue;
                    }
                    state
                        .peers
                        .lock()
                        .unwrap()
                        .insert(info.fingerprint.clone(), PeerRecord { info, addr });
                    let _ = app.emit("fling://devices", state.device_list());
                }
                NodeEvent::UploadRequested(pending) => {
                    state
                        .pending
                        .lock()
                        .unwrap()
                        .insert(pending.id.clone(), pending.clone());
                    let _ = app.emit(
                        "fling://incoming",
                        UiIncomingRequest::from_pending(&pending),
                    );
                }
                NodeEvent::UploadAccepted {
                    request_id,
                    session_id,
                } => {
                    let _ = app.emit(
                        "fling://incoming-accepted",
                        UiUploadAccepted {
                            request_id,
                            session_id,
                        },
                    );
                }
                NodeEvent::UploadRejected { peer, reason, .. } => {
                    let _ = app.emit(
                        "fling://error",
                        format!("{peer} could not send files: {reason}"),
                    );
                }
                NodeEvent::FileProgress {
                    session_id,
                    file_id,
                    received,
                    total,
                } => {
                    let _ = app.emit(
                        "fling://receive-progress",
                        UiReceiveProgress {
                            session_id,
                            file_id,
                            received,
                            total,
                        },
                    );
                }
                NodeEvent::FileReceived { file_id, path, .. } => {
                    // Make the new file visible to the gallery/media apps now,
                    // rather than after the next reboot or media rescan.
                    #[cfg(target_os = "android")]
                    if state.settings.lock().unwrap().save_to_gallery {
                        crate::android::scan_media_file(&app, &path);
                    }
                    #[cfg(not(target_os = "android"))]
                    let _ = &path;
                    let meta = state.inbound_meta.lock().unwrap().remove(&file_id);
                    if let Some(meta) = meta {
                        state.record_history(
                            TransferDirection::Received,
                            &meta.peer_alias,
                            &meta.peer_fingerprint,
                            &meta.file_name,
                            meta.size,
                            TransferStatus::Completed,
                        );
                        let _ = app.emit("fling://history", state.history_entries());
                    }
                }
                NodeEvent::FileFailed {
                    session_id,
                    file_id,
                    error,
                } => {
                    tracing::warn!(%session_id, %file_id, "{error}");
                    let _ = app.emit(
                        "fling://receive-failed",
                        UiReceiveFailed {
                            session_id,
                            file_id,
                            error,
                        },
                    );
                }
                NodeEvent::SessionFinished { session_id, .. } => {
                    let _ = app.emit(
                        "fling://receive-complete",
                        UiReceiveSession {
                            session_id: session_id.clone(),
                        },
                    );
                    let _ = app.emit("fling://history", state.history_entries());
                }
                NodeEvent::SessionCancelled { session_id } => {
                    let _ = app.emit(
                        "fling://receive-cancelled",
                        UiReceiveSession {
                            session_id: session_id.clone(),
                        },
                    );
                    let _ = app.emit(
                        "fling://error",
                        format!("Incoming session {session_id} was cancelled"),
                    );
                }
            }
        }
    });
}

fn spawn_transfer_events(app: AppHandle, state: Arc<AppState>) {
    let mut rx = state.orchestrator.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            let event = match rx.recv().await {
                Ok(event) => event,
                Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                    tracing::warn!("transfer event stream lagged by {skipped}");
                    continue;
                }
                Err(_) => break,
            };
            match event {
                TransferEvent::StateChanged {
                    session_id,
                    peer,
                    state: session_state,
                } => {
                    let _ = app.emit(
                        "fling://transfer-event",
                        UiTransferEvent::State {
                            session_id,
                            peer,
                            state: state_label(session_state).to_string(),
                            direction: "send".into(),
                        },
                    );
                }
                TransferEvent::Progress {
                    session_id,
                    sent_bytes,
                    total_bytes,
                    speed_bps,
                    eta_secs,
                } => {
                    let _ = app.emit(
                        "fling://transfer-event",
                        UiTransferEvent::Progress {
                            session_id,
                            sent_bytes,
                            total_bytes,
                            speed_bps,
                            eta_secs,
                        },
                    );
                }
                TransferEvent::FileDone {
                    session_id,
                    file_name,
                } => {
                    crate::commands::record_outgoing(&state, &session_id, &file_name);
                    let _ = app.emit(
                        "fling://transfer-event",
                        UiTransferEvent::FileDone {
                            session_id: session_id.clone(),
                            file_name,
                        },
                    );
                    let _ = app.emit("fling://history", state.history_entries());
                }
                TransferEvent::SessionDone { session_id, .. } => {
                    state.outbound.lock().unwrap().remove(&session_id);
                    leave_hotspot_if_joined(&state);
                    let _ = app.emit(
                        "fling://transfer-event",
                        UiTransferEvent::Done {
                            session_id: session_id.clone(),
                        },
                    );
                    let _ = app.emit("fling://history", state.history_entries());
                }
                TransferEvent::SessionFailed { session_id, error } => {
                    state.outbound.lock().unwrap().remove(&session_id);
                    leave_hotspot_if_joined(&state);
                    let _ = app.emit(
                        "fling://transfer-event",
                        UiTransferEvent::Failed { session_id, error },
                    );
                }
            }
        }
    });
}

fn spawn_connection_ticker(app: AppHandle, state: Arc<AppState>) {
    tauri::async_runtime::spawn(async move {
        let mut ticker = tokio::time::interval(Duration::from_secs(1));
        loop {
            ticker.tick().await;
            if state.receiving.lock().unwrap().is_none() {
                continue;
            }
            let active = state.node.active_sessions();
            {
                let mut flow = state.connection.lock().unwrap();
                let stage = flow.stage();
                if active > 0 && stage != fling_core::ConnectionStage::PeerJoined {
                    let _ = flow.peer_joined();
                } else if active == 0 && stage == fling_core::ConnectionStage::PeerJoined {
                    let _ = flow.peer_left(Instant::now());
                }
            }
            let _ = app.emit("fling://connection", state.connection_dto());
        }
    });
}

/// Release a hotspot join once the transfer is over, so the phone returns to
/// its normal (possibly mobile-data) network instead of a dead access point.
fn leave_hotspot_if_joined(state: &AppState) {
    if state.joined_hotspot.lock().unwrap().is_none() {
        return;
    }
    #[cfg(target_os = "android")]
    crate::android::leave_hotspot();
    state.joined_hotspot.lock().unwrap().take();
}

/// Kept so the adapter contract is explicit in one place.
pub fn _history_payload(entries: Vec<UiHistoryEntry>) -> Vec<UiHistoryEntry> {
    entries
}
