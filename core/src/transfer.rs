//! Fast-mode sender: parallel chunk streams, resume, pause/cancel, and a
//! multi-recipient orchestrator with independent per-session progress.
//!
//! Standard LocalSend peers fall back to the spec's single-body `upload` path.

use std::collections::{HashMap, VecDeque};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::chunk::{chunk_count, ChunkBitmap, DEFAULT_CHUNK_SIZE, MAX_CHUNK_SIZE, MIN_CHUNK_SIZE};
use crate::client::{ExtFile, ExtStatus, PeerClient};
use crate::crypto::sha256_hex;
use crate::error::{FlingError, Result};
use crate::model::{DeviceInfo, FileDto, Protocol};
use crate::node::Node;

/// Per-session state machine states (brief §Stage 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Queued,
    WaitingAccept,
    Sending,
    Paused,
    Resumed,
    Done,
    Failed,
    Cancelled,
}

impl SessionState {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Done | Self::Failed | Self::Cancelled)
    }

    /// Whether a transition is legal. Anything not listed is rejected so a
    /// late event cannot resurrect a finished session.
    pub fn can_transition(self, next: Self) -> bool {
        use SessionState::*;
        matches!(
            (self, next),
            (Queued, WaitingAccept | Sending | Failed | Cancelled)
                | (WaitingAccept, Sending | Failed | Cancelled)
                | (Sending, Paused | Done | Failed | Cancelled)
                | (Paused, Resumed | Cancelled | Failed)
                | (Resumed, Sending | Paused | Done | Failed | Cancelled)
        )
    }
}

/// A file to send. `name` may contain `/` for folder transfers.
#[derive(Debug, Clone)]
pub struct SendFile {
    pub path: PathBuf,
    pub name: String,
}

impl SendFile {
    pub fn new(path: impl Into<PathBuf>) -> Result<Self> {
        let path = path.into();
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| FlingError::BadRequest("file has no usable name".into()))?
            .to_string();
        Ok(Self { path, name })
    }
}

#[derive(Debug, Clone)]
pub struct SendOptions {
    pub parallelism: usize,
    pub chunk_size: u64,
    /// QR join token for receivers that require one.
    pub join_token: Option<String>,
    /// Sync destination on the receiver, for folder sync sessions.
    pub sync_root: Option<String>,
}

impl Default for SendOptions {
    fn default() -> Self {
        Self {
            parallelism: 4,
            chunk_size: DEFAULT_CHUNK_SIZE,
            join_token: None,
            sync_root: None,
        }
    }
}

impl SendOptions {
    fn validated(&self) -> Result<Self> {
        let parallelism = self.parallelism.clamp(1, 16);
        let chunk_size = self.chunk_size.clamp(MIN_CHUNK_SIZE, MAX_CHUNK_SIZE);
        Ok(Self {
            parallelism,
            chunk_size,
            join_token: self.join_token.clone(),
            sync_root: self.sync_root.clone(),
        })
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TransferEvent {
    StateChanged {
        session_id: String,
        peer: String,
        state: SessionState,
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
    SessionDone {
        session_id: String,
        duration_ms: u64,
        avg_bps: u64,
    },
    SessionFailed {
        session_id: String,
        error: String,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionSnapshot {
    pub id: String,
    pub peer: String,
    pub state: SessionState,
    pub sent_bytes: u64,
    pub total_bytes: u64,
    pub speed_bps: u64,
    pub eta_secs: Option<u64>,
    pub files_total: usize,
}

struct Stats {
    total: u64,
    sent: AtomicU64,
    started: Instant,
}

pub struct SessionControl {
    pub id: String,
    pub peer: DeviceInfo,
    pub addr: SocketAddr,
    pub state: Mutex<SessionState>,
    pause: AtomicBool,
    cancel: AtomicBool,
    stats: Stats,
    files_total: usize,
}

impl SessionControl {
    fn new(id: String, peer: DeviceInfo, addr: SocketAddr, total: u64, files_total: usize) -> Self {
        Self {
            id,
            peer,
            addr,
            state: Mutex::new(SessionState::Queued),
            pause: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            stats: Stats {
                total,
                sent: AtomicU64::new(0),
                started: Instant::now(),
            },
            files_total,
        }
    }

    pub fn state(&self) -> SessionState {
        *self.state.lock().unwrap()
    }

    /// Attempt a transition; returns false when it is not legal.
    fn transition(&self, next: SessionState) -> bool {
        let mut guard = self.state.lock().unwrap();
        if guard.can_transition(next) {
            *guard = next;
            true
        } else {
            false
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self) -> SessionSnapshot {
        let sent = self.stats.sent.load(Ordering::Relaxed);
        let elapsed = self.stats.started.elapsed().as_secs_f64().max(0.001);
        let speed = (sent as f64 / elapsed) as u64;
        let eta = if speed > 0 && sent < self.stats.total {
            Some((self.stats.total - sent) / speed)
        } else {
            None
        };
        SessionSnapshot {
            id: self.id.clone(),
            peer: self.peer.alias.clone(),
            state: self.state(),
            sent_bytes: sent,
            total_bytes: self.stats.total,
            speed_bps: speed,
            eta_secs: eta,
            files_total: self.files_total,
        }
    }
}

/// One orchestrator owns N independent sending sessions.
pub struct Orchestrator {
    node: Arc<Node>,
    sessions: Mutex<HashMap<String, Arc<SessionControl>>>,
    events: broadcast::Sender<TransferEvent>,
}

impl Orchestrator {
    pub fn new(node: Arc<Node>) -> Self {
        let (events, _) = broadcast::channel(512);
        Self {
            node,
            sessions: Mutex::new(HashMap::new()),
            events,
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TransferEvent> {
        self.events.subscribe()
    }

    pub fn sessions(&self) -> Vec<SessionSnapshot> {
        let mut out: Vec<_> = self
            .sessions
            .lock()
            .unwrap()
            .values()
            .map(|s| s.snapshot())
            .collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn session(&self, id: &str) -> Option<Arc<SessionControl>> {
        self.sessions.lock().unwrap().get(id).cloned()
    }

    /// Start sending to one peer. Returns immediately; the session runs in the
    /// background so callers can add another recipient mid-transfer.
    pub fn send(
        &self,
        peer: DeviceInfo,
        addr: SocketAddr,
        files: Vec<SendFile>,
        opts: SendOptions,
    ) -> Result<String> {
        self.send_with_join_token(peer, addr, files, opts, None)
    }

    /// Like [`Orchestrator::send`], but carries the receiver's QR join token.
    /// Receivers that enabled a token reject uploads without it.
    pub fn send_with_join_token(
        &self,
        peer: DeviceInfo,
        addr: SocketAddr,
        files: Vec<SendFile>,
        opts: SendOptions,
        join_token: Option<String>,
    ) -> Result<String> {
        if files.is_empty() {
            return Err(FlingError::BadRequest("no files to send".into()));
        }
        let opts = SendOptions {
            join_token,
            ..opts.validated()?
        };
        let total = files
            .iter()
            .map(|f| std::fs::metadata(&f.path).map(|m| m.len()).unwrap_or(0))
            .sum();
        let id = Uuid::new_v4().to_string();
        let control = Arc::new(SessionControl::new(
            id.clone(),
            peer.clone(),
            addr,
            total,
            files.len(),
        ));
        self.sessions
            .lock()
            .unwrap()
            .insert(id.clone(), control.clone());

        let events = self.events.clone();
        let node = self.node.clone();
        tokio::spawn(async move {
            let result = run_session(
                &node,
                control.clone(),
                peer,
                addr,
                files,
                opts,
                events.clone(),
            )
            .await;
            match result {
                Ok(()) => {
                    if control.transition(SessionState::Done) {
                        let elapsed = control.stats.started.elapsed();
                        let avg = (control.stats.sent.load(Ordering::Relaxed) as f64
                            / elapsed.as_secs_f64().max(0.001))
                            as u64;
                        let _ = events.send(TransferEvent::SessionDone {
                            session_id: control.id.clone(),
                            duration_ms: elapsed.as_millis() as u64,
                            avg_bps: avg,
                        });
                    }
                }
                Err(e) if control.is_cancelled() => {
                    tracing::debug!("session {} cancelled: {e}", control.id);
                    control.transition(SessionState::Cancelled);
                }
                Err(e) => {
                    control.transition(SessionState::Failed);
                    let _ = events.send(TransferEvent::SessionFailed {
                        session_id: control.id.clone(),
                        error: e.to_string(),
                    });
                }
            }
            let _ = events.send(TransferEvent::StateChanged {
                session_id: control.id.clone(),
                peer: control.peer.alias.clone(),
                state: control.state(),
            });
        });
        Ok(id)
    }

    pub fn pause(&self, id: &str) -> bool {
        let Some(session) = self.session(id) else {
            return false;
        };
        if !session.transition(SessionState::Paused) {
            return false;
        }
        session.pause.store(true, Ordering::SeqCst);
        let _ = self.events.send(TransferEvent::StateChanged {
            session_id: id.to_string(),
            peer: session.peer.alias.clone(),
            state: SessionState::Paused,
        });
        true
    }

    pub fn resume(&self, id: &str) -> bool {
        let Some(session) = self.session(id) else {
            return false;
        };
        if session.state() != SessionState::Paused {
            return false;
        }
        session.transition(SessionState::Resumed);
        session.pause.store(false, Ordering::SeqCst);
        let _ = self.events.send(TransferEvent::StateChanged {
            session_id: id.to_string(),
            peer: session.peer.alias.clone(),
            state: SessionState::Resumed,
        });
        true
    }

    pub async fn cancel(&self, id: &str) -> bool {
        let Some(session) = self.session(id) else {
            return false;
        };
        session.cancel.store(true, Ordering::SeqCst);
        session.pause.store(false, Ordering::SeqCst);
        session.transition(SessionState::Cancelled);
        let client = PeerClient::new(
            session.addr.ip().to_string(),
            session.peer.port.unwrap_or(session.addr.port()),
            session.peer.protocol.unwrap_or(Protocol::Https),
        )
        .map(|c| c.with_pinned_fingerprint(session.peer.fingerprint.clone()));
        if let Ok(client) = client {
            let _ = client.ext_cancel(&session.id).await;
        }
        let _ = self.events.send(TransferEvent::StateChanged {
            session_id: id.to_string(),
            peer: session.peer.alias.clone(),
            state: SessionState::Cancelled,
        });
        true
    }

    /// Wait until a session reaches a terminal state (or timeout).
    pub async fn wait(&self, id: &str, timeout: Duration) -> Option<SessionState> {
        let deadline = Instant::now() + timeout;
        loop {
            let session = self.session(id)?;
            let state = session.state();
            if state.is_terminal() {
                return Some(state);
            }
            if Instant::now() >= deadline {
                return Some(state);
            }
            tokio::time::sleep(Duration::from_millis(15)).await;
        }
    }
}

async fn run_session(
    node: &Arc<Node>,
    control: Arc<SessionControl>,
    peer: DeviceInfo,
    addr: SocketAddr,
    files: Vec<SendFile>,
    opts: SendOptions,
    events: broadcast::Sender<TransferEvent>,
) -> Result<()> {
    control.transition(SessionState::WaitingAccept);
    control
        .transition(SessionState::Sending)
        .then_some(())
        .ok_or_else(|| FlingError::Protocol("invalid session start".into()))?;

    let client =
        PeerClient::from_device(&peer, addr)?.with_pinned_fingerprint(peer.fingerprint.clone());
    let client = match opts.join_token.clone() {
        Some(token) => client.with_join_token(token),
        None => client,
    };

    let emitter = ProgressEmitter::start(control.clone(), events.clone());
    let result = if peer.supports_fast_mode() {
        fast_send(node, &control, &client, &files, &opts).await
    } else {
        standard_send(&control, &client, &files).await
    };
    emitter.stop();
    result
}

struct ProgressEmitter {
    stop: Arc<AtomicBool>,
    handle: tokio::task::JoinHandle<()>,
}

impl ProgressEmitter {
    fn start(control: Arc<SessionControl>, events: broadcast::Sender<TransferEvent>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let handle = tokio::spawn(async move {
            let mut last_sent = 0u64;
            let mut last_at = Instant::now();
            while !flag.load(Ordering::Relaxed) {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let sent = control.stats.sent.load(Ordering::Relaxed);
                let now = Instant::now();
                let dt = now.duration_since(last_at).as_secs_f64().max(0.001);
                let instantaneous = (sent.saturating_sub(last_sent) as f64 / dt) as u64;
                last_sent = sent;
                last_at = now;
                let remaining = control.stats.total.saturating_sub(sent);
                let eta = remaining.checked_div(instantaneous);
                let _ = events.send(TransferEvent::Progress {
                    session_id: control.id.clone(),
                    sent_bytes: sent,
                    total_bytes: control.stats.total,
                    speed_bps: instantaneous,
                    eta_secs: eta,
                });
                if control.stats.total > 0 && sent >= control.stats.total {
                    break;
                }
            }
        });
        Self { stop, handle }
    }

    fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
        self.handle.abort();
    }
}

/// Sender-side resume record: which peer session and file tokens may still be
/// valid. Persisted with 0600 permissions because tokens authorise uploads.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct OutgoingFile {
    path: String,
    name: String,
    id: String,
    token: String,
    size: u64,
    sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct OutgoingManifest {
    session_id: String,
    chunk_size: u64,
    peer_fingerprint: String,
    files: Vec<OutgoingFile>,
}

impl OutgoingManifest {
    fn dir(node: &Node) -> PathBuf {
        node.config.data_dir.join("outgoing")
    }

    /// Stable key for "these exact files to this exact peer".
    fn key(peer: &DeviceInfo, plans: &[OutgoingFile]) -> String {
        use sha2::Digest;
        let mut h = sha2::Sha256::new();
        h.update(peer.fingerprint.as_bytes());
        for p in plans {
            h.update(p.path.as_bytes());
            h.update(p.size.to_le_bytes());
            h.update(p.sha256.as_bytes());
        }
        hex::encode(h.finalize())
    }

    fn path(node: &Node, key: &str) -> PathBuf {
        Self::dir(node).join(format!("{key}.json"))
    }

    fn load(node: &Node, key: &str) -> Option<Self> {
        let raw = std::fs::read(Self::path(node, key)).ok()?;
        serde_json::from_slice(&raw).ok()
    }

    fn save(&self, node: &Node, key: &str) -> Result<()> {
        let dir = Self::dir(node);
        std::fs::create_dir_all(&dir)?;
        let path = Self::path(node, key);
        let tmp = dir.join(format!("{key}.json.tmp"));
        let mut data = serde_json::to_vec_pretty(self)?;
        data.push(b'\n');
        #[cfg(unix)]
        {
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut f = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .mode(0o600)
                .open(&tmp)?;
            f.write_all(&data)?;
            f.sync_all()?;
        }
        #[cfg(not(unix))]
        std::fs::write(&tmp, &data)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    fn remove(node: &Node, key: &str) {
        let _ = std::fs::remove_file(Self::path(node, key));
    }
}

async fn fast_send(
    node: &Arc<Node>,
    control: &Arc<SessionControl>,
    client: &PeerClient,
    files: &[SendFile],
    opts: &SendOptions,
) -> Result<()> {
    // Hash every file first: the receiver validates it at finalize.
    let mut plans = Vec::with_capacity(files.len());
    for file in files {
        let path = file.path.clone();
        let digest = tokio::task::spawn_blocking(move || hash_file_blocking(&path))
            .await
            .map_err(|e| FlingError::Io(std::io::Error::other(e.to_string())))??;
        let size = std::fs::metadata(&file.path)?.len();
        plans.push(OutgoingFile {
            path: file.path.to_string_lossy().into_owned(),
            name: file.name.clone(),
            id: Uuid::new_v4().to_string(),
            token: String::new(),
            size,
            sha256: digest,
        });
    }

    let key = OutgoingManifest::key(&control.peer, &plans);
    let mut session_id: Option<String> = None;
    let mut chunk_size = opts.chunk_size;
    let mut resumed = false;

    // Try to continue a previous session (killed connection or app restart).
    if let Some(prev) = OutgoingManifest::load(node, &key) {
        if prev.files.len() == plans.len() && !plans.is_empty() {
            for (plan, old) in plans.iter_mut().zip(&prev.files) {
                plan.id = old.id.clone();
                plan.token = old.token.clone();
            }
            match client
                .ext_status(&prev.session_id, &plans[0].id, &plans[0].token)
                .await
            {
                Ok(status) => {
                    chunk_size = status.chunk_size;
                    session_id = Some(prev.session_id.clone());
                    resumed = true;
                    tracing::info!(
                        session = %prev.session_id,
                        "resuming transfer from persisted manifest"
                    );
                }
                Err(FlingError::Forbidden(_)) => {
                    OutgoingManifest::remove(node, &key);
                }
                Err(e) => return Err(e),
            }
        }
    }

    if session_id.is_none() {
        let ext_files: Vec<ExtFile> = plans
            .iter()
            .map(|p| ExtFile {
                id: p.id.clone(),
                file_name: p.name.clone(),
                size: p.size,
                sha256: Some(p.sha256.clone()),
            })
            .collect();
        let handshake = client
            .ext_handshake(
                &control.peer,
                ext_files,
                opts.chunk_size,
                opts.sync_root.as_deref(),
            )
            .await?;
        chunk_size = handshake.chunk_size;
        for plan in &mut plans {
            plan.token = handshake
                .files
                .get(&plan.id)
                .ok_or_else(|| FlingError::Protocol("receiver skipped a file".into()))?
                .clone();
        }
        session_id = Some(handshake.session_id.clone());
        OutgoingManifest {
            session_id: handshake.session_id,
            chunk_size,
            peer_fingerprint: control.peer.fingerprint.clone(),
            files: plans.clone(),
        }
        .save(node, &key)?;
    }

    let session_id = session_id.expect("session established above");
    for plan in &plans {
        if control.is_cancelled() {
            let _ = client.ext_cancel(&session_id).await;
            return Err(FlingError::Network("cancelled".into()));
        }
        send_one_fast(
            control,
            client,
            &session_id,
            plan,
            chunk_size,
            opts.parallelism,
            resumed,
        )
        .await?;
    }
    OutgoingManifest::remove(node, &key);
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn send_one_fast(
    control: &Arc<SessionControl>,
    client: &PeerClient,
    session_id: &str,
    plan: &OutgoingFile,
    chunk_size: u64,
    parallelism: usize,
    resume: bool,
) -> Result<()> {
    let token = &plan.token;
    let dto = plan;
    let path = Path::new(&plan.path);
    let count = chunk_count(dto.size, chunk_size);
    // A fresh session always starts empty; only ask when resuming. This removes
    // one round trip per file for the common many-small-files case.
    let status = if resume {
        client.ext_status(session_id, &dto.id, token).await?
    } else {
        ExtStatus {
            chunk_size,
            chunks: ChunkBitmap::new(count).to_hex(),
            completed: false,
            size: dto.size,
        }
    };
    if status.completed {
        return Ok(());
    }
    let bitmap = ChunkBitmap::from_hex(&status.chunks, count)?;
    let missing = bitmap.missing(count);
    if missing.is_empty() {
        // All chunks exist but finalize never ran (e.g. crash mid-finalize).
        client.ext_finalize(session_id, &dto.id, token).await?;
        return Ok(());
    }

    let queue = Arc::new(Mutex::new(VecDeque::from(missing)));
    let done = Arc::new(AtomicU64::new(bitmap.completed(count)));
    let mut tasks = Vec::new();

    for _ in 0..parallelism {
        let queue = queue.clone();
        let done = done.clone();
        let control = control.clone();
        let client = client.clone();
        let path = path.to_path_buf();
        let dto = dto.clone();
        let session_id = session_id.to_string();
        let token = token.to_string();
        tasks.push(tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncSeekExt};
            let mut file = tokio::fs::File::open(&path).await?;
            loop {
                if control.is_cancelled() {
                    return Err(FlingError::Network("cancelled".into()));
                }
                if control.pause.load(Ordering::SeqCst) {
                    tokio::time::sleep(Duration::from_millis(25)).await;
                    continue;
                }
                let next = queue.lock().unwrap().pop_front();
                let Some(index) = next else { break };
                let start = index * chunk_size;
                let len = (dto.size - start).min(chunk_size) as usize;
                let mut buf = vec![0u8; len];
                file.seek(std::io::SeekFrom::Start(start)).await?;
                file.read_exact(&mut buf).await?;
                client
                    .ext_chunk(&session_id, &dto.id, &token, index, buf)
                    .await?;
                control.stats.sent.fetch_add(len as u64, Ordering::Relaxed);
                done.fetch_add(1, Ordering::Relaxed);
            }
            Ok::<(), FlingError>(())
        }));
    }

    for task in tasks {
        task.await
            .map_err(|e| FlingError::Protocol(format!("worker panicked: {e}")))??;
    }
    if control.is_cancelled() {
        let _ = client.ext_cancel(session_id).await;
        return Err(FlingError::Network("cancelled".into()));
    }
    client.ext_finalize(session_id, &dto.id, token).await?;
    Ok(())
}

/// Fallback for reference LocalSend peers: one body per file, no resume.
async fn standard_send(
    control: &Arc<SessionControl>,
    client: &PeerClient,
    files: &[SendFile],
) -> Result<()> {
    for file in files {
        if control.is_cancelled() {
            return Err(FlingError::Network("cancelled".into()));
        }
        while control.pause.load(Ordering::SeqCst) {
            tokio::time::sleep(Duration::from_millis(50)).await;
            if control.is_cancelled() {
                return Err(FlingError::Network("cancelled".into()));
            }
        }
        let data = std::fs::read(&file.path)?;
        let len = data.len() as u64;
        let dto = FileDto {
            id: Uuid::new_v4().to_string(),
            file_name: file.name.replace('/', "_"),
            size: len,
            file_type: "application/octet-stream".into(),
            sha256: Some(sha256_hex(&data)),
            preview: None,
            metadata: None,
        };
        let prepared = client
            .prepare_upload(control.peer.clone(), vec![dto.clone()])
            .await?;
        let token = prepared
            .files
            .get(&dto.id)
            .ok_or_else(|| FlingError::Protocol("receiver skipped a file".into()))?
            .clone();
        client
            .upload(&prepared.session_id, &dto.id, &token, data)
            .await?;
        control.stats.sent.fetch_add(len, Ordering::Relaxed);
    }
    Ok(())
}

fn hash_file_blocking(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut hasher = sha2::Sha256::new();
    use sha2::Digest;
    let _ = &mut hasher;
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Recursively collect a folder, preserving relative structure in `name`.
pub fn collect_folder(root: &Path) -> Result<Vec<SendFile>> {
    fn walk(dir: &Path, root: &Path, depth: usize, out: &mut Vec<SendFile>) -> Result<()> {
        if depth > 32 {
            return Err(FlingError::BadRequest("folder nesting too deep".into()));
        }
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let path = entry.path();
            let file_type = entry.file_type()?;
            if file_type.is_symlink() {
                continue; // never follow links out of the chosen tree
            }
            if file_type.is_dir() {
                walk(&path, root, depth + 1, out)?;
            } else if file_type.is_file() {
                let rel = path
                    .strip_prefix(root)
                    .map_err(|_| FlingError::BadRequest("path escaped root".into()))?;
                let name = rel
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/");
                out.push(SendFile {
                    path: path.clone(),
                    name,
                });
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    if !root.is_dir() {
        return Err(FlingError::BadRequest("not a folder".into()));
    }
    walk(root, root, 0, &mut out)?;
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_machine_rejects_illegal_transitions() {
        use SessionState::*;
        assert!(Queued.can_transition(WaitingAccept));
        assert!(Sending.can_transition(Paused));
        assert!(Paused.can_transition(Resumed));
        assert!(Resumed.can_transition(Sending));
        assert!(!Done.can_transition(Sending));
        assert!(!Queued.can_transition(Done));
        assert!(!Cancelled.can_transition(Paused));
        assert!(!WaitingAccept.can_transition(Paused));
    }

    #[test]
    fn options_are_clamped_to_safe_bounds() {
        let o = SendOptions {
            parallelism: 0,
            chunk_size: 1,
            ..Default::default()
        }
        .validated()
        .unwrap();
        assert_eq!(o.parallelism, 1);
        assert_eq!(o.chunk_size, MIN_CHUNK_SIZE);
        let o = SendOptions {
            parallelism: 999,
            chunk_size: u64::MAX,
            ..Default::default()
        }
        .validated()
        .unwrap();
        assert_eq!(o.parallelism, 16);
        assert_eq!(o.chunk_size, MAX_CHUNK_SIZE);
    }

    #[test]
    fn collect_folder_preserves_structure() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("a/b")).unwrap();
        std::fs::write(dir.path().join("top.txt"), b"1").unwrap();
        std::fs::write(dir.path().join("a/b/deep.bin"), b"2").unwrap();
        let files = collect_folder(dir.path()).unwrap();
        let names: Vec<_> = files.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, vec!["a/b/deep.bin", "top.txt"]);
    }

    #[test]
    fn send_file_rejects_paths_without_names() {
        assert!(SendFile::new("/").is_err());
    }
}
