//! Fling core engine.
//!
//! Implements the LocalSend protocol v2.2 (discovery, register, prepare-upload,
//! upload, cancel) over pinned self-signed TLS, plus Fling's fast-mode
//! capability advertisement.
//!
//! References: <https://github.com/localsend/protocol>

pub mod chunk;
pub mod client;
pub mod config;
pub mod connection;
pub mod crypto;
pub mod discovery;
pub mod error;
pub mod ext_server;
pub mod history;
pub mod model;
pub mod node;
pub mod qr;
pub mod server;
pub mod settings;
pub mod storage;
pub mod sync;
pub mod transfer;
pub mod util;

pub use chunk::{ChunkBitmap, ResumeManifest, DEFAULT_CHUNK_SIZE};
pub use client::PeerClient;
pub use config::NodeConfig;
pub use connection::{ConnectionError, ConnectionFlow, ConnectionStage, ConnectionState};
pub use crypto::Identity;
pub use discovery::Discovery;
pub use error::{FlingError, Result};
pub use history::{HistoryEntry, HistoryStore, TransferDirection};
pub use model::{
    DeviceInfo, DeviceType, FileDto, PrepareUploadRequest, PrepareUploadResponse, PROTOCOL_VERSION,
};
pub use node::{Node, NodeEvent, PendingUpload};
pub use qr::ConnectionDescriptor;
pub use server::{serve, RunningServer};
pub use settings::{Settings, ThemeMode};
pub use sync::{ConflictPolicy, SyncEntry, SyncPlan, SyncStatus};
pub use transfer::{
    collect_folder, Orchestrator, SendFile, SendOptions, SessionState, TransferEvent,
};
