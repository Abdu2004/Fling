//! HTTPS client for the LocalSend v2 upload API, pinning the peer certificate
//! fingerprint (spec §2). Works against reference LocalSend peers too.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tracing::debug;

use crate::crypto::{self, Identity};
use crate::error::{FlingError, Result};
use crate::model::{DeviceInfo, FileDto, PrepareUploadRequest, PrepareUploadResponse, Protocol};
use crate::{server::API_PREFIX, util::sanitize_filename};

/// A connection to one peer. Cheap to clone; holds no live socket.
#[derive(Clone)]
pub struct PeerClient {
    host: String,
    port: u16,
    protocol: Protocol,
    expected_fingerprint: Option<String>,
    tls: Arc<rustls::ClientConfig>,
    timeout: Duration,
}

impl PeerClient {
    pub fn new(host: impl Into<String>, port: u16, protocol: Protocol) -> Result<Self> {
        Ok(Self {
            host: host.into(),
            port,
            protocol,
            expected_fingerprint: None,
            tls: Arc::new(Identity::insecure_client_config()?),
            timeout: Duration::from_secs(30),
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
        let (status, bytes) = self.request(Method::POST, &path, Some(data)).await?;
        match status {
            StatusCode::OK => Ok(()),
            StatusCode::BAD_REQUEST => Err(FlingError::BadRequest(
                "missing or invalid upload parameters".into(),
            )),
            StatusCode::UNPROCESSABLE_ENTITY => Err(FlingError::ChecksumMismatch(
                String::from_utf8_lossy(&bytes).into_owned(),
            )),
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

    async fn request(
        &self,
        method: Method,
        path_and_query: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(StatusCode, Vec<u8>)> {
        let fut = self.request_inner(method, path_and_query, body);
        tokio::time::timeout(self.timeout, fut)
            .await
            .map_err(|_| FlingError::Network("request timed out".into()))?
    }

    async fn request_inner(
        &self,
        method: Method,
        path_and_query: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(StatusCode, Vec<u8>)> {
        let addr: SocketAddr = format!("{}:{}", self.host, self.port)
            .parse()
            .map_err(|_| {
                FlingError::Network(format!("bad peer address {}:{}", self.host, self.port))
            })?;
        let tcp = TcpStream::connect(addr)
            .await
            .map_err(|e| FlingError::Network(format!("connect to {addr} failed: {e}")))?;
        tcp.set_nodelay(true).ok();

        let (status, bytes) = match self.protocol {
            Protocol::Https => {
                let connector = TlsConnector::from(self.tls.clone());
                let server_name = ServerName::try_from(self.host.clone())
                    .map_err(|e| FlingError::Tls(format!("bad server name: {e}")))?;
                let tls = connector
                    .connect(server_name, tcp)
                    .await
                    .map_err(|e| FlingError::Tls(format!("TLS handshake failed: {e}")))?;
                if let Some(expected) = &self.expected_fingerprint {
                    crypto::verify_peer_fingerprint(tls.get_ref().1.peer_certificates(), expected)?;
                }
                Self::drive(tls, method, path_and_query, body).await?
            }
            Protocol::Http => Self::drive(tcp, method, path_and_query, body).await?,
        };
        debug!(%status, path = path_and_query, "peer responded");
        Ok((status, bytes))
    }

    async fn drive<I>(
        io: I,
        method: Method,
        path_and_query: &str,
        body: Option<Vec<u8>>,
    ) -> Result<(StatusCode, Vec<u8>)>
    where
        I: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
    {
        let (mut sender, conn) = hyper::client::conn::http1::handshake(TokioIo::new(io))
            .await
            .map_err(|e| FlingError::Network(e.to_string()))?;
        tokio::spawn(async move {
            let _ = conn.await;
        });

        let mut builder = Request::builder()
            .method(method)
            .uri(path_and_query)
            .header("host", "fling.local");
        if body.is_some() {
            builder = builder.header("content-type", "application/json");
        }
        let req = builder
            .body(Full::new(Bytes::from(body.unwrap_or_default())))
            .map_err(|e| FlingError::BadRequest(e.to_string()))?;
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
        Ok((status, bytes))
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
