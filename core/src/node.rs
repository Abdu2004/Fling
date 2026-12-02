//! Shared node state: identity, config, receiving sessions, and the accept
//! decision flow for unknown devices.

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::{broadcast, oneshot};
use uuid::Uuid;

use crate::config::NodeConfig;
use crate::crypto::Identity;
use crate::error::{FlingError, Result};
use crate::model::{DeviceInfo, FlingCapabilities, Protocol, PROTOCOL_VERSION};

/// Events the UI layer subscribes to. Kept transport-agnostic so Tauri can
/// forward them to the frontend verbatim.
#[derive(Debug, Clone)]
pub enum NodeEvent {
    DeviceDiscovered {
        info: DeviceInfo,
        addr: std::net::SocketAddr,
    },
    UploadRequested(PendingUpload),
    /// A pending request became a live session. Lets the UI correlate the
    /// request it accepted with the session the receiver created.
    UploadAccepted {
        request_id: String,
        session_id: String,
    },
    UploadRejected {
        session_id: String,
        peer: String,
        reason: String,
    },
    FileProgress {
        session_id: String,
        file_id: String,
        received: u64,
        total: u64,
    },
    FileReceived {
        session_id: String,
        file_id: String,
        path: PathBuf,
    },
    /// A file failed verification or writing. The sender sees an error on its
    /// own connection; this event lets the receiver's UI show the same failure
    /// instead of staying at "active" forever.
    FileFailed {
        session_id: String,
        file_id: String,
        error: String,
    },
    SessionCancelled {
        session_id: String,
    },
    SessionFinished {
        session_id: String,
        received_by_peer: usize,
    },
}

/// Snapshot of a transfer waiting for the user to accept or decline.
#[derive(Debug, Clone)]
pub struct PendingUpload {
    pub id: String,
    pub info: DeviceInfo,
    pub files: BTreeMap<String, crate::model::FileDto>,
    pub expires_at: Instant,
}

impl PendingUpload {
    pub fn total_bytes(&self) -> u64 {
        self.files.values().map(|f| f.size).sum()
    }
}

struct PendingEntry {
    request: PendingUpload,
    responder: oneshot::Sender<bool>,
}

/// A per-file upload slot within a session.
#[derive(Debug)]
pub struct SessionFile {
    pub meta: crate::model::FileDto,
    pub token: String,
    pub completed: bool,
    pub path: Option<PathBuf>,
}

#[derive(Debug)]
pub struct Session {
    pub id: String,
    pub peer: DeviceInfo,
    /// Guarded so concurrent per-file uploads can mark completion safely.
    pub files: Mutex<HashMap<String, SessionFile>>,
    pub dir: PathBuf,
    /// Sync destination under `<data_dir>/sync`, when this is a sync session.
    pub sync_root: Option<String>,
    pub created: Instant,
    pub cancelled: AtomicBool,
}

pub struct Node {
    pub identity: Arc<Identity>,
    pub config: Arc<NodeConfig>,
    events: broadcast::Sender<NodeEvent>,
    pending: Mutex<HashMap<String, PendingEntry>>,
    sessions: Mutex<HashMap<String, Arc<Session>>>,
}

impl Node {
    pub fn new(config: NodeConfig) -> Result<Self> {
        if let Some(token) = &config.join_token {
            if token.len() < crate::qr::MIN_TOKEN_LEN {
                return Err(FlingError::BadRequest(format!(
                    "join token must be at least {} characters",
                    crate::qr::MIN_TOKEN_LEN
                )));
            }
        }
        std::fs::create_dir_all(&config.data_dir)?;
        std::fs::create_dir_all(&config.download_dir)?;
        std::fs::create_dir_all(&config.staging_dir)?;
        let identity = Identity::load_or_create(&config.data_dir, config.alias.clone())?;
        let (events, _) = broadcast::channel(256);
        Ok(Self {
            identity: Arc::new(identity),
            config: Arc::new(config),
            events,
            pending: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
        })
    }

    pub fn subscribe(&self) -> broadcast::Receiver<NodeEvent> {
        self.events.subscribe()
    }

    pub fn emit(&self, event: NodeEvent) {
        // No subscribers is fine; dropping the event is not an error.
        let _ = self.events.send(event);
    }

    pub fn fingerprint(&self) -> &str {
        self.identity.fingerprint()
    }

    /// Descriptor advertised to peers, including Fling's fast-mode capability.
    pub fn device_info(&self) -> DeviceInfo {
        DeviceInfo {
            alias: self.config.alias.clone(),
            version: PROTOCOL_VERSION.to_string(),
            device_model: self.config.device_model.clone(),
            device_type: Some(self.config.device_type.as_str().to_string()),
            fingerprint: self.fingerprint().to_string(),
            port: Some(self.config.port),
            protocol: Some(Protocol::Https),
            download: Some(false),
            announce: None,
            pin: None,
            fling: Some(FlingCapabilities::default()),
        }
    }

    pub fn pending_uploads(&self) -> Vec<PendingUpload> {
        let guard = self.pending.lock().unwrap();
        guard.values().map(|e| e.request.clone()).collect()
    }

    /// Deliver the user's accept/decline decision. Returns false if the request
    /// already expired or was answered.
    pub fn respond(&self, id: &str, accepted: bool) -> bool {
        let entry = self.pending.lock().unwrap().remove(id);
        match entry {
            Some(entry) => entry.responder.send(accepted).is_ok(),
            None => false,
        }
    }

    fn is_trusted(&self, fingerprint: &str) -> bool {
        self.config.auto_accept || self.config.trusted_devices.contains(fingerprint)
    }

    /// Register an incoming `prepare-upload`. Waits for a decision unless the
    /// peer is trusted. Returns the session on acceptance.
    pub(crate) async fn begin_session(
        &self,
        info: DeviceInfo,
        files: BTreeMap<String, crate::model::FileDto>,
    ) -> Result<Arc<Session>> {
        self.begin_session_with_sync(info, files, None).await
    }

    /// Begin a session that lands in `<data_dir>/sync/<sync_root>` instead of
    /// a per-session download folder. Used by folder sync.
    pub(crate) async fn begin_session_for_sync(
        &self,
        info: DeviceInfo,
        files: BTreeMap<String, crate::model::FileDto>,
        sync_root: String,
    ) -> Result<Arc<Session>> {
        let parts = crate::util::sanitize_relative_path(&sync_root)?;
        self.begin_session_with_sync(info, files, Some(parts.join("/")))
            .await
    }

    async fn begin_session_with_sync(
        &self,
        info: DeviceInfo,
        files: BTreeMap<String, crate::model::FileDto>,
        sync_root: Option<String>,
    ) -> Result<Arc<Session>> {
        {
            let sessions = self.sessions.lock().unwrap();
            if sessions.len() >= self.config.max_sessions {
                return Err(FlingError::Conflict("too many concurrent sessions".into()));
            }
        }

        let trusted = self.is_trusted(&info.fingerprint);
        let request = PendingUpload {
            id: Uuid::new_v4().to_string(),
            info: info.clone(),
            files: files.clone(),
            expires_at: Instant::now() + self.config.accept_timeout,
        };

        if !trusted {
            let (tx, rx) = oneshot::channel();
            self.pending.lock().unwrap().insert(
                request.id.clone(),
                PendingEntry {
                    request: request.clone(),
                    responder: tx,
                },
            );
            self.emit(NodeEvent::UploadRequested(request.clone()));

            let decision = tokio::time::timeout(self.config.accept_timeout, rx).await;
            self.pending.lock().unwrap().remove(&request.id);
            match decision {
                Ok(Ok(true)) => {}
                Ok(Ok(false)) => {
                    self.emit(NodeEvent::UploadRejected {
                        session_id: request.id.clone(),
                        peer: info.alias.clone(),
                        reason: "declined by user".into(),
                    });
                    return Err(FlingError::Forbidden("declined by user".into()));
                }
                _ => {
                    self.emit(NodeEvent::UploadRejected {
                        session_id: request.id.clone(),
                        peer: info.alias.clone(),
                        reason: "timed out waiting for user".into(),
                    });
                    return Err(FlingError::Forbidden("timed out waiting for user".into()));
                }
            }
        }

        let session_id = Uuid::new_v4().to_string();
        let dir: PathBuf = self.config.staging_dir.join(&session_id);
        std::fs::create_dir_all(&dir)?;

        let mut session_files = HashMap::new();
        for (file_id, meta) in &files {
            session_files.insert(
                file_id.clone(),
                SessionFile {
                    meta: meta.clone(),
                    token: Uuid::new_v4().to_string(),
                    completed: false,
                    path: None,
                },
            );
        }

        let session = Arc::new(Session {
            id: session_id.clone(),
            peer: info,
            files: Mutex::new(session_files),
            dir,
            sync_root,
            created: Instant::now(),
            cancelled: AtomicBool::new(false),
        });
        self.sessions
            .lock()
            .unwrap()
            .insert(session_id.clone(), session.clone());
        self.emit(NodeEvent::UploadAccepted {
            request_id: request.id,
            session_id,
        });
        Ok(session)
    }

    pub(crate) fn session(&self, id: &str) -> Option<Arc<Session>> {
        self.sessions.lock().unwrap().get(id).cloned()
    }

    pub(crate) fn finish_session(&self, id: &str, received: usize) {
        self.sessions.lock().unwrap().remove(id);
        self.emit(NodeEvent::SessionFinished {
            session_id: id.to_string(),
            received_by_peer: received,
        });
    }

    pub fn cancel_session(&self, id: &str) -> bool {
        if let Some(session) = self.session(id) {
            session.cancelled.store(true, Ordering::SeqCst);
            self.sessions.lock().unwrap().remove(id);
            self.emit(NodeEvent::SessionCancelled {
                session_id: id.to_string(),
            });
            true
        } else {
            false
        }
    }

    /// Drop sessions that have been idle far too long (spec leaves this to the
    /// receiver; stale slots would otherwise exhaust `max_sessions`).
    pub fn prune_stale_sessions(&self, max_age: Duration) -> usize {
        let mut guard = self.sessions.lock().unwrap();
        let stale: Vec<String> = guard
            .iter()
            .filter(|(_, s)| s.created.elapsed() > max_age)
            .map(|(id, _)| id.clone())
            .collect();
        for id in &stale {
            guard.remove(id);
        }
        stale.len()
    }

    pub fn active_sessions(&self) -> usize {
        self.sessions.lock().unwrap().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FileDto;

    fn test_node(dir: &std::path::Path) -> Node {
        let config = NodeConfig::default()
            .with_alias("Test Node")
            .with_dirs(dir)
            .with_port(0);
        Node::new(config).unwrap()
    }

    fn file(id: &str) -> FileDto {
        FileDto {
            id: id.into(),
            file_name: format!("{id}.txt"),
            size: 3,
            file_type: "text/plain".into(),
            sha256: None,
            preview: None,
            metadata: None,
        }
    }

    #[test]
    fn short_join_tokens_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let config = NodeConfig::default()
            .with_dirs(dir.path())
            .with_port(0)
            .with_join_token("too-short");
        assert!(Node::new(config).is_err());
    }

    #[test]
    fn device_info_advertises_fast_mode_and_protocol_version() {
        let dir = tempfile::tempdir().unwrap();
        let node = test_node(dir.path());
        let info = node.device_info();
        assert_eq!(info.version, PROTOCOL_VERSION);
        assert!(info.supports_fast_mode());
        assert_eq!(info.fingerprint, node.fingerprint());
        assert_eq!(info.device_type.as_deref(), Some("desktop"));
    }

    #[tokio::test]
    async fn unknown_device_emits_request_and_can_be_accepted() {
        let dir = tempfile::tempdir().unwrap();
        let node = Arc::new(test_node(dir.path()));
        let mut rx = node.subscribe();

        let info = DeviceInfo {
            alias: "Peer".into(),
            version: "2.0".into(),
            device_model: None,
            device_type: Some("mobile".into()),
            fingerprint: "peer-fp".into(),
            port: Some(1),
            protocol: None,
            download: None,
            announce: None,
            pin: None,
            fling: None,
        };
        let files = BTreeMap::from([("f1".to_string(), file("f1"))]);

        let node2 = node.clone();
        let handle = tokio::spawn(async move { node2.begin_session(info, files).await });

        let event = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("event timeout")
            .expect("channel closed");
        let request_id: String;
        match event {
            NodeEvent::UploadRequested(pending) => {
                assert_eq!(pending.files.len(), 1);
                assert_eq!(pending.total_bytes(), 3);
                request_id = pending.id.clone();
                assert!(node.respond(&pending.id, true));
            }
            other => panic!("unexpected event: {other:?}"),
        }

        let session = handle.await.unwrap().expect("session accepted");
        let accepted = tokio::time::timeout(Duration::from_secs(2), rx.recv())
            .await
            .expect("accepted event timeout")
            .expect("channel closed");
        match accepted {
            NodeEvent::UploadAccepted {
                request_id: accepted_request,
                session_id,
            } => {
                assert_eq!(accepted_request, request_id);
                assert_eq!(session_id, session.id);
            }
            other => panic!("unexpected event: {other:?}"),
        }
        let files = session.files.lock().unwrap();
        assert_eq!(files.len(), 1);
        // Tokens must be unguessable, not the file id.
        assert!(files["f1"].token.len() >= 32);
        assert_eq!(node.active_sessions(), 1);
    }

    #[tokio::test]
    async fn declining_returns_forbidden() {
        let dir = tempfile::tempdir().unwrap();
        let node = Arc::new(test_node(dir.path()));
        let mut rx = node.subscribe();
        let info = node.device_info();
        let node2 = node.clone();
        let handle = tokio::spawn(async move {
            node2
                .begin_session(info, BTreeMap::from([("f1".into(), file("f1"))]))
                .await
        });
        if let NodeEvent::UploadRequested(p) = rx.recv().await.unwrap() {
            node.respond(&p.id, false);
        }
        let err = handle.await.unwrap().unwrap_err();
        assert_eq!(err.status_code(), 403);
    }

    #[tokio::test]
    async fn trusted_device_skips_prompt() {
        let dir = tempfile::tempdir().unwrap();
        let mut config = NodeConfig::default()
            .with_alias("Trusting")
            .with_dirs(dir.path())
            .with_port(0);
        config.trusted_devices.insert("trusted-fp".into());
        let node = Node::new(config).unwrap();
        let mut info = node.device_info();
        info.fingerprint = "trusted-fp".into();
        let session = node
            .begin_session(info, BTreeMap::from([("f1".into(), file("f1"))]))
            .await
            .unwrap();
        assert_eq!(session.files.lock().unwrap().len(), 1);
    }
}
