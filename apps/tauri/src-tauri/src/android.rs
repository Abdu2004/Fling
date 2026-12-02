//! Android startup glue: logcat logging, the mobile plugin bridge, and media
//! scanning.
//!
//! A panic inside the release `.so` aborts the whole app, and by default the
//! message only reaches a stdout redirect that some OEM builds drop. Installing
//! a panic hook that writes to the Android log makes the next crash readable:
//!
//! ```text
//! adb logcat -s Fling:V FlingConnection:V
//! ```
//!
//! The Kotlin `FlingConnectionPlugin` (in `gen/android/.../app/fling/plugin/`)
//! owns the platform APIs Rust cannot reach: `LocalOnlyHotspot`, the
//! `WifiNetworkSpecifier` join, and `MediaScannerConnection`. Rust registers and
//! drives it through Tauri's mobile plugin handle.

#![cfg(target_os = "android")]

use std::panic;
use std::path::Path;
use std::sync::OnceLock;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use tauri::plugin::{Builder, PluginHandle, TauriPlugin};
use tauri::{AppHandle, Wry};

/// Tag used for every line Fling writes to logcat.
pub const LOG_TAG: &str = "Fling";

static CONNECTION_PLUGIN: OnceLock<PluginHandle<Wry>> = OnceLock::new();

/// Tauri plugin that loads the Kotlin `FlingConnectionPlugin`.
pub fn plugin() -> TauriPlugin<Wry> {
    Builder::new("fling-connection")
        .setup(|_app, api| {
            let handle =
                api.register_android_plugin("app.fling.plugin", "FlingConnectionPlugin")?;
            let _ = CONNECTION_PLUGIN.set(handle);
            Ok(())
        })
        .build()
}

fn handle() -> Result<&'static PluginHandle<Wry>, String> {
    CONNECTION_PLUGIN
        .get()
        .ok_or_else(|| "the Android connection plugin is not loaded".to_string())
}

async fn call<T: DeserializeOwned>(command: &str, payload: impl Serialize) -> Result<T, String> {
    handle()?
        .run_mobile_plugin_async(command, payload)
        .await
        .map_err(|err| err.to_string())
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotspotInfo {
    pub ssid: String,
    pub password: String,
    /// Local address of the access point, e.g. `192.168.43.1`.
    pub host_ip: String,
}

/// Ask Android for a local-only hotspot. The OS picks SSID/password.
pub async fn start_hotspot() -> Result<HotspotInfo, String> {
    call("startHotspot", serde_json::json!({})).await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HotspotAddress {
    pub host_ip: String,
    #[serde(default)]
    pub running: bool,
}

/// Re-read the access-point address after the interface has settled. Returns an
/// empty string when no hotspot is running.
pub async fn hotspot_address() -> Result<HotspotAddress, String> {
    call("hotspotAddress", serde_json::json!({})).await
}

/// Gateway of the hotspot this phone joined (the receiver's IP). Empty when the
/// phone is on a normal network.
pub async fn network_gateway() -> Result<String, String> {
    #[derive(Deserialize)]
    struct Gateway {
        #[serde(rename = "hostIp")]
        host_ip: String,
    }
    let gateway: Gateway = call("networkGateway", serde_json::json!({})).await?;
    Ok(gateway.host_ip)
}

pub async fn check_network_state(
    mode: &str,
    prompt: bool,
) -> Result<crate::dto::NetworkStatus, String> {
    call(
        "checkNetworkState",
        serde_json::json!({ "mode": mode, "prompt": prompt }),
    )
    .await
}

/// Release the hotspot reservation (Android keeps it alive otherwise).
pub async fn stop_hotspot() {
    let result = handle().map(|handle| {
        handle.run_mobile_plugin::<serde_json::Value>("stopHotspot", serde_json::json!({}))
    });
    if let Ok(plugin) = result {
        if let Err(err) = plugin {
            log::warn!("stopHotspot failed: {err}");
        }
    }
}

/// Join the hotspot advertised by a scanned QR code.
pub async fn join_hotspot(ssid: &str, password: &str) -> Result<(), String> {
    let _: serde_json::Value = call(
        "joinNetwork",
        serde_json::json!({ "ssid": ssid, "password": password }),
    )
    .await?;
    Ok(())
}

/// Drop the hotspot network request and return to the user's normal network.
pub fn leave_hotspot() {
    if let Ok(handle) = handle() {
        if let Err(err) =
            handle.run_mobile_plugin::<serde_json::Value>("leaveNetwork", serde_json::json!({}))
        {
            log::warn!("leaveNetwork failed: {err}");
        }
    }
}

/// Tell Android's MediaStore about a newly written file so it appears in the
/// gallery without a restart. Fire-and-forget: a scan failure must never fail
/// an otherwise complete transfer.
pub fn scan_media_file(app: &AppHandle, path: &Path) {
    let _ = app;
    let path = path.to_string_lossy().to_string();
    tauri::async_runtime::spawn(async move {
        match call::<serde_json::Value>("scanMediaFile", serde_json::json!({ "path": path })).await
        {
            Ok(_) => log::info!("media scan requested for {path}"),
            Err(err) => log::warn!("media scan failed for {path}: {err}"),
        }
    });
}

/// Install the logcat logger and a panic hook. Safe to call more than once.
pub fn install() {
    let mut config = android_logger::Config::default()
        .with_tag(LOG_TAG)
        .with_max_level(log::LevelFilter::Debug);
    // Debug builds prefix the level and target; release lines stay short.
    if cfg!(debug_assertions) {
        config = config.format(|buf, record| {
            use std::fmt::Write as _;
            writeln!(
                buf,
                "[{}] {}: {}",
                record.level(),
                record.target(),
                record.args()
            )
        });
    }
    android_logger::init_once(config);

    let default_hook = panic::take_hook();
    panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_else(|| "unknown location".to_string());
        let message = payload(info.payload());
        // Two lines so the message survives logcat's per-line truncation.
        log::error!("PANIC at {location}");
        log::error!("PANIC {message}");
        if let Some(thread) = std::thread::current().name() {
            log::error!("PANIC thread {thread}");
        }
        default_hook(info);
    }));

    log::info!("Fling {} starting on Android", env!("CARGO_PKG_VERSION"));
}

fn payload(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "<non-string panic payload>".to_string()
    }
}
