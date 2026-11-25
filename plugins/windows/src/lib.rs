//! Fling Windows native helpers.
//!
//! **Not compiled in this repository** — see `plugins/windows/README.md`.
//! Everything here is a thin wrapper over WinRT/COM; the transfer engine and
//! QR flow stay in `fling-core`.

#![cfg_attr(not(windows), allow(unused))]

#[cfg(not(windows))]
compile_error!("fling-windows only builds on Windows (see plugins/windows/README.md)");

pub mod firewall;
pub mod hotspot;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum WinError {
    #[error("tethering is not supported on this machine")]
    TetheringUnsupported,
    #[error("mobile hotspot could not be started: {0}")]
    HotspotStart(String),
    #[error("firewall rule failed: {0}")]
    Firewall(String),
    #[error("windows error: {0}")]
    Windows(#[from] windows::core::Error),
}

pub type WinResult<T> = std::result::Result<T, WinError>;
