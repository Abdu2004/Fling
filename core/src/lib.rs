//! Fling core engine.
//!
//! Implements the LocalSend protocol v2.2 (discovery, register, prepare-upload,
//! upload, cancel) over pinned self-signed TLS, plus Fling's fast-mode
//! capability advertisement.
//!
//! References: <https://github.com/localsend/protocol>

pub mod client;
pub mod config;
pub mod crypto;
pub mod discovery;
pub mod error;
pub mod model;
pub mod node;
pub mod server;
pub mod util;

pub use client::PeerClient;
pub use config::NodeConfig;
pub use crypto::Identity;
pub use discovery::Discovery;
pub use error::{FlingError, Result};
pub use model::{
    DeviceInfo, DeviceType, FileDto, PrepareUploadRequest, PrepareUploadResponse, PROTOCOL_VERSION,
};
pub use node::{Node, NodeEvent, PendingUpload};
pub use server::{serve, RunningServer};
