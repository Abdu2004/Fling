//! HTTPS client for the LocalSend v2 upload API, pinning the peer certificate
//! fingerprint (spec §2). Works against reference LocalSend peers too.

use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::client::conn::http1::SendRequest;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use serde::{Deserialize, Serialize};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tracing::debug;

use crate::crypto::{self, Identity};
use crate::error::{FlingError, Result};
use crate::model::{DeviceInfo, FileDto, PrepareUploadRequest, PrepareUploadResponse, Protocol};
use crate::{server::API_PREFIX, util::sanitize_filename};

/// File descriptor for the fast-mode handshake.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtFile {
    pub id: String,
    pub file_name: String,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtHandshakeResponse {
    pub session_id: String,
    pub chunk_size: u64,
    pub files: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtStatus {
    pub chunk_size: u64,
    pub chunks: String,
    pub completed: bool,
    pub size: u64,
}

type PooledSender = SendRequest<Full<Bytes>>;

/// A connection to one peer. Cloning shares the keep-alive connection pool, so
/// parallel workers reuse TLS sessions instead of handshaking per chunk.
#[derive(Clone)]
pub struct PeerClient {
    host: String,
    port: u16,
    protocol: Protocol,
    expected_fingerprint: Option<String>,
    join_token: Option<String>,
    tls: Arc<rustls::ClientConfig>,
    timeout: Duration,
    pool: Arc<tokio::sync::Mutex<Vec<PooledSender>>>,
}

impl PeerClient {
    pub fn new(host: impl Into<String>, port: u16, protocol: Protocol) -> Result<Self> {
        Ok(Self {
            host: host.into(),
            port,
            protocol,
            expected_fingerprint: None,
            join_token: None,
            tls: Arc::new(Identity::insecure_client_config()?),
            timeout: Duration::from_secs(30),
            pool: Arc::new(tokio::sync::Mutex::new(Vec::new())),
        })
    }

    pub fn from_device(info: &DeviceInfo, addr: SocketAddr) -> Result<Self> {
        let port = info.port.unwrap_or(addr.port());
        let mut client = Self::new(
            addr.ip().to_string(),
            port,
            info.protocol.unwrap_or(Protocol::Https),
        )?;
        client.expected_fingerprint = Some(info.fingerprint.clone());
        Ok(client)
    }

    pub fn with_pinned_fingerprint(mut self, fingerprint: impl Into<String>) -> Self {
        self.expected_fingerprint = Some(fingerprint.into());
        self
    }

    /// Send the QR join token on every request to a receiver that requires it.
    pub fn with_join_token(mut self, token: impl Into<String>) -> Self {
        self.join_token = Some(token.into());
        self
    }

    pub fn base_url(&self) -> String {
        format!("{}://{}:{}", self.protocol.scheme(), self.host, self.port)
    }

    /// Two-way discovery: announce ourselves and receive the peer descriptor.
    /// `None` means the peer ignored us (self-discovery, spec §3.1).
    pub async fn register(&self, me: &DeviceInfo) -> Result<Option<DeviceInfo>> {
        let body = serde_json::to_vec(me)?;
        let (status, bytes) = self
            .request(Method::POST, &format!("{API_PREFIX}/register"), Some(body))
            .await?;
        match status {
            StatusCode::OK => Ok(Some(serde_json::from_slice(&bytes)?)),
            StatusCode::NO_CONTENT => Ok(None),
            other => Err(FlingError::Protocol(format!("register returned {other}"))),
        }
    }

    pub async fn prepare_upload(
        &self,
        info: DeviceInfo,
        files: Vec<FileDto>,
    ) -> Result<PrepareUploadResponse> {
        let files = files.into_iter().map(|f| (f.id.clone(), f)).collect();
        let body = serde_json::to_vec(&PrepareUploadRequest { info, files })?;
        let (status, bytes) = self
            .request(
                Method::POST,
                &format!("{API_PREFIX}/prepare-upload"),
                Some(body),
            )
            .await?;
        match status {
            StatusCode::OK => Ok(serde_json::from_slice(&bytes)?),
            StatusCode::NO_CONTENT => Err(FlingError::Forbidden("receiver needs no files".into())),
            StatusCode::BAD_REQUEST => Err(FlingError::BadRequest(
                "receiver rejected the upload metadata".into(),
            )),
            StatusCode::UNAUTHORIZED => Err(FlingError::Unauthorized("PIN required".into())),
            StatusCode::FORBIDDEN => Err(FlingError::Forbidden("receiver declined".into())),
            StatusCode::CONFLICT => Err(FlingError::Conflict(
                "receiver is busy with another session".into(),
            )),
            StatusCode::TOO_MANY_REQUESTS => Err(FlingError::TooManyRequests(
                "receiver is rate limiting".into(),
            )),
            other => Err(FlingError::Protocol(format!(
                "prepare-upload returned {other}: {}",
                String::from_utf8_lossy(&bytes)
            ))),
        }
    }

    /// Upload one file's bytes using the token from `prepare_upload`.
    pub async fn upload(
        &self,
        session_id: &str,
        file_id: &str,
        token: &str,
        data: Vec<u8>,
    ) -> Result<()> {
        let path = format!(
            "{API_PREFIX}/upload?sessionId={}&fileId={}&token={}",
            urlencode(session_id),
            urlencode(file_id),
            urlencode(token)
        );
        let (status, bytes) = self
            .request_with_timeout(Self::DATA_TIMEOUT, Method::POST, &path, Some(data))
            .await?;
        match status {
            StatusCode::OK => Ok(()),
            StatusCode::BAD_REQUEST => Err(FlingError::BadRequest(
                "missing or invalid upload parameters".into(),
            )),
            StatusCode::UNPROCESSABLE_ENTITY => Err(FlingError::ChecksumMismatch(
                String::from_utf8_lossy(&bytes).into_owned(),
            )),
            StatusCode::UNAUTHORIZED => Err(FlingError::Unauthorized("join token required".into())),
            StatusCode::FORBIDDEN => Err(FlingError::Forbidden(
                "invalid token or session expired".into(),
            )),
            StatusCode::CONFLICT => Err(FlingError::Conflict("file already uploaded".into())),
            other => Err(FlingError::Protocol(format!(
                "upload returned {other}: {}",
                String::from_utf8_lossy(&bytes)
            ))),
        }
    }

    pub async fn cancel(&self, session_id: &str) -> Result<()> {
        let path = format!("{API_PREFIX}/cancel?sessionId={}", urlencode(session_id));
        let _ = self.request(Method::POST, &path, None).await?;
        Ok(())
    }

    /// Send one file end to end: metadata, accept, bytes, checksum.
    pub async fn send_file(
        &self,
        me: &DeviceInfo,
        file_name: &str,
        data: Vec<u8>,
    ) -> Result<String> {
        let safe = sanitize_filename(file_name)?;
        let file_id = uuid::Uuid::new_v4().to_string();
        let dto = FileDto {
            id: file_id.clone(),
            file_name: safe,
            size: data.len() as u64,
            file_type: "application/octet-stream".to_string(),
            sha256: Some(crypto::sha256_hex(&data)),
            preview: None,
            metadata: None,
        };
        let prepared = self.prepare_upload(me.clone(), vec![dto]).await?;
        let token = prepared
            .files
            .get(&file_id)
            .ok_or_else(|| FlingError::Protocol("receiver skipped our file".into()))?
            .clone();
        self.upload(&prepared.session_id, &file_id, &token, data)
            .await?;
        Ok(prepared.session_id)
    }

    /// Fast-mode handshake: metadata in, session + per-file tokens out.
    pub async fn ext_handshake(
        &self,
        me: &DeviceInfo,
        files: Vec<ExtFile>,
        chunk_size: u64,
        sync_root: Option<&str>,
    ) -> Result<ExtHandshakeResponse> {
        let body = serde_json::to_vec(&serde_json::json!({
            "info": me,
            "chunkSize": chunk_size,
            "syncRoot": sync_root,
            "files": files,
        }))?;
        let (status, bytes) = self
            .request_with_timeout(
                Duration::from_secs(180),
                Method::POST,
                &format!("{}/handshake", crate::ext_server::EXT_PREFIX),
                Some(body),
            )
            .await?;
        match status {
            StatusCode::OK => Ok(serde_json::from_slice(&bytes)?),
            StatusCode::BAD_REQUEST => Err(FlingError::BadRequest(
                "receiver rejected the handshake".into(),
            )),
            StatusCode::UNAUTHORIZED => Err(FlingError::Unauthorized("join token required".into())),
            StatusCode::FORBIDDEN => Err(FlingError::Forbidden("receiver declined".into())),
            StatusCode::CONFLICT => Err(FlingError::Conflict(
                "receiver is busy with another session".into(),
            )),
            other => Err(FlingError::Protocol(format!(
                "handshake returned {other}: {}",
                String::from_utf8_lossy(&bytes)
            ))),
        }
    }

    /// Files the peer already has in one sync destination.
    pub async fn sync_index(&self, root: &str) -> Result<Vec<crate::sync::RemoteFile>> {
        let body = serde_json::to_vec(&serde_json::json!({ "root": root }))?;
        let (status, bytes) = self
            .request(
                Method::POST,
                &format!("{}/index", crate::ext_server::EXT_PREFIX),
                Some(body),
            )
            .await?;
        match status {
            StatusCode::OK => {
                #[derive(Deserialize)]
                struct IndexResponse {
                    files: Vec<crate::sync::RemoteFile>,
                }
                Ok(serde_json::from_slice::<IndexResponse>(&bytes)?.files)
            }
            StatusCode::UNAUTHORIZED => Err(FlingError::Unauthorized("join token required".into())),
            StatusCode::BAD_REQUEST => Err(FlingError::BadRequest(
                String::from_utf8_lossy(&bytes).into_owned(),
            )),
            other => Err(FlingError::Protocol(format!(
                "index returned {other}: {}",
                String::from_utf8_lossy(&bytes)
            ))),
        }
    }

    /// Which chunks the receiver already has (used to resume).
    pub async fn ext_status(
        &self,
        session_id: &str,
        file_id: &str,
        token: &str,
    ) -> Result<ExtStatus> {
        let path = format!(
            "{}/status?sessionId={}&fileId={}&token={}",
            crate::ext_server::EXT_PREFIX,
            urlencode(session_id),
            urlencode(file_id),
            urlencode(token)
        );
        let (status, bytes) = self.request(Method::GET, &path, None).await?;
        match status {
            StatusCode::OK => Ok(serde_json::from_slice(&bytes)?),
            StatusCode::UNAUTHORIZED => Err(FlingError::Unauthorized("join token required".into())),
            StatusCode::FORBIDDEN => Err(FlingError::Forbidden(
                "session expired or token invalid".into(),
            )),
            other => Err(FlingError::Protocol(format!(
                "status returned {other}: {}",
                String::from_utf8_lossy(&bytes)
            ))),
        }
    }

    pub async fn ext_chunk(
        &self,
        session_id: &str,
        file_id: &str,
        token: &str,
        index: u64,
        data: Vec<u8>,
    ) -> Result<()> {
        let path = format!(
            "{}/chunk?sessionId={}&fileId={}&token={}&index={index}",
            crate::ext_server::EXT_PREFIX,
            urlencode(session_id),
            urlencode(file_id),
            urlencode(token)
        );
        let (status, bytes) = self
            .request_with_timeout(Duration::from_secs(300), Method::POST, &path, Some(data))
            .await?;
        match status {
            StatusCode::OK => Ok(()),
            StatusCode::UNAUTHORIZED => Err(FlingError::Unauthorized("join token required".into())),
            StatusCode::FORBIDDEN => Err(FlingError::Forbidden(
                "chunk rejected: expired session or bad token".into(),
            )),
            StatusCode::BAD_REQUEST => Err(FlingError::BadRequest(format!(
                "chunk rejected: {}",
                String::from_utf8_lossy(&bytes)
            ))),
            other => Err(FlingError::Protocol(format!("chunk returned {other}"))),
        }
    }

    /// Verify and move the assembled file into place. Returns its path.
    pub async fn ext_finalize(
        &self,
        session_id: &str,
        file_id: &str,
        token: &str,
    ) -> Result<String> {
        let path = format!(
            "{}/finalize?sessionId={}&fileId={}&token={}",
            crate::ext_server::EXT_PREFIX,
            urlencode(session_id),
            urlencode(file_id),
            urlencode(token)
        );
        let (status, bytes) = self
            .request_with_timeout(Self::DATA_TIMEOUT, Method::POST, &path, None)
            .await?;
        match status {
            StatusCode::OK => {
                let value: serde_json::Value = serde_json::from_slice(&bytes)?;
                Ok(value["path"].as_str().unwrap_or_default().to_string())
            }
            StatusCode::UNAUTHORIZED => Err(FlingError::Unauthorized("join token required".into())),
            StatusCode::UNPROCESSABLE_ENTITY => Err(FlingError::ChecksumMismatch(
                String::from_utf8_lossy(&bytes).into_owned(),
            )),
            StatusCode::CONFLICT => Err(FlingError::Conflict(
                String::from_utf8_lossy(&bytes).into_owned(),
            )),
            other => Err(FlingError::Protocol(format!(
                "finalize returned {other}: {}",
                String::from_utf8_lossy(&bytes)
            ))),
        }
    }

    pub async fn ext_cancel(&self, session_id: &str) -> Result<()> {
        let (status, bytes) = self
            .request(
                Method::POST,
                &format!(
                    "{}/cancel?sessionId={}",
                    crate::ext_server::EXT_PREFIX,
                    urlencode(session_id)
                ),
                None,
            )
            .await?;
        if status == StatusCode::OK {
            Ok(())
        } else {
            Err(FlingError::Protocol(format!(
                "cancel returned {status}: {}",
                String::from_utf8_lossy(&bytes)
            )))
        }
    }

    async fn request(
        &self,
        method: Method,
        path_and_query: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(StatusCode, Vec<u8>)> {
        self.request_with_timeout(self.timeout, method, path_and_query, body)
            .await
    }

    /// Like `request`, but with an explicit deadline. Hash verification of a
    /// multi-GB file legitimately takes minutes, so finalize and whole-body
    /// uploads must not share the 30s metadata deadline.
    async fn request_with_timeout(
        &self,
        timeout: Duration,
        method: Method,
        path_and_query: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(StatusCode, Vec<u8>)> {
        let fut = self.request_inner(method, path_and_query, body);
        tokio::time::timeout(timeout, fut)
            .await
            .map_err(|_| FlingError::Network("request timed out".into()))?
    }

    /// Long deadline for requests that move file bytes or hash them.
    const DATA_TIMEOUT: Duration = Duration::from_secs(1800);

    async fn request_inner(
        &self,
        method: Method,
        path_and_query: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(StatusCode, Vec<u8>)> {
        let mut builder = Request::builder()
            .method(method)
            .uri(path_and_query)
            .header("host", "fling.local");
        if let Some(token) = &self.join_token {
            builder = builder.header(crate::server::JOIN_TOKEN_HEADER, token);
        }
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        let req = builder
            .body(Full::new(Bytes::from(body.unwrap_or_default())))
            .map_err(|e| FlingError::BadRequest(e.to_string()))?;

        let mut sender = self.checkout().await?;
        let resp = sender
            .send_request(req)
            .await
            .map_err(|e| FlingError::Network(e.to_string()))?;
        let status = resp.status();
        let bytes = resp
            .into_body()
            .collect()
            .await
            .map_err(|e| FlingError::Network(e.to_string()))?
            .to_bytes()
            .to_vec();
        debug!(%status, path = path_and_query, "peer responded");
        // Return the connection to the pool only if it is still usable.
        if sender.is_ready() {
            self.pool.lock().await.push(sender);
        }
        Ok((status, bytes))
    }

    /// Take a live pooled connection or open a fresh one.
    async fn checkout(&self) -> Result<PooledSender> {
        {
            let mut pool = self.pool.lock().await;
            while let Some(sender) = pool.pop() {
                if sender.is_ready() {
                    return Ok(sender);
                }
            }
        }
        self.connect().await
    }

    async fn connect(&self) -> Result<PooledSender> {
        let addr: SocketAddr = format!("{}:{}", self.host, self.port)
            .parse()
            .map_err(|_| {
                FlingError::Network(format!("bad peer address {}:{}", self.host, self.port))
            })?;
        // A refused/unroutable/timed-out connect is the "wrong network" case:
        // report it as unreachable so the shell can show one actionable line
        // instead of a raw OS error. Other network failures keep their detail.
        let tcp = TcpStream::connect(addr)
            .await
            .map_err(|e| FlingError::Unreachable(format!("{addr} ({e})")))?;
        tcp.set_nodelay(true).ok();

        let sender = match self.protocol {
            Protocol::Https => {
                let connector = TlsConnector::from(self.tls.clone());
                let server_name = ServerName::try_from(self.host.clone())
                    .map_err(|e| FlingError::Tls(format!("bad server name: {e}")))?;
                let tls = connector.connect(server_name, tcp).await.map_err(|e| {
                    // A handshake failure at an address that accepted TCP is
                    // almost always "something else is listening here" or a
                    // stale QR address, not a real TLS configuration problem.
                    FlingError::Unreachable(format!("{addr} (TLS handshake failed: {e})"))
                })?;
                if let Some(expected) = &self.expected_fingerprint {
                    crypto::verify_peer_fingerprint(tls.get_ref().1.peer_certificates(), expected)?;
                }
                let (sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tls))
                    .await
                    .map_err(|e| FlingError::Network(e.to_string()))?;
                tokio::spawn(async move {
                    let _ = conn.await;
                });
                sender
            }
            Protocol::Http => {
                let (sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(tcp))
                    .await
                    .map_err(|e| FlingError::Network(e.to_string()))?;
                tokio::spawn(async move {
                    let _ = conn.await;
                });
                sender
            }
        };
        Ok(sender)
    }
}

fn urlencode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urlencode_escapes_unsafe_characters() {
        assert_eq!(urlencode("abc-123_x.y~z"), "abc-123_x.y~z");
        assert_eq!(urlencode("a b&c=d/e"), "a%20b%26c%3Dd%2Fe");
    }

    #[test]
    fn base_url_uses_scheme_and_port() {
        let c = PeerClient::new("10.0.0.5", 53317, Protocol::Https).unwrap();
        assert_eq!(c.base_url(), "https://10.0.0.5:53317");
    }
}
