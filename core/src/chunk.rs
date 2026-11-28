//! Chunk bookkeeping and the on-disk resume manifest for Fling's fast-mode
//! extension channel.
//!
//! The manifest is the single source of truth for resume: it records which
//! chunks of which file the receiver has durably written. It lives inside the
//! receive session directory so it survives a receiver restart.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{FlingError, Result};

/// Default chunk size. 4 MiB balances parallel throughput against memory.
pub const DEFAULT_CHUNK_SIZE: u64 = 4 * 1024 * 1024;
/// Bounds accepted from peers so a malicious handshake cannot exhaust memory.
pub const MIN_CHUNK_SIZE: u64 = 64 * 1024;
pub const MAX_CHUNK_SIZE: u64 = 32 * 1024 * 1024;

/// Number of chunks needed for a file of `size` bytes.
pub fn chunk_count(size: u64, chunk_size: u64) -> u64 {
    if size == 0 {
        return 1;
    }
    size.div_ceil(chunk_size)
}

/// Byte range of chunk `index` for a file of `size` bytes.
pub fn chunk_range(index: u64, size: u64, chunk_size: u64) -> Result<(u64, u64)> {
    let count = chunk_count(size, chunk_size);
    if index >= count {
        return Err(FlingError::BadRequest(format!(
            "chunk index {index} out of range (0..{count})"
        )));
    }
    let start = index * chunk_size;
    let end = (start + chunk_size).min(size);
    Ok((start, end))
}

/// Compact bitmap of completed chunks, serialized as a hex string.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChunkBitmap {
    bytes: Vec<u8>,
}

impl ChunkBitmap {
    pub fn new(chunk_count: u64) -> Self {
        let len = chunk_count.div_ceil(8) as usize;
        Self {
            bytes: vec![0u8; len],
        }
    }

    pub fn from_hex(hex_str: &str, chunk_count: u64) -> Result<Self> {
        let bytes = hex::decode(hex_str)
            .map_err(|e| FlingError::BadRequest(format!("bad chunk bitmap: {e}")))?;
        let expected = chunk_count.div_ceil(8) as usize;
        if bytes.len() != expected {
            return Err(FlingError::BadRequest(format!(
                "chunk bitmap is {} bytes, expected {expected}",
                bytes.len()
            )));
        }
        Ok(Self { bytes })
    }

    pub fn to_hex(&self) -> String {
        hex::encode(&self.bytes)
    }

    pub fn get(&self, index: u64) -> bool {
        let (byte, bit) = (index / 8, index % 8);
        self.bytes
            .get(byte as usize)
            .is_some_and(|b| b & (1 << bit) != 0)
    }

    pub fn set(&mut self, index: u64) {
        let (byte, bit) = (index / 8, index % 8);
        if let Some(b) = self.bytes.get_mut(byte as usize) {
            *b |= 1 << bit;
        }
    }

    pub fn completed(&self, chunk_count: u64) -> u64 {
        (0..chunk_count).filter(|i| self.get(*i)).count() as u64
    }

    /// Chunk indices that still need to be sent, in ascending order.
    pub fn missing(&self, chunk_count: u64) -> Vec<u64> {
        (0..chunk_count).filter(|i| !self.get(*i)).collect()
    }

    pub fn is_complete(&self, chunk_count: u64) -> bool {
        self.completed(chunk_count) == chunk_count
    }
}

mod bitmap_hex {
    use super::ChunkBitmap;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &ChunkBitmap, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&value.to_hex())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<ChunkBitmap, D::Error> {
        let raw = String::deserialize(d)?;
        let bytes = hex::decode(raw).map_err(serde::de::Error::custom)?;
        Ok(ChunkBitmap { bytes })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFile {
    pub id: String,
    pub file_name: String,
    pub size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha256: Option<String>,
    pub token: String,
    #[serde(with = "bitmap_hex")]
    pub chunks: ChunkBitmap,
    #[serde(default)]
    pub completed: bool,
}

impl ManifestFile {
    pub fn chunk_count(&self, chunk_size: u64) -> u64 {
        chunk_count(self.size, chunk_size)
    }

    pub fn new(
        id: String,
        file_name: String,
        size: u64,
        sha256: Option<String>,
        token: String,
        chunk_size: u64,
    ) -> Self {
        Self {
            id,
            file_name,
            size,
            sha256,
            token,
            chunks: ChunkBitmap::new(chunk_count(size, chunk_size)),
            completed: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeManifest {
    pub version: u32,
    pub session_id: String,
    pub peer_fingerprint: String,
    pub chunk_size: u64,
    pub files: BTreeMap<String, ManifestFile>,
    #[serde(default)]
    pub cancelled: bool,
    /// Relative destination folder under `<data_dir>/sync` for sync sessions.
    /// `None` means a normal transfer into the session download folder.
    #[serde(default)]
    pub sync_root: Option<String>,
    /// Unix seconds when the session was created.
    pub created_unix: u64,
}

impl ResumeManifest {
    pub fn new(
        session_id: impl Into<String>,
        peer_fingerprint: impl Into<String>,
        chunk_size: u64,
    ) -> Self {
        Self {
            version: 1,
            session_id: session_id.into(),
            peer_fingerprint: peer_fingerprint.into(),
            chunk_size,
            files: BTreeMap::new(),
            cancelled: false,
            sync_root: None,
            created_unix: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        }
    }

    pub fn path_in(dir: &Path) -> PathBuf {
        dir.join("manifest.json")
    }

    /// Load a manifest, or `None` when the session is unknown. A corrupt
    /// manifest is an error rather than silently restarting a transfer.
    pub fn load(dir: &Path) -> Result<Option<Self>> {
        let path = Self::path_in(dir);
        match std::fs::read(&path) {
            Ok(raw) => Ok(Some(serde_json::from_slice(&raw)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    /// Atomic save: write a temp file, fsync, rename over the target.
    pub fn save(&self, dir: &Path) -> Result<()> {
        std::fs::create_dir_all(dir)?;
        let tmp = dir.join("manifest.json.tmp");
        let mut f = std::fs::File::create(&tmp)?;
        {
            use std::io::Write;
            serde_json::to_writer_pretty(&mut f, self)?;
            f.write_all(b"\n")?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, Self::path_in(dir))?;
        Ok(())
    }

    pub fn all_complete(&self) -> bool {
        self.files.values().all(|f| f.completed)
    }

    pub fn total_bytes(&self) -> u64 {
        self.files.values().map(|f| f.size).sum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_count_handles_zero_and_exact_multiples() {
        assert_eq!(chunk_count(0, 100), 1);
        assert_eq!(chunk_count(100, 100), 1);
        assert_eq!(chunk_count(101, 100), 2);
        assert_eq!(chunk_count(1000, 100), 10);
    }

    #[test]
    fn chunk_range_respects_tail() {
        assert_eq!(chunk_range(0, 10, 4).unwrap(), (0, 4));
        assert_eq!(chunk_range(2, 10, 4).unwrap(), (8, 10));
        assert!(chunk_range(3, 10, 4).is_err());
    }

    #[test]
    fn bitmap_round_trips_and_reports_missing() {
        let mut b = ChunkBitmap::new(10);
        assert_eq!(b.missing(10), (0..10).collect::<Vec<_>>());
        b.set(0);
        b.set(9);
        assert!(b.get(0) && b.get(9) && !b.get(5));
        assert_eq!(b.completed(10), 2);
        assert_eq!(b.missing(10), vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let hex = b.to_hex();
        assert_eq!(ChunkBitmap::from_hex(&hex, 10).unwrap(), b);
        assert!(!b.is_complete(10));
        for i in 0..10 {
            b.set(i);
        }
        assert!(b.is_complete(10));
    }

    #[test]
    fn bitmap_rejects_wrong_length() {
        assert!(ChunkBitmap::from_hex("00", 100).is_err());
        assert!(ChunkBitmap::from_hex("zz", 8).is_err());
    }

    #[test]
    fn manifest_persists_atomically_and_reloads_progress() {
        let dir = tempfile::tempdir().unwrap();
        let mut m = ResumeManifest::new("s1", "fp", DEFAULT_CHUNK_SIZE);
        let mut f = ManifestFile::new(
            "f1".into(),
            "movie.mp4".into(),
            DEFAULT_CHUNK_SIZE * 3,
            Some("abc".into()),
            "tok".into(),
            DEFAULT_CHUNK_SIZE,
        );
        f.chunks.set(0);
        f.chunks.set(2);
        m.files.insert("f1".into(), f);
        m.save(dir.path()).unwrap();

        let loaded = ResumeManifest::load(dir.path()).unwrap().unwrap();
        assert_eq!(loaded.session_id, "s1");
        assert_eq!(loaded.files["f1"].chunks.completed(3), 2);
        assert_eq!(loaded.files["f1"].chunks.missing(3), vec![1]);
        assert!(!loaded.all_complete());

        // Second save must not leave a temp file behind.
        loaded.save(dir.path()).unwrap();
        assert!(!dir.path().join("manifest.json.tmp").exists());
    }

    #[test]
    fn load_returns_none_for_unknown_session() {
        let dir = tempfile::tempdir().unwrap();
        assert!(ResumeManifest::load(dir.path()).unwrap().is_none());
    }
}
