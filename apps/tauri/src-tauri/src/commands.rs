//! Tauri commands called from `apps/ui/src/bridge/tauri.ts`.
//!
//! Every command returns JSON-friendly DTOs; errors are plain strings the UI
//! surfaces as a toast. File bytes never cross this boundary.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use fling_core::history::{TransferDirection, TransferStatus};
use fling_core::model::Protocol;
use fling_core::qr::ConnectionDescriptor;
use fling_core::sync::ConflictPolicy;
use fling_core::transfer::{collect_folder, SendFile, SendOptions};
use fling_core::{DeviceInfo, PeerClient, Settings, PROTOCOL_VERSION};
use serde::Serialize;
#[cfg(target_os = "android")]
use tauri::Manager;
use tauri::{AppHandle, Emitter, State};
use tauri_plugin_dialog::{DialogExt, FilePath};
#[cfg(target_os = "android")]
use tauri_plugin_fs::{FsExt, OpenOptions};

use crate::dto::{
    UiBootstrap, UiConnection, UiDevice, UiHistoryEntry, UiSendResult, UiSyncPlan, UiTransfer,
    UiTransferFile,
};
use crate::state::{AppState, ReceiveState, JOIN_TTL_SECS};

#[tauri::command]
pub async fn bootstrap(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<UiBootstrap, String> {
    let mut device = UiDevice::from_info(&state.node.device_info(), None);
    device.address = AppState::local_ip();
    let settings = state.settings.lock().unwrap().clone();
    let connection = state.connection_dto();
    let history = state.history_entries();
    let devices = state.device_list();
    if let Some(error) = &state.server_error {
        let _ = app.emit("fling://error", error.clone());
    }
    if let Some(error) = &state.discovery_error {
        let _ = app.emit("fling://error", error.clone());
    }
    Ok(UiBootstrap {
        device,
        settings,
        connection,
        history,
        devices,
    })
}

#[tauri::command]
pub fn discovery_diagnostics(state: State<'_, Arc<AppState>>) -> serde_json::Value {
    match &state.discovery {
        Some(discovery) => match serde_json::to_value(discovery.diagnostic()) {
            Ok(mut value) => {
                if let Some(object) = value.as_object_mut() {
                    object.insert("available".into(), serde_json::Value::Bool(true));
                }
                value
            }
            Err(err) => serde_json::json!({ "available": false, "error": err.to_string() }),
        },
        None => serde_json::json!({
            "available": false,
            "error": state
                .discovery_error
                .clone()
                .unwrap_or_else(|| "discovery is disabled for this build".to_string()),
        }),
    }
}

#[tauri::command]
pub async fn discover(state: State<'_, Arc<AppState>>) -> Result<Vec<UiDevice>, String> {
    if let Some(discovery) = &state.discovery {
        let info = state.node.device_info();
        if let Err(err) = discovery.announce(&info).await {
            tracing::debug!("announce failed: {err}");
        }
    }
    Ok(state.device_list())
}

#[tauri::command]
#[cfg_attr(not(target_os = "android"), allow(unused_mut))]
pub async fn start_receiving(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    hotspot: Option<bool>,
) -> Result<UiConnection, String> {
    let server = state.server_addr.ok_or_else(|| {
        state
            .server_error
            .clone()
            .unwrap_or_else(|| "Fling's server is not running".into())
    })?;

    let mut host = AppState::local_ip();
    let mut ssid = String::new();
    let mut password = String::new();
    let mut hotspot_ready = false;
    let mut note = None;

    #[cfg(target_os = "android")]
    if hotspot.unwrap_or(true) {
        match crate::android::start_hotspot().await {
            Ok(info) => {
                tracing::info!(ssid = %info.ssid, ip = %info.host_ip, "hotspot ready");
                ssid = info.ssid;
                password = info.password;
                if !info.host_ip.is_empty() {
                    host = info.host_ip;
                }
                // The AP interface can get its address just after the
                // callback; re-read it so the QR always carries the hotspot
                // gateway and not the receiver's previous Wi-Fi IP.
                if let Ok(address) = crate::android::hotspot_address().await {
                    if !address.host_ip.is_empty() {
                        host = address.host_ip;
                    }
                    tracing::info!(
                        running = address.running,
                        host = %host,
                        "re-read hotspot address"
                    );
                }
                hotspot_ready = true;
            }
            Err(err) => {
                tracing::warn!("hotspot unavailable: {err}");
                note = Some(format!(
                    "Could not start a private hotspot ({err}). Using this Wi-Fi — both phones must be on the same network."
                ));
            }
        }
    }
    #[cfg(not(target_os = "android"))]
    let _ = hotspot;

    tracing::info!(
        qr_host = %host,
        port = server.port(),
        hotspot = hotspot_ready,
        "building receive QR"
    );
    let descriptor = ConnectionDescriptor::new(
        ssid,
        password,
        host,
        server.port(),
        state.node.fingerprint().to_string(),
        JOIN_TTL_SECS,
    )
    .map_err(|err| err.to_string())?;

    {
        let mut flow = state.connection.lock().unwrap();
        flow.reset();
        flow.start(descriptor.clone(), hotspot_ready)
            .map_err(|err| err.to_string())?;
        if hotspot_ready {
            // The OS already confirmed the AP before returning from the plugin.
            flow.hotspot_ready(std::time::Instant::now())
                .map_err(|err| err.to_string())?;
        }
    }
    *state.receiving.lock().unwrap() = Some(ReceiveState { descriptor });
    *state.receive_note.lock().unwrap() = note;
    let connection = state.connection_dto();
    let _ = app.emit("fling://connection", connection.clone());
    Ok(connection)
}

/// Join the hotspot advertised by a scanner's QR code.
///
/// Runs the Kotlin `WifiNetworkSpecifier` request (with
/// `NET_CAPABILITY_INTERNET` removed and `bindProcessToNetwork` on the joined
/// link) and resolves only after Android reports the network available, so
/// `connect_scanned` can dial the receiver straight afterwards without racing
/// the route. Blocks on that callback, which is why it is async.
#[tauri::command]
pub async fn connect_to_hotspot(
    state: State<'_, Arc<AppState>>,
    ssid: String,
    #[allow(unused_variables)] pass: String,
) -> Result<(), String> {
    #[cfg(target_os = "android")]
    {
        crate::android::join_hotspot(&ssid, &pass).await?;
        *state.joined_hotspot.lock().unwrap() = Some(ssid);
        Ok(())
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (&state, ssid, pass);
        Err("hotspot joining is only available in the Android app".into())
    }
}

/// Leave a hotspot joined while sending and restore the normal network.
#[tauri::command]
pub fn leave_hotspot(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    #[cfg(target_os = "android")]
    crate::android::leave_hotspot();
    state.joined_hotspot.lock().unwrap().take();
    Ok(())
}

/// Android 12+ state check. When `prompt` is true and something is off, opens
/// the matching system panel (Wi-Fi, internet/hotspot, or location) and reports
/// which state was missing. No-op outside Android.
#[tauri::command]
pub async fn check_network_state(
    mode: String,
    prompt: bool,
) -> Result<crate::dto::NetworkStatus, String> {
    #[cfg(target_os = "android")]
    {
        crate::android::check_network_state(&mode, prompt).await
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (mode, prompt);
        Ok(crate::dto::NetworkStatus {
            wifi_enabled: true,
            location_enabled: true,
            hotspot_active: false,
            prompted: false,
        })
    }
}

/// Turn a scanned QR payload into a direct peer. Discovery is not required:
/// the code carries the host address, pinned fingerprint and join token.
#[tauri::command]
pub async fn connect_scanned(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    payload: String,
) -> Result<UiDevice, String> {
    let descriptor = ConnectionDescriptor::parse(&payload, fling_core::qr::now_unix())
        .map_err(|err| err.to_string())?;

    // Candidate hosts for this connect attempt, in order. The QR host is
    // tried first. When the code carries hotspot credentials, the gateway of
    // the network we actually joined is authoritative: a receiver that still
    // had its old Wi-Fi IP when it rendered the code can put that stale address
    // in the QR, and that is exactly the client -> host failure. The classic
    // Android gateways are the last resort for older codes.
    // Only the Android hotspot fallbacks mutate this list.
    #[cfg_attr(not(target_os = "android"), allow(unused_mut))]
    let mut hosts = Vec::from([descriptor.host.clone()]);
    #[cfg(target_os = "android")]
    if !descriptor.ssid.is_empty() {
        if let Ok(gateway) = crate::android::network_gateway().await {
            if !gateway.is_empty() && !hosts.contains(&gateway) {
                tracing::info!(%gateway, qr_host = %descriptor.host, "using joined-hotspot gateway");
                hosts.insert(0, gateway);
            }
        }
        for gateway in ["192.168.43.1", "192.168.49.1"] {
            if !hosts.iter().any(|host| host == gateway) {
                hosts.push(gateway.to_string());
            }
        }
    }

    let mut info = DeviceInfo {
        alias: "Scanned device".into(),
        version: PROTOCOL_VERSION.into(),
        device_model: None,
        device_type: Some("mobile".into()),
        fingerprint: descriptor.fingerprint.clone(),
        port: Some(descriptor.port),
        protocol: Some(Protocol::Https),
        download: None,
        announce: None,
        pin: None,
        fling: None,
    };
    let mut connected: Option<std::net::SocketAddr> = None;
    let mut wrong_identity = false;
    'candidates: for (index, host) in hosts.iter().enumerate() {
        let addr: std::net::SocketAddr = match format!("{host}:{}", descriptor.port).parse() {
            Ok(addr) => addr,
            Err(_) => continue,
        };
        // The first candidate gets a second attempt: Android's routing can
        // lag a few hundred ms behind the "network available" callback.
        let attempts = if index == 0 { 2 } else { 1 };
        for attempt in 0..attempts {
            let client = PeerClient::new(host.clone(), descriptor.port, Protocol::Https)
                .map_err(|err| err.to_string())?
                .with_pinned_fingerprint(descriptor.fingerprint.clone())
                .with_join_token(descriptor.token.clone());
            tracing::info!(%host, attempt, "connecting to scanned device");
            match client.register(&state.node.device_info()).await {
                Ok(Some(remote)) if remote.fingerprint == descriptor.fingerprint => {
                    info = remote;
                    connected = Some(addr);
                    break 'candidates;
                }
                Ok(Some(_)) => {
                    // Something answered, but it is not the device in the QR.
                    tracing::warn!(%host, "scanned device answered with a different fingerprint");
                    wrong_identity = true;
                    break 'candidates;
                }
                Ok(None) => {
                    connected = Some(addr);
                    break 'candidates;
                }
                Err(err) => {
                    let retryable = matches!(
                        err,
                        fling_core::FlingError::Unreachable(_)
                            | fling_core::FlingError::Network(_)
                            | fling_core::FlingError::Tls(_)
                    );
                    tracing::warn!(%host, %err, "scanned connect attempt failed");
                    if !retryable {
                        break 'candidates;
                    }
                    if attempt + 1 < attempts {
                        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                    }
                }
            }
        }
    }
    let Some(addr) = connected else {
        return Err(if wrong_identity {
            "A different device answered. Show a fresh QR code and scan it again.".to_string()
        } else {
            "Could not reach device. Ensure you are connected to the same Wi-Fi or Hotspot."
                .to_string()
        });
    };

    state
        .join_tokens
        .lock()
        .unwrap()
        .insert(descriptor.fingerprint.clone(), descriptor.token);
    let device = UiDevice::from_info(&info, Some(addr));
    state
        .peers
        .lock()
        .unwrap()
        .insert(device.id.clone(), crate::state::PeerRecord { info, addr });
    let devices = state.device_list();
    let _ = app.emit("fling://devices", devices);
    Ok(device)
}

#[tauri::command]
pub async fn stop_receiving(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    #[cfg(target_os = "android")]
    crate::android::stop_hotspot().await;
    state.connection.lock().unwrap().reset();
    *state.receiving.lock().unwrap() = None;
    *state.receive_note.lock().unwrap() = None;
    let _ = app.emit("fling://connection", UiConnection::idle());
    Ok(())
}

#[tauri::command]
pub async fn send(
    state: State<'_, Arc<AppState>>,
    peer_id: String,
    paths: Vec<String>,
    join_token: Option<String>,
) -> Result<UiSendResult, String> {
    send_paths_with_token(&state, &peer_id, &paths, join_token)
}

/// Shared by the command and the two-instance integration test.
pub fn send_paths(
    state: &AppState,
    peer_id: &str,
    paths: &[String],
) -> Result<UiSendResult, String> {
    send_paths_with_token(state, peer_id, paths, None)
}

pub fn send_paths_with_token(
    state: &AppState,
    peer_id: &str,
    paths: &[String],
    join_token: Option<String>,
) -> Result<UiSendResult, String> {
    if paths.is_empty() {
        return Err("choose at least one file".into());
    }
    let peer = state
        .peer(peer_id)
        .ok_or_else(|| "device is no longer nearby".to_string())?;

    let mut files: Vec<SendFile> = Vec::new();
    for path in paths {
        let path = AppState::expand_path(path);
        let path = Path::new(&path);
        if path.is_dir() {
            files.extend(collect_folder(path).map_err(|err| err.to_string())?);
        } else {
            files.push(SendFile::new(path).map_err(|err| err.to_string())?);
        }
    }
    if files.is_empty() {
        return Err("the selection contains no files".into());
    }

    let join_token = join_token.or_else(|| state.join_tokens.lock().unwrap().get(peer_id).cloned());
    let session_id = state
        .orchestrator
        .send_with_join_token(
            peer.info.clone(),
            peer.addr,
            files.clone(),
            SendOptions::default(),
            join_token,
        )
        .map_err(|err| err.to_string())?;

    state.outbound.lock().unwrap().insert(
        session_id.clone(),
        crate::state::OutboundMeta {
            peer_alias: peer.info.alias.clone(),
            peer_fingerprint: peer.info.fingerprint.clone(),
            files: files.clone(),
        },
    );

    let ui_peer = UiDevice::from_info(&peer.info, Some(peer.addr));
    let transfer = UiTransfer {
        id: session_id.clone(),
        direction: "send".into(),
        peer: ui_peer,
        files: files
            .iter()
            .enumerate()
            .map(|(index, file)| UiTransferFile {
                id: format!("out-{index}"),
                name: file.name.clone(),
                size: std::fs::metadata(&file.path)
                    .map(|meta| meta.len())
                    .unwrap_or(0),
                transferred: 0,
                status: "queued".into(),
            })
            .collect(),
        status: "active".into(),
        bytes_per_second: 0,
        started_at: crate::dto::now_millis(),
    };
    Ok(UiSendResult {
        session_id,
        transfer,
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiPickedFile {
    pub name: String,
    pub size: u64,
    pub path: String,
}

/// Android's system picker returns `content://` URIs, which cannot be opened
/// with `std::fs`. Copy the selected stream into the app cache and hand the
/// native transfer core a real path.
#[cfg(target_os = "android")]
fn materialize_picked_file(app: &AppHandle, file_path: FilePath) -> Result<PathBuf, String> {
    let url = match file_path {
        FilePath::Path(path) => return Ok(path),
        FilePath::Url(url) => url,
    };
    let cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|err| err.to_string())?
        .join("picked");
    std::fs::create_dir_all(&cache_dir).map_err(|err| err.to_string())?;

    let raw_name = url
        .path_segments()
        .and_then(|mut parts| parts.next_back())
        .unwrap_or("picked-file")
        .replace("%3A", ":")
        .replace("%2F", "/")
        .replace("%2f", "/");
    let name = raw_name
        .rsplit(['/', ':'])
        .next()
        .filter(|name| !name.is_empty() && *name != "document")
        .unwrap_or("picked-file");

    let mut source = {
        let mut options = OpenOptions::new();
        options.read(true);
        app.fs()
            .open(tauri_plugin_fs::FilePath::Url(url), options)
            .map_err(|err| format!("Could not open the selected file: {err}"))?
    };
    let mut destination = cache_dir.join(name);
    let mut counter = 1;
    while destination.exists() {
        let path = Path::new(name);
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("picked");
        let extension = path.extension().and_then(|s| s.to_str());
        let candidate = match extension {
            Some(ext) => format!("{stem}-{counter}.{ext}"),
            None => format!("{stem}-{counter}"),
        };
        destination = cache_dir.join(candidate);
        counter += 1;
    }
    let mut output = std::fs::File::create(&destination).map_err(|err| err.to_string())?;
    std::io::copy(&mut source, &mut output).map_err(|err| err.to_string())?;
    Ok(destination)
}

#[cfg(not(target_os = "android"))]
fn materialize_picked_file(_app: &AppHandle, file_path: FilePath) -> Result<PathBuf, String> {
    file_path
        .into_path()
        .map_err(|_| "the picker returned an unsupported path".to_string())
}

/// Native file picker. Returns paths *and* metadata so the UI never has to
/// guess a size or ask the filesystem itself.
#[tauri::command]
pub async fn pick_files(app: AppHandle) -> Result<Vec<UiPickedFile>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_files(move |paths| {
        let _ = tx.send(paths);
    });
    let paths = rx
        .await
        .map_err(|_| "file picker closed".to_string())?
        .unwrap_or_default();
    let mut picked = Vec::new();
    let mut last_error = None;
    for file_path in paths {
        let path = match materialize_picked_file(&app, file_path) {
            Ok(path) => path,
            Err(err) => {
                last_error = Some(err);
                continue;
            }
        };
        let Ok(meta) = std::fs::metadata(&path) else {
            last_error = Some(format!("Could not read {}", path.display()));
            continue;
        };
        if !meta.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        picked.push(UiPickedFile {
            name: name.to_string(),
            size: meta.len(),
            path: path.display().to_string(),
        });
    }
    if picked.is_empty() {
        if let Some(err) = last_error {
            return Err(err);
        }
    }
    Ok(picked)
}

/// Native folder picker used by the sync screen. The dialog plugin only
/// implements folder selection on desktop; Android uses SAF through the
/// system picker, which is not wired yet.
#[cfg(not(target_os = "android"))]
#[tauri::command]
pub async fn pick_folder(app: AppHandle) -> Result<Option<String>, String> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().pick_folder(move |path| {
        let _ = tx.send(path);
    });
    let path = rx.await.map_err(|_| "folder picker closed".to_string())?;
    Ok(path
        .and_then(|file_path| file_path.into_path().ok())
        .map(|path| path.display().to_string()))
}

#[cfg(target_os = "android")]
#[tauri::command]
pub async fn pick_folder(_app: AppHandle) -> Result<Option<String>, String> {
    Err("folder picking is not available on Android yet".to_string())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiFsRoot {
    id: String,
    label: String,
    path: String,
    storage: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UiFsEntry {
    id: String,
    name: String,
    path: String,
    kind: String,
    size: u64,
    modified: u64,
    hidden: bool,
    child_count: Option<u64>,
    duration_secs: Option<u64>,
}

#[cfg(not(target_os = "android"))]
fn home_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from))
        .ok_or_else(|| "cannot locate the home folder".to_string())
}

/// Root of user-visible storage.
///
/// Android processes have no `HOME`, so the old `home_dir()` path made the
/// file browser fail before it listed anything. Prefer shared storage when it
/// is actually readable, then fall back to the app's private data dir (where
/// received files live), which needs no permission at all.
fn storage_base(app: &AppHandle) -> Result<PathBuf, String> {
    #[cfg(target_os = "android")]
    {
        for candidate in ["/storage/emulated/0", "/sdcard"] {
            let path = PathBuf::from(candidate);
            if path.is_dir() {
                return Ok(path);
            }
        }
        return app.path().app_data_dir().map_err(|err| err.to_string());
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = app;
        home_dir()
    }
}

fn file_kind(name: &str, is_dir: bool) -> &'static str {
    if is_dir {
        return "folder";
    }
    let ext = name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "svg" => "image",
        "mp4" | "mkv" | "mov" | "webm" | "avi" => "video",
        "mp3" | "wav" | "flac" | "m4a" | "ogg" | "opus" => "audio",
        "pdf" => "pdf",
        "doc" | "docx" => "doc",
        "xls" | "xlsx" => "sheet",
        "ppt" | "pptx" => "slide",
        "txt" | "md" | "rtf" => "text",
        "zip" | "rar" | "7z" | "tar" | "gz" => "archive",
        "apk" => "apk",
        "js" | "ts" | "tsx" | "rs" | "py" | "json" | "html" | "css" | "sh" => "code",
        _ => "other",
    }
}

fn fs_entry(path: &Path) -> Option<UiFsEntry> {
    let meta = path.metadata().ok()?;
    let name = path.file_name()?.to_string_lossy().to_string();
    let is_dir = meta.is_dir();
    let child_count = if is_dir {
        std::fs::read_dir(path)
            .ok()
            .map(|entries| entries.filter_map(|entry| entry.ok()).take(50_000).count() as u64)
    } else {
        None
    };
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let path_text = path.to_string_lossy().to_string();
    Some(UiFsEntry {
        id: path_text.clone(),
        name: name.clone(),
        path: path_text,
        kind: file_kind(&name, is_dir).to_string(),
        size: if is_dir { 0 } else { meta.len() },
        modified,
        hidden: name.starts_with('.'),
        child_count,
        duration_secs: None,
    })
}

#[tauri::command]
pub async fn list_roots(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<UiFsRoot>, String> {
    let home = storage_base(&app)?;
    #[cfg(target_os = "android")]
    let shared_storage = home == Path::new("/storage/emulated/0") || home == Path::new("/sdcard");
    #[cfg(not(target_os = "android"))]
    let shared_storage = true;
    let mut roots = vec![UiFsRoot {
        id: home.to_string_lossy().to_string(),
        label: if shared_storage {
            "Internal Storage".to_string()
        } else {
            // Android without shared-storage access still gets a usable root.
            "Fling storage".to_string()
        },
        path: home.to_string_lossy().to_string(),
        storage: "internal".to_string(),
    }];
    for (label, rel) in [
        ("Downloads", "Download"),
        ("DCIM", "DCIM"),
        ("Documents", "Documents"),
        ("Pictures", "Pictures"),
        ("Music", "Music"),
        ("Videos", "Movies"),
    ] {
        let path = home.join(rel);
        let folder = if path.is_dir() {
            path
        } else {
            home.join(label)
        };
        if folder.is_dir() {
            roots.push(UiFsRoot {
                id: folder.to_string_lossy().to_string(),
                label: label.to_string(),
                path: folder.to_string_lossy().to_string(),
                storage: "quick".to_string(),
            });
        }
    }
    // Received files land in the app data dir, not the home folder. Expose it
    // explicitly, otherwise they are invisible in the browser on every OS.
    let received = state.node.config.download_dir.clone();
    if received.is_dir() {
        roots.push(UiFsRoot {
            id: received.to_string_lossy().to_string(),
            label: "Received files".to_string(),
            path: received.to_string_lossy().to_string(),
            storage: "quick".to_string(),
        });
    }
    // Android receives into public Download/Fling. Expose it explicitly even
    // when the app fell back to private storage this run, so the browser shows
    // the folder users will find in their file manager.
    #[cfg(target_os = "android")]
    if let Some(public) = fling_core::storage::android_public_root() {
        if public.is_dir() && public != received {
            roots.push(UiFsRoot {
                id: public.to_string_lossy().to_string(),
                label: "Fling downloads".to_string(),
                path: public.to_string_lossy().to_string(),
                storage: "quick".to_string(),
            });
        }
    }
    #[cfg(windows)]
    {
        for letter in b'A'..=b'Z' {
            let drive = format!("{}:\\", letter as char);
            let path = PathBuf::from(&drive);
            if path.exists() {
                roots.push(UiFsRoot {
                    id: drive.clone(),
                    label: format!("{} drive", letter as char),
                    path: drive,
                    storage: if letter == b'C' { "internal" } else { "sd" }.to_string(),
                });
            }
        }
    }
    #[cfg(target_os = "linux")]
    for base in ["/media", "/run/media"] {
        let Ok(entries) = std::fs::read_dir(base) else {
            continue;
        };
        for entry in entries.flatten().take(4) {
            let path = entry.path();
            if path.is_dir() {
                roots.push(UiFsRoot {
                    id: path.to_string_lossy().to_string(),
                    label: entry.file_name().to_string_lossy().to_string(),
                    path: path.to_string_lossy().to_string(),
                    storage: "sd".to_string(),
                });
            }
        }
    }
    Ok(roots)
}

#[tauri::command]
pub async fn list_directory(path: String) -> Result<Vec<UiFsEntry>, String> {
    let dir = PathBuf::from(&path);
    if !dir.is_dir() {
        return Err(format!("{path} is not a folder"));
    }
    let entries = std::fs::read_dir(&dir).map_err(|err| {
        format!(
            "Could not open {path}: {err}. If this is shared storage, allow photo/media access \
             in Android Settings; received files stay available under \"Received files\"."
        )
    })?;
    let mut out: Vec<UiFsEntry> = entries
        .filter_map(|entry| entry.ok())
        .filter_map(|entry| fs_entry(&entry.path()))
        .collect();
    out.sort_by(|a, b| {
        let folder_order = (a.kind == "folder").cmp(&(b.kind == "folder"));
        folder_order
            .reverse()
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    out.truncate(20_000);
    Ok(out)
}

fn collect_media(dir: &Path, wanted: &[&str], depth: u8, out: &mut Vec<UiFsEntry>) {
    if depth == 0 || out.len() >= 4_000 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= 4_000 {
            return;
        }
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            collect_media(&path, wanted, depth - 1, out);
            continue;
        }
        let ext = name
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        if wanted.contains(&ext.as_str()) {
            if let Some(item) = fs_entry(&path) {
                out.push(item);
            }
        }
    }
}

#[tauri::command]
pub async fn list_media(app: AppHandle, kind: String) -> Result<Vec<UiFsEntry>, String> {
    let home = storage_base(&app)?;
    let (dirs, extensions): (Vec<&str>, Vec<&str>) = match kind.as_str() {
        "apps" => (vec!["Downloads"], vec!["apk"]),
        "photos" => (
            vec!["Pictures", "DCIM"],
            vec!["jpg", "jpeg", "png", "gif", "webp", "heic", "svg"],
        ),
        "videos" => (
            vec!["Videos", "Movies", "DCIM"],
            vec!["mp4", "mkv", "mov", "webm", "avi"],
        ),
        "music" => (
            vec!["Music"],
            vec!["mp3", "wav", "flac", "m4a", "ogg", "opus"],
        ),
        _ => return Err("unknown media tab".to_string()),
    };
    let mut out = Vec::new();
    for dir in dirs {
        let path = home.join(dir);
        if path.is_dir() {
            collect_media(&path, &extensions, 6, &mut out);
        }
    }
    // Received photos/videos live under Download/Fling/<category>; include them
    // in the matching tab so a transfer is visible there too.
    #[cfg(target_os = "android")]
    if let Some(root) = fling_core::storage::android_public_root() {
        let category = match kind.as_str() {
            "photos" => Some("Images"),
            "videos" => Some("Videos"),
            "music" => Some("Audio"),
            _ => None,
        };
        if let Some(category) = category {
            let path = root.join(category);
            if path.is_dir() {
                collect_media(&path, &extensions, 3, &mut out);
            }
        }
    }
    out.sort_by_key(|item| std::cmp::Reverse(item.modified));
    Ok(out)
}

#[tauri::command]
pub async fn open_path(path: String) -> Result<bool, String> {
    let target = PathBuf::from(&path);
    if !target.exists() {
        return Err("that file no longer exists".to_string());
    }
    #[cfg(target_os = "linux")]
    let result = std::process::Command::new("xdg-open").arg(&target).spawn();
    #[cfg(target_os = "macos")]
    let result = std::process::Command::new("open").arg(&target).spawn();
    #[cfg(windows)]
    let result = std::process::Command::new("explorer").arg(&target).spawn();
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    let result: std::io::Result<std::process::Child> = Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "opening a path is not implemented on this platform",
    ));
    result.map(|_| true).map_err(|err| err.to_string())
}

#[tauri::command]
pub async fn pause_transfer(state: State<'_, Arc<AppState>>, id: String) -> Result<bool, String> {
    Ok(state.orchestrator.pause(&id))
}

#[tauri::command]
pub async fn resume_transfer(state: State<'_, Arc<AppState>>, id: String) -> Result<bool, String> {
    Ok(state.orchestrator.resume(&id))
}

#[tauri::command]
pub async fn cancel_transfer(state: State<'_, Arc<AppState>>, id: String) -> Result<bool, String> {
    Ok(state.orchestrator.cancel(&id).await)
}

#[tauri::command]
pub async fn respond_to_request(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    id: String,
    accept: bool,
) -> Result<bool, String> {
    let pending = state.pending.lock().unwrap().remove(&id);
    let Some(pending) = pending else {
        return Err("request expired".into());
    };
    if accept {
        for (file_id, file) in &pending.files {
            state.inbound_meta.lock().unwrap().insert(
                file_id.clone(),
                crate::state::InboundMeta {
                    peer_alias: pending.info.alias.clone(),
                    peer_fingerprint: pending.info.fingerprint.clone(),
                    file_name: file.file_name.clone(),
                    size: file.size,
                },
            );
        }
    }
    let answered = state.node.respond(&id, accept);
    if !answered {
        return Err("request already answered or expired".into());
    }
    let _ = app.emit("fling://incoming-resolved", id);
    Ok(true)
}

#[tauri::command]
pub async fn history(state: State<'_, Arc<AppState>>) -> Result<Vec<UiHistoryEntry>, String> {
    Ok(state.history_entries())
}

#[tauri::command]
pub async fn clear_history(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state
        .history
        .lock()
        .unwrap()
        .clear()
        .map_err(|err| err.to_string())?;
    let _ = app.emit("fling://history", Vec::<UiHistoryEntry>::new());
    Ok(())
}

#[tauri::command]
pub async fn get_settings(state: State<'_, Arc<AppState>>) -> Result<Settings, String> {
    Ok(state.settings.lock().unwrap().clone())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveSettingsResult {
    pub settings: Settings,
    /// The node identity/config is immutable while running; a new alias is
    /// picked up on the next launch.
    pub restart_required: bool,
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    settings: Settings,
) -> Result<SaveSettingsResult, String> {
    let mut settings = settings;
    settings.validate().map_err(|err| err.to_string())?;
    let previous_alias = state.settings.lock().unwrap().alias.clone();
    settings
        .save(&state.data_dir)
        .map_err(|err| err.to_string())?;
    let restart_required = previous_alias != settings.alias;
    *state.settings.lock().unwrap() = settings.clone();
    if restart_required {
        let _ = app.emit(
            "fling://error",
            "Device name saved. Restart Fling to advertise the new name.",
        );
    }
    Ok(SaveSettingsResult {
        settings,
        restart_required,
    })
}

#[tauri::command]
pub async fn plan_sync(
    state: State<'_, Arc<AppState>>,
    peer_id: String,
    folder: String,
    policy: ConflictPolicy,
    metered: bool,
) -> Result<UiSyncPlan, String> {
    let plan = state.build_plan(&peer_id, &folder, policy, metered).await?;
    let dto = UiSyncPlan::from(plan.clone());
    *state.sync_plan.lock().unwrap() = Some(plan);
    Ok(dto)
}

#[tauri::command]
pub async fn start_sync(
    state: State<'_, Arc<AppState>>,
    peer_id: String,
    folder: String,
    policy: ConflictPolicy,
    metered: bool,
) -> Result<UiSendResult, String> {
    let root_name = fling_core::sync::sync_root_name(&AppState::expand_path(&folder))
        .map_err(|e| e.to_string())?;
    let plan = state.build_plan(&peer_id, &folder, policy, metered).await?;
    if plan.status() == fling_core::SyncStatus::Blocked {
        return Err(plan
            .blocked
            .map(|reason| reason.to_string())
            .unwrap_or_else(|| "sync is blocked".into()));
    }
    let files = plan.send_files();
    if files.is_empty() {
        return Err("everything is already up to date".into());
    }
    let peer = state
        .peer(&peer_id)
        .ok_or_else(|| "choose a sync target first".to_string())?;
    let session_id = state
        .orchestrator
        .send_with_join_token(
            peer.info.clone(),
            peer.addr,
            files.clone(),
            fling_core::transfer::SendOptions {
                sync_root: Some(root_name),
                ..Default::default()
            },
            None,
        )
        .map_err(|err| err.to_string())?;
    state.outbound.lock().unwrap().insert(
        session_id.clone(),
        crate::state::OutboundMeta {
            peer_alias: peer.info.alias.clone(),
            peer_fingerprint: peer.info.fingerprint.clone(),
            files: files.clone(),
        },
    );
    let ui_peer = UiDevice::from_info(&peer.info, Some(peer.addr));
    Ok(UiSendResult {
        session_id: session_id.clone(),
        transfer: UiTransfer {
            id: session_id,
            direction: "send".into(),
            peer: ui_peer,
            files: files
                .iter()
                .map(|file| UiTransferFile {
                    id: file.name.clone(),
                    name: file.name.clone(),
                    size: 0,
                    transferred: 0,
                    status: "queued".into(),
                })
                .collect(),
            status: "active".into(),
            bytes_per_second: 0,
            started_at: crate::dto::now_millis(),
        },
    })
}

/// Record a sent file when the orchestrator reports it. Kept here so the event
/// forwarder and tests share one path.
pub fn record_outgoing(state: &AppState, session_id: &str, file_name: &str) {
    let meta = state.outbound.lock().unwrap().get(session_id).cloned();
    let Some(meta) = meta else {
        return;
    };
    let Some(file) = meta.files.iter().find(|file| file.name == file_name) else {
        return;
    };
    let size = std::fs::metadata(&file.path).map(|m| m.len()).unwrap_or(0);
    state.record_history(
        TransferDirection::Sent,
        &meta.peer_alias,
        &meta.peer_fingerprint,
        file_name,
        size,
        TransferStatus::Completed,
    );
}
