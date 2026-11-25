//! TLS identity: self-signed certificate generation, on-disk persistence, and
//! SHA-256 certificate fingerprints used as device identity (spec §2).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rcgen::{generate_simple_self_signed, CertifiedKey};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ClientConfig, ServerConfig};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{FlingError, Result};

/// A long-lived device certificate plus its derived fingerprint.
#[derive(Clone)]
pub struct Identity {
    pub alias: String,
    pub fingerprint: String,
    cert_pem: String,
    key_pem: String,
}

/// On-disk representation, stored with 0600 permissions on Unix.
#[derive(Debug, Serialize, Deserialize)]
struct StoredIdentity {
    alias: String,
    cert_pem: String,
    key_pem: String,
}

impl Identity {
    /// Generate a fresh self-signed certificate with localhost/loopback SANs.
    pub fn generate(alias: impl Into<String>) -> Result<Self> {
        let CertifiedKey { cert, key_pair } =
            generate_simple_self_signed(vec!["localhost".to_string(), "fling.local".to_string()])
                .map_err(|e| FlingError::Certificate(e.to_string()))?;
        let cert_pem = cert.pem();
        let key_pem = key_pair.serialize_pem();
        let fingerprint = fingerprint_der(cert.der());
        Ok(Self {
            alias: alias.into(),
            fingerprint,
            cert_pem,
            key_pem,
        })
    }

    /// Load an identity from disk, generating and persisting one if absent.
    pub fn load_or_create(dir: &Path, alias: impl Into<String>) -> Result<Self> {
        let path = dir.join("identity.json");
        if path.exists() {
            let raw = fs::read(&path)?;
            let stored: StoredIdentity = serde_json::from_slice(&raw)?;
            let der = pem_cert_to_der(&stored.cert_pem)?;
            return Ok(Self {
                alias: stored.alias,
                fingerprint: fingerprint_der(&der),
                cert_pem: stored.cert_pem,
                key_pem: stored.key_pem,
            });
        }
        let identity = Self::generate(alias)?;
        fs::create_dir_all(dir)?;
        let stored = StoredIdentity {
            alias: identity.alias.clone(),
            cert_pem: identity.cert_pem.clone(),
            key_pem: identity.key_pem.clone(),
        };
        let json = serde_json::to_vec_pretty(&stored)?;
        write_private(&path, &json)?;
        Ok(identity)
    }

    pub fn cert_pem(&self) -> &str {
        &self.cert_pem
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn cert_der(&self) -> Result<CertificateDer<'static>> {
        Ok(CertificateDer::from(pem_cert_to_der(&self.cert_pem)?))
    }

    /// rustls server config presenting our certificate (TLS 1.2 + 1.3).
    pub fn server_config(&self) -> Result<ServerConfig> {
        install_provider();
        let cert = self.cert_der()?;
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(parse_pkcs8(&self.key_pem)?));
        ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(vec![cert], key)
            .map_err(|e| FlingError::Certificate(e.to_string()))
    }

    /// rustls client config that *accepts* any certificate. Peer identity is
    /// enforced explicitly by [`verify_peer_fingerprint`] after the handshake,
    /// which is the LocalSend trust model (§2).
    pub fn insecure_client_config() -> Result<ClientConfig> {
        install_provider();
        // No CA roots are trusted: peer identity is pinned by fingerprint.
        Ok(ClientConfig::builder()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(AcceptAnyServerCert::new()))
            .with_no_client_auth())
    }
}

fn install_provider() {
    // Idempotent: ignore "already installed" errors from earlier callers.
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Compare a certificate's SHA-256 against the fingerprint the user expects.
pub fn verify_peer_fingerprint(
    certs: Option<&[CertificateDer<'static>]>,
    expected: &str,
) -> Result<()> {
    let cert = certs
        .and_then(|c| c.first())
        .ok_or_else(|| FlingError::Certificate("peer presented no certificate".into()))?;
    let actual = fingerprint_der(cert);
    if actual.eq_ignore_ascii_case(expected) {
        Ok(())
    } else {
        Err(FlingError::Certificate(format!(
            "fingerprint mismatch: expected {expected}, got {actual}"
        )))
    }
}

/// Lowercase hex SHA-256 of a DER certificate, the spec's fingerprint format.
pub fn fingerprint_der(der: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(der);
    hex::encode(hasher.finalize())
}

/// Plain SHA-256 hex digest, used for file checksums in `prepare-upload`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    hex::encode(hasher.finalize())
}

fn write_private(path: &PathBuf, json: &[u8]) -> Result<()> {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .mode(0o600)
            .open(path)?;
        f.write_all(json)?;
    }
    #[cfg(not(unix))]
    fs::write(path, json)?;
    Ok(())
}

fn parse_pkcs8(pem: &str) -> Result<Vec<u8>> {
    // Minimal PKCS#8 PEM reader (avoids pulling in rustls-pemfile).
    let text = pem;
    let start = text
        .find("-----BEGIN PRIVATE KEY-----")
        .ok_or_else(|| FlingError::Certificate("private key PEM missing".into()))?;
    let end = text
        .find("-----END PRIVATE KEY-----")
        .ok_or_else(|| FlingError::Certificate("private key PEM truncated".into()))?;
    let body: String = text[start..end]
        .lines()
        .filter(|l| !l.contains("-----"))
        .collect();
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(body.trim())
        .map_err(|e| FlingError::Certificate(format!("bad private key base64: {e}")))
}

fn pem_cert_to_der(pem: &str) -> Result<Vec<u8>> {
    let start = pem
        .find("-----BEGIN CERTIFICATE-----")
        .ok_or_else(|| FlingError::Certificate("certificate PEM missing".into()))?;
    let end = pem
        .find("-----END CERTIFICATE-----")
        .ok_or_else(|| FlingError::Certificate("certificate PEM truncated".into()))?;
    let body: String = pem[start..end]
        .lines()
        .filter(|l| !l.contains("-----"))
        .collect();
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(body.trim())
        .map_err(|e| FlingError::Certificate(format!("bad certificate base64: {e}")))
}

/// Verifier that accepts every chain. Identity is checked by fingerprint after
/// the handshake; the spec's model is "trust this exact certificate", not PKI.
#[derive(Debug)]
struct AcceptAnyServerCert {
    supported: rustls::crypto::WebPkiSupportedAlgorithms,
}

impl AcceptAnyServerCert {
    fn new() -> Self {
        Self {
            supported: rustls::crypto::ring::default_provider().signature_verification_algorithms,
        }
    }
}

impl rustls::client::danger::ServerCertVerifier for AcceptAnyServerCert {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &rustls::pki_types::ServerName<'_>,
        _ocsp_response: &[u8],
        _now: rustls::pki_types::UnixTime,
    ) -> std::result::Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        Ok(rustls::client::danger::ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.supported)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> std::result::Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.supported)
    }

    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.supported.supported_schemes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_identity_has_stable_fingerprint() {
        let id = Identity::generate("Test Node").unwrap();
        assert_eq!(id.fingerprint().len(), 64);
        assert!(id.fingerprint().chars().all(|c| c.is_ascii_hexdigit()));
        let der = id.cert_der().unwrap();
        assert_eq!(fingerprint_der(&der), id.fingerprint());
    }

    #[test]
    fn identity_persists_and_reloads_same_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let first = Identity::load_or_create(dir.path(), "Persisted").unwrap();
        let second = Identity::load_or_create(dir.path(), "Ignored Alias").unwrap();
        assert_eq!(first.fingerprint(), second.fingerprint());
        assert_eq!(second.alias, "Persisted");
        assert_eq!(first.server_config().unwrap().alpn_protocols.len(), 0);
    }

    #[test]
    fn fingerprint_verification_rejects_wrong_certificate() {
        let a = Identity::generate("A").unwrap();
        let b = Identity::generate("B").unwrap();
        let certs = vec![a.cert_der().unwrap()];
        assert!(verify_peer_fingerprint(Some(&certs), a.fingerprint()).is_ok());
        assert!(verify_peer_fingerprint(Some(&certs), b.fingerprint()).is_err());
        assert!(verify_peer_fingerprint(None, a.fingerprint()).is_err());
    }

    #[test]
    fn sha256_matches_known_vector() {
        // NIST test vector: SHA-256("abc")
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn private_key_file_is_not_world_readable() {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().unwrap();
            Identity::load_or_create(dir.path(), "Perms").unwrap();
            let mode = fs::metadata(dir.path().join("identity.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o077, 0, "identity file leaked to group/other");
        }
    }
}
