//! Fling fast-mode extension channel.
//!
//! Only used when both peers advertise Fling capabilities. Standard LocalSend
//! peers keep using `/api/localsend/v2/upload`. This channel adds parallel
//! chunk streams, per-chunk durability, and resume:
//!
//! ```text
//! POST /api/fling/v1/handshake   metadata -> session + per-file tokens
//! GET  /api/fling/v1/status      which chunks already exist (resume)
//! POST /api/fling/v1/chunk       one chunk at ?index=N (parallel-safe)
//! POST /api/fling/v1/finalize    verify hash, move into place
//! POST /api/fling/v1/cancel      abandon session
//! ```
//!
//! All progress is persisted in `<session>/manifest.json`, so a receiver that
//! restarts can still answer `status` and accept the remaining chunks.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::sync::Mutex as AsyncMutex;
use tracing::{debug, info, warn};

use crate::chunk::{
    chunk_count, chunk_range, ManifestFile, ResumeManifest, DEFAULT_CHUNK_SIZE, MAX_CHUNK_SIZE,
    MIN_CHUNK_SIZE,
};
use crate::error::{FlingError, Result};
use crate::model::{DeviceInfo, FileDto};
use crate::node::{Node, NodeEvent};
use crate::server::ApiError;
use crate::util::{sanitize_relative_path, unique_path};

pub const EXT_PREFIX: &str = "/api/fling/v1";

struct CacheEntry {
    manifest: ResumeManifest,
    last_save: Instant,
}

/// Load-once manifests. Chunks update memory and only persist every
/// `FLUSH_INTERVAL`, so a session with 1000 files does not fsync 1000 times.
#[derive(Clone)]
struct ExtState {
    node: Arc<Node>,
    /// Open part-file handles, keyed by "session/file".
    file_locks: Arc<Mutex<HashMap<String, Arc<AsyncMutex<tokio::fs::File>>>>>,
    cache: Arc<Mutex<HashMap<String, CacheEntry>>>,
}

const FLUSH_INTERVAL: Duration = Duration::from_millis(250);

pub fn router(node: Arc<Node>) -> Router {
    let guard_node = node.clone();
    let state = ExtState {
        node,
        file_locks: Arc::new(Mutex::new(HashMap::new())),
        cache: Arc::new(Mutex::new(HashMap::new())),
    };
    Router::new()
        .route(&format!("{EXT_PREFIX}/handshake"), post(handshake))
        .route(&format!("{EXT_PREFIX}/status"), get(status))
        .route(
            &format!("{EXT_PREFIX}/chunk"),
            post(chunk).layer(DefaultBodyLimit::disable()),
        )
        .route(&format!("{EXT_PREFIX}/finalize"), post(finalize))
        .route(&format!("{EXT_PREFIX}/index"), post(index))
        .route(&format!("{EXT_PREFIX}/cancel"), post(cancel))
        .layer(axum::middleware::from_fn_with_state(
            guard_node,
            crate::server::require_join_token,
        ))
        .with_state(state)
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HandshakeRequest {
    info: DeviceInfo,
    #[serde(default)]
    chunk_size: Option<u64>,
    #[serde(default)]
    sync_root: Option<String>,
    files: Vec<HandshakeFile>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HandshakeFile {
    id: String,
    file_name: String,
    size: u64,
    #[serde(default)]
    sha256: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct HandshakeResponse {
    session_id: String,
    chunk_size: u64,
    files: BTreeMap<String, String>,
}

async fn handshake(
    State(state): State<ExtState>,
    Json(req): Json<HandshakeRequest>,
) -> std::result::Result<Response, ApiError> {
    if req.files.is_empty() {
        return Err(FlingError::BadRequest("no files in handshake".into()).into());
    }
    if req.files.len() > 100_000 {
        return Err(FlingError::BadRequest("too many files".into()).into());
    }
    let chunk_size = req.chunk_size.unwrap_or(DEFAULT_CHUNK_SIZE);
    if !(MIN_CHUNK_SIZE..=MAX_CHUNK_SIZE).contains(&chunk_size) {
        return Err(FlingError::BadRequest(format!(
            "chunk size must be between {MIN_CHUNK_SIZE} and {MAX_CHUNK_SIZE}"
        ))
        .into());
    }
    // Validate every path before asking the user to accept.
    for file in &req.files {
        sanitize_relative_path(&file.file_name)?;
        if chunk_count(file.size, chunk_size) > 1_000_000 {
            return Err(FlingError::BadRequest("file would need too many chunks".into()).into());
        }
    }

    let dto_files: BTreeMap<String, FileDto> = req
        .files
        .iter()
        .map(|f| {
            (
                f.id.clone(),
                FileDto {
                    id: f.id.clone(),
                    file_name: f.file_name.clone(),
                    size: f.size,
                    file_type: "application/octet-stream".into(),
                    sha256: f.sha256.clone(),
                    preview: None,
                    metadata: None,
                },
            )
        })
        .collect();

    let session = match req.sync_root {
        Some(root) => {
            state
                .node
                .begin_session_for_sync(req.info, dto_files, root)
                .await?
        }
        None => state.node.begin_session(req.info, dto_files).await?,
    };
    let mut manifest = ResumeManifest::new(
        session.id.clone(),
        session.peer.fingerprint.clone(),
        chunk_size,
    );
    manifest.sync_root = session.sync_root.clone();
    let mut tokens = BTreeMap::new();
    {
        let files = session.files.lock().unwrap();
        for (id, file) in files.iter() {
            tokens.insert(id.clone(), file.token.clone());
            manifest.files.insert(
                id.clone(),
                ManifestFile::new(
                    id.clone(),
                    file.meta.file_name.clone(),
                    file.meta.size,
                    file.meta.sha256.clone(),
                    file.token.clone(),
                    chunk_size,
                ),
            );
        }
    }
    std::fs::create_dir_all(session.dir.join(".parts"))?;
    manifest.save(&session.dir)?;

    Ok(Json(HandshakeResponse {
        session_id: session.id.clone(),
        chunk_size,
        files: tokens,
    })
    .into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IndexRequest {
    root: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct IndexResponse {
    files: Vec<crate::sync::RemoteFile>,
}

/// List what the peer already has in one sync destination.
async fn index(
    State(state): State<ExtState>,
    Json(req): Json<IndexRequest>,
) -> std::result::Result<Response, ApiError> {
    let parts = sanitize_relative_path(&req.root)?;
    let root = state
        .node
        .config
        .data_dir
        .join("sync")
        .join(parts.join("/"));
    let files = std::fs::read_dir(&root)
        .ok()
        .map(|_| crate::sync::scan_folder(&root, &crate::sync::IgnoreRules::default()))
        .transpose()?
        .unwrap_or_default();
    Ok(Json(IndexResponse { files }).into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileQuery {
    session_id: String,
    file_id: String,
    token: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StatusResponse {
    chunk_size: u64,
    chunks: String,
    completed: bool,
    size: u64,
}

/// Load a manifest for `session_id`, including after a receiver restart.
fn load_manifest(node: &Node, session_id: &str) -> Result<(std::path::PathBuf, ResumeManifest)> {
    if session_id.is_empty()
        || session_id.len() > 128
        || !session_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return Err(FlingError::BadRequest("invalid session id".into()));
    }
    let dir = node.config.staging_dir.join(session_id);
    let manifest = ResumeManifest::load(&dir)?
        .ok_or_else(|| FlingError::Forbidden("unknown or expired session".into()))?;
    if manifest.cancelled {
        return Err(FlingError::Forbidden("session was cancelled".into()));
    }
    Ok((dir, manifest))
}

fn with_manifest<T>(
    state: &ExtState,
    dir: &std::path::Path,
    session_id: &str,
    force_save: bool,
    f: impl FnOnce(&mut ResumeManifest) -> Result<T>,
) -> Result<T> {
    let mut cache = state.cache.lock().unwrap();
    if !cache.contains_key(session_id) {
        let manifest = ResumeManifest::load(dir)?
            .ok_or_else(|| FlingError::Forbidden("unknown or expired session".into()))?;
        cache.insert(
            session_id.to_string(),
            CacheEntry {
                manifest,
                last_save: Instant::now(),
            },
        );
    }
    let entry = cache.get_mut(session_id).expect("inserted above");
    let out = f(&mut entry.manifest)?;
    if force_save || entry.last_save.elapsed() >= FLUSH_INTERVAL {
        entry.manifest.save(dir)?;
        entry.last_save = Instant::now();
    }
    Ok(out)
}

fn peek_manifest(
    state: &ExtState,
    dir: &std::path::Path,
    session_id: &str,
) -> Result<ResumeManifest> {
    let mut cache = state.cache.lock().unwrap();
    if let Some(entry) = cache.get(session_id) {
        return Ok(entry.manifest.clone());
    }
    let manifest = ResumeManifest::load(dir)?
        .ok_or_else(|| FlingError::Forbidden("unknown or expired session".into()))?;
    cache.insert(
        session_id.to_string(),
        CacheEntry {
            manifest: manifest.clone(),
            last_save: Instant::now(),
        },
    );
    Ok(manifest)
}

fn authorize<'a>(
    manifest: &'a ResumeManifest,
    file_id: &str,
    token: &str,
) -> Result<&'a ManifestFile> {
    let file = manifest
        .files
        .get(file_id)
        .ok_or_else(|| FlingError::BadRequest("unknown file id".into()))?;
    if file.token != token {
        return Err(FlingError::Forbidden("invalid file token".into()));
    }
    Ok(file)
}

async fn status(
    State(state): State<ExtState>,
    Query(q): Query<FileQuery>,
) -> std::result::Result<Response, ApiError> {
    let (dir, _) = load_manifest(&state.node, &q.session_id)?;
    let manifest = peek_manifest(&state, &dir, &q.session_id)?;
    let file = authorize(&manifest, &q.file_id, &q.token)?.clone();
    let count = file.chunk_count(manifest.chunk_size);
    // A completed file's `.part` has been renamed away. If that happened just
    // before a crash, the bitmap is enough to know it is done.
    let part_exists = dir
        .join(".parts")
        .join(format!("{}.part", q.file_id))
        .exists();
    let completed = file.completed || (file.chunks.is_complete(count) && !part_exists);
    Ok(Json(StatusResponse {
        chunk_size: manifest.chunk_size,
        chunks: file.chunks.to_hex(),
        completed,
        size: file.size,
    })
    .into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChunkQuery {
    session_id: String,
    file_id: String,
    token: String,
    index: u64,
}

async fn chunk(
    State(state): State<ExtState>,
    Query(q): Query<ChunkQuery>,
    body: Body,
) -> std::result::Result<Response, ApiError> {
    let (dir, manifest) = load_manifest(&state.node, &q.session_id)?;
    let file = authorize(&manifest, &q.file_id, &q.token)?.clone();
    let (start, end) = chunk_range(q.index, file.size, manifest.chunk_size)?;
    let expected_len = (end - start) as usize;

    let mut stream = body.into_data_stream();
    let mut data = Vec::with_capacity(expected_len);
    while let Some(part) = stream.next().await {
        let part = part.map_err(|e| FlingError::Network(e.to_string()))?;
        if data.len() + part.len() > expected_len {
            return Err(FlingError::BadRequest("chunk larger than declared".into()).into());
        }
        data.extend_from_slice(&part);
    }
    if data.len() != expected_len {
        return Err(FlingError::BadRequest(format!(
            "chunk is {} bytes, expected {expected_len}",
            data.len()
        ))
        .into());
    }

    let parts_dir = dir.join(".parts");
    tokio::fs::create_dir_all(&parts_dir).await?;
    let part_path = parts_dir.join(format!("{}.part", q.file_id));
    let key = format!("{}/{}", q.session_id, q.file_id);
    let cached = { state.file_locks.lock().unwrap().get(&key).cloned() };
    let handle = match cached {
        Some(h) => h,
        None => {
            let f = tokio::fs::OpenOptions::new()
                .create(true)
                .read(true)
                .write(true)
                .truncate(false)
                .open(&part_path)
                .await?;
            let h = Arc::new(AsyncMutex::new(f));
            let mut locks = state.file_locks.lock().unwrap();
            locks.entry(key).or_insert_with(|| h.clone()).clone()
        }
    };
    {
        let mut f = handle.lock().await;
        f.seek(std::io::SeekFrom::Start(start)).await?;
        f.write_all(&data).await?;
    }

    let completed_chunks = with_manifest(&state, &dir, &q.session_id, false, |fresh| {
        let target = fresh
            .files
            .get_mut(&q.file_id)
            .ok_or_else(|| FlingError::BadRequest("unknown file id".into()))?;
        target.chunks.set(q.index);
        let count = target.chunk_count(fresh.chunk_size);
        Ok(target.chunks.completed(count))
    })?;

    state.node.emit(NodeEvent::FileProgress {
        session_id: q.session_id.clone(),
        file_id: q.file_id.clone(),
        received: (completed_chunks * manifest.chunk_size).min(file.size),
        total: file.size,
    });
    debug!(
        session = %q.session_id,
        file = %q.file_id,
        index = q.index,
        "chunk stored"
    );
    Ok(StatusCode::OK.into_response())
}

async fn finalize(
    State(state): State<ExtState>,
    Query(q): Query<FileQuery>,
) -> std::result::Result<Response, ApiError> {
    let (dir, _) = load_manifest(&state.node, &q.session_id)?;
    let manifest = peek_manifest(&state, &dir, &q.session_id)?;
    let file = authorize(&manifest, &q.file_id, &q.token)?.clone();
    let count = file.chunk_count(manifest.chunk_size);
    if !file.chunks.is_complete(count) {
        return Err(FlingError::Conflict(format!(
            "missing {} of {count} chunks",
            count - file.chunks.completed(count)
        ))
        .into());
    }

    let part_path = dir.join(".parts").join(format!("{}.part", q.file_id));
    if let Some(expected) = &file.sha256 {
        let actual = hash_file(&part_path).await?;
        if !actual.eq_ignore_ascii_case(expected) {
            let error = format!("checksum mismatch: expected {expected}, got {actual}");
            warn!(
                session = %q.session_id,
                file = %q.file_id,
                expected = %expected,
                actual = %actual,
                "sha256 verification failed"
            );
            state.node.emit(NodeEvent::FileFailed {
                session_id: q.session_id.clone(),
                file_id: q.file_id.clone(),
                error: error.clone(),
            });
            return Err(FlingError::ChecksumMismatch(error).into());
        }
        info!(
            session = %q.session_id,
            file = %q.file_id,
            sha256 = %actual,
            "sha256 verified"
        );
    }

    // Rebuild the destination path from validated components.
    let components = sanitize_relative_path(&file.file_name)?;
    let file_name = components.last().cloned().unwrap_or_else(|| "file".into());
    let parent_rel = &components[..components.len().saturating_sub(1)];
    let mut parent = match &manifest.sync_root {
        Some(root) => state.node.config.data_dir.join("sync").join(root),
        None => state.node.config.download_dir.clone(),
    };
    for c in parent_rel {
        parent.push(c);
    }
    tokio::fs::create_dir_all(&parent).await?;
    // `None` on a normal receive means the public Downloads/Fling/<category>
    // tree; sync keeps its folder structure under the sync root.
    let destination = if manifest.sync_root.is_none() {
        crate::storage::received_path(&parent, &file_name, state.node.config.categorize_downloads)?
    } else {
        unique_path(&parent, &file_name)
    };
    // The staging tree lives next to the final destination (both under
    // shared storage on Android), so this is an atomic same-filesystem move.
    tokio::fs::rename(&part_path, &destination).await?;

    let all_done = with_manifest(&state, &dir, &q.session_id, false, |fresh| {
        if let Some(f) = fresh.files.get_mut(&q.file_id) {
            f.completed = true;
        }
        Ok(fresh.all_complete())
    })?;
    if all_done {
        // Persist the final state immediately; a completed session is cheap.
        with_manifest(&state, &dir, &q.session_id, true, |fresh| {
            Ok(fresh.all_complete())
        })?;
        let received = manifest.files.len();
        state.node.finish_session(&q.session_id, received);
    }

    info!(
        session = %q.session_id,
        file = %q.file_id,
        bytes = file.size,
        path = %destination.display(),
        "file complete"
    );
    state.node.emit(NodeEvent::FileReceived {
        session_id: q.session_id.clone(),
        file_id: q.file_id.clone(),
        path: destination.clone(),
    });
    Ok(Json(serde_json::json!({ "path": destination })).into_response())
}

async fn hash_file(path: &std::path::Path) -> Result<String> {
    use tokio::io::AsyncReadExt;
    let mut f = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = f.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SessionQuery {
    session_id: String,
}

async fn cancel(
    State(state): State<ExtState>,
    Query(q): Query<SessionQuery>,
) -> std::result::Result<Response, ApiError> {
    if let Ok((dir, _)) = load_manifest(&state.node, &q.session_id) {
        let _ = with_manifest(&state, &dir, &q.session_id, true, |manifest| {
            manifest.cancelled = true;
            Ok(())
        });
    }
    state.node.cancel_session(&q.session_id);
    Ok(StatusCode::OK.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorize_requires_exact_token() {
        let manifest = ResumeManifest::new("s", "fp", DEFAULT_CHUNK_SIZE);
        assert!(authorize(&manifest, "nope", "t").is_err());
    }

    #[test]
    fn manifest_file_bitmap_tracks_progress() {
        let mut m = ResumeManifest::new("s", "fp", 100);
        m.files.insert(
            "a".into(),
            ManifestFile::new("a".into(), "a.bin".into(), 250, None, "tok".into(), 100),
        );
        let f = m.files.get("a").unwrap();
        assert_eq!(f.chunk_count(100), 3);
        assert!(authorize(&m, "a", "tok").is_ok());
        assert!(authorize(&m, "a", "bad").is_err());
    }
}
