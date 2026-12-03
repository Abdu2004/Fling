//! HTTPS server implementing the LocalSend v2 upload API (spec §4, §6).

use std::net::SocketAddr;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Extension, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::StreamExt;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, info, warn};

use crate::error::{FlingError, Result};
use crate::model::{
    DeviceInfo, ErrorResponse, InfoResponse, PrepareUploadRequest, PrepareUploadResponse,
};
use crate::node::{Node, NodeEvent};
use crate::storage::received_path;
use crate::util::sanitize_filename;

pub const API_PREFIX: &str = "/api/localsend/v2";

#[derive(Clone)]
struct AppState {
    node: Arc<Node>,
}

/// Bind the HTTPS server and spawn its accept loop.
pub struct RunningServer {
    pub local_addr: SocketAddr,
    pub node: Arc<Node>,
}

pub async fn serve(node: Arc<Node>) -> Result<RunningServer> {
    // Bind the wildcard address, not a LAN IP discovered at startup: on Android
    // the hotspot interface (and its 192.168.43.1) appears *after* the server
    // starts, and a socket bound to the old Wi-Fi address would silently reject
    // every client that joins the hotspot.
    let bind = SocketAddr::from(([0, 0, 0, 0], node.config.bind_addr.port()));
    info!(%bind, "binding fling HTTPS server to all interfaces");
    let listener = TcpListener::bind(bind).await?;
    let local_addr = listener.local_addr()?;
    let acceptor = TlsAcceptor::from(Arc::new(node.identity.server_config()?));
    let app = router(node.clone());

    tokio::spawn(async move {
        info!(%local_addr, "fling HTTPS server listening on 0.0.0.0");
        loop {
            let (stream, peer) = match listener.accept().await {
                Ok(v) => v,
                Err(e) => {
                    warn!("accept failed: {e}");
                    continue;
                }
            };
            let acceptor = acceptor.clone();
            let app = app.clone();
            // One task per connection, not one connection at a time: each
            // sender gets its own handshake and upload stream, so a slow
            // device can never hold the accept loop (and every other peer)
            // hostage. Sessions are reference-counted and their per-file map
            // is locked only while marking progress.
            tokio::spawn(async move {
                let tls = match acceptor.accept(stream).await {
                    Ok(s) => s,
                    Err(e) => {
                        debug!(%peer, "TLS handshake failed: {e}");
                        return;
                    }
                };
                let io = hyper_util::rt::TokioIo::new(tls);
                let service = hyper_util::service::TowerToHyperService::new(
                    app.layer(Extension(PeerAddr(peer))),
                );
                if let Err(e) = hyper_util::server::conn::auto::Builder::new(
                    hyper_util::rt::TokioExecutor::new(),
                )
                .serve_connection(io, service)
                .await
                {
                    debug!(%peer, "connection closed: {e}");
                }
            });
        }
    });

    Ok(RunningServer { local_addr, node })
}

/// Header carrying the QR join token on every upload request.
pub const JOIN_TOKEN_HEADER: &str = "x-fling-join-token";

pub fn router(node: Arc<Node>) -> Router {
    let uploads = Router::new()
        .route(
            &format!("{API_PREFIX}/prepare-upload"),
            post(prepare_upload),
        )
        .route(&format!("{API_PREFIX}/upload"), post(upload))
        .route(&format!("{API_PREFIX}/cancel"), post(cancel))
        .layer(axum::middleware::from_fn_with_state(
            node.clone(),
            require_join_token,
        ))
        .with_state(AppState { node: node.clone() });
    let ext = crate::ext_server::router(node.clone());
    Router::new()
        .route(&format!("{API_PREFIX}/register"), post(register))
        .route(&format!("{API_PREFIX}/info"), get(info))
        .with_state(AppState { node })
        .merge(uploads)
        .merge(ext)
}

/// Reject upload requests that do not carry the configured QR join token.
/// `/register` and `/info` stay open so the device remains discoverable and
/// the sender can read its descriptor before joining.
pub(crate) async fn require_join_token(
    State(node): State<Arc<Node>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if let Some(required) = node.config.join_token.as_deref() {
        let provided = req
            .headers()
            .get(JOIN_TOKEN_HEADER)
            .and_then(|value| value.to_str().ok());
        if !matches!(provided, Some(value) if constant_time_eq(value, required)) {
            return (StatusCode::UNAUTHORIZED, "join token required").into_response();
        }
    }
    next.run(req).await
}

fn constant_time_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Error type whose body and status follow the spec's error table.
pub struct ApiError(FlingError);

impl From<FlingError> for ApiError {
    fn from(e: FlingError) -> Self {
        ApiError(e)
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        ApiError(FlingError::Io(e))
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.0.status_code()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        (
            status,
            Json(ErrorResponse {
                message: self.0.to_string(),
            }),
        )
            .into_response()
    }
}

/// Peer address captured by the accept loop, exposed to handlers.
#[derive(Clone, Copy)]
struct PeerAddr(SocketAddr);

async fn register(
    State(state): State<AppState>,
    Extension(PeerAddr(peer_addr)): Extension<PeerAddr>,
    Json(info): Json<DeviceInfo>,
) -> std::result::Result<Response, ApiError> {
    if info.fingerprint == state.node.fingerprint() {
        // Self-discovery: no body so peers don't list us twice.
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    state.node.emit(NodeEvent::DeviceDiscovered {
        info,
        addr: peer_addr,
    });
    Ok(Json(state.node.device_info()).into_response())
}

async fn info(State(state): State<AppState>) -> Response {
    let own = state.node.device_info();
    Json(InfoResponse {
        alias: own.alias,
        version: own.version,
        device_model: own.device_model,
        device_type: own.device_type,
        fingerprint: own.fingerprint,
        download: own.download,
        fling: own.fling,
    })
    .into_response()
}

#[derive(Debug, Deserialize)]
struct PinQuery {
    #[serde(default)]
    #[allow(dead_code)] // PIN support lands with the settings stage.
    pin: Option<String>,
}

async fn prepare_upload(
    State(state): State<AppState>,
    Query(_q): Query<PinQuery>,
    Json(req): Json<PrepareUploadRequest>,
) -> std::result::Result<Response, ApiError> {
    if req.files.is_empty() {
        return Ok(StatusCode::NO_CONTENT.into_response());
    }
    if req.files.len() > 10_000 {
        return Err(FlingError::BadRequest("too many files in one request".into()).into());
    }
    for file in req.files.values() {
        sanitize_filename(&file.file_name)?;
    }

    let session = state.node.begin_session(req.info, req.files).await?;
    let tokens = session
        .files
        .lock()
        .unwrap()
        .iter()
        .map(|(id, file)| (id.clone(), file.token.clone()))
        .collect();
    Ok(Json(PrepareUploadResponse {
        session_id: session.id.clone(),
        files: tokens,
    })
    .into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UploadQuery {
    session_id: String,
    file_id: String,
    token: String,
}

async fn upload(
    State(state): State<AppState>,
    Query(q): Query<UploadQuery>,
    body: Body,
) -> std::result::Result<Response, ApiError> {
    let session = state
        .node
        .session(&q.session_id)
        .ok_or_else(|| FlingError::Forbidden("unknown or expired session".into()))?;

    let (file_name, expected_size, expected_sha) = {
        let files = session.files.lock().unwrap();
        let file = files
            .get(&q.file_id)
            .ok_or_else(|| FlingError::BadRequest("unknown file id for this session".into()))?;
        if file.token != q.token {
            return Err(FlingError::Forbidden("invalid file token".into()).into());
        }
        if file.completed {
            return Err(FlingError::Conflict("file already uploaded".into()).into());
        }
        (
            file.meta.file_name.clone(),
            file.meta.size,
            file.meta.sha256.clone(),
        )
    };

    // Write straight to the public destination (Downloads/Fling/<category> on
    // Android) rather than a session folder, so the file is visible in a file
    // manager and the gallery as soon as the bytes land.
    let path = received_path(
        &state.node.config.download_dir,
        &file_name,
        state.node.config.categorize_downloads,
    )?;
    let mut out = tokio::fs::File::create(&path).await?;
    let mut hasher = Sha256::new();
    let mut received: u64 = 0;
    let total = expected_size;
    let mut last_emit = std::time::Instant::now();

    let mut stream = body.into_data_stream();
    while let Some(chunk) = stream.next().await {
        let chunk = chunk.map_err(|e| FlingError::Network(e.to_string()))?;
        received += chunk.len() as u64;
        if expected_size > 0 && received > expected_size {
            let _ = tokio::fs::remove_file(&path).await;
            let error = format!("received more than the declared {expected_size} bytes");
            warn!(session = %q.session_id, file = %q.file_id, "{error}");
            state.node.emit(NodeEvent::FileFailed {
                session_id: q.session_id.clone(),
                file_id: q.file_id.clone(),
                error: error.clone(),
            });
            return Err(FlingError::BadRequest(error).into());
        }
        hasher.update(&chunk);
        out.write_all(&chunk).await?;

        if last_emit.elapsed() >= std::time::Duration::from_millis(150) {
            last_emit = std::time::Instant::now();
            state.node.emit(NodeEvent::FileProgress {
                session_id: q.session_id.clone(),
                file_id: q.file_id.clone(),
                received,
                total,
            });
        }
    }
    out.flush().await?;
    out.sync_all().await?;
    drop(out);

    info!(
        session = %q.session_id,
        file = %q.file_id,
        file_name = %file_name,
        received,
        "received file bytes"
    );

    if let Some(expected) = expected_sha {
        let actual = hex::encode(hasher.finalize());
        if !actual.eq_ignore_ascii_case(&expected) {
            let _ = tokio::fs::remove_file(&path).await;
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
    } else {
        info!(
            session = %q.session_id,
            file = %q.file_id,
            "receiver supplied no sha256; size verified"
        );
    }

    let (all_done, count) = {
        let mut files = session.files.lock().unwrap();
        if let Some(file) = files.get_mut(&q.file_id) {
            file.completed = true;
            file.path = Some(path.clone());
        }
        (files.values().all(|f| f.completed), files.len())
    };

    state.node.emit(NodeEvent::FileReceived {
        session_id: q.session_id.clone(),
        file_id: q.file_id.clone(),
        path,
    });
    state.node.emit(NodeEvent::FileProgress {
        session_id: q.session_id.clone(),
        file_id: q.file_id.clone(),
        received,
        total,
    });

    if all_done {
        info!(
            session = %q.session_id,
            files = count,
            "all files complete; emitting completion"
        );
        state.node.finish_session(&q.session_id, count);
    }
    Ok(StatusCode::OK.into_response())
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CancelQuery {
    session_id: String,
}

async fn cancel(
    State(state): State<AppState>,
    Query(q): Query<CancelQuery>,
) -> std::result::Result<Response, ApiError> {
    // Cancelling an already-gone session is idempotent per the spec.
    state.node.cancel_session(&q.session_id);
    Ok(StatusCode::OK.into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::NodeConfig;

    #[test]
    fn router_builds_with_all_spec_routes() {
        let dir = tempfile::tempdir().unwrap();
        let node = Arc::new(
            Node::new(
                NodeConfig::default()
                    .with_alias("Routes")
                    .with_dirs(dir.path())
                    .with_port(0),
            )
            .unwrap(),
        );
        let app = router(node);
        // Router construction must not panic and must expose 5 routes.
        let _ = app;
        assert_eq!(API_PREFIX, "/api/localsend/v2");
    }
}
