//! Two full shell instances in one process: receiver auto-accepts, sender uses
//! the same `send_paths` function the Tauri command calls. Real TLS, real
//! bytes, real SQLite/settings directories on disk.

use std::path::{Path, PathBuf};
use std::time::Duration;

use fling_core::SessionState;
use fling_desktop_lib::commands::send_paths;
use fling_desktop_lib::state::{AppState, PeerRecord};

fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(root).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_file(&path, name) {
                return Some(found);
            }
        } else if path.file_name().and_then(|n| n.to_str()) == Some(name) {
            return Some(path);
        }
    }
    None
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn two_local_shell_instances_complete_a_transfer() {
    let receiver_dir = tempfile::tempdir().unwrap();
    let sender_dir = tempfile::tempdir().unwrap();

    let receiver = AppState::build(receiver_dir.path().to_path_buf(), 0, None, true)
        .await
        .expect("receiver shell");
    let sender = AppState::build(sender_dir.path().to_path_buf(), 0, None, true)
        .await
        .expect("sender shell");

    let bound = receiver.server_addr.expect("receiver bound");
    let receiver_addr = std::net::SocketAddr::from(([127, 0, 0, 1], bound.port()));
    let mut peer_info = receiver.node.device_info();
    peer_info.port = Some(receiver_addr.port());
    sender.peers.lock().unwrap().insert(
        peer_info.fingerprint.clone(),
        PeerRecord {
            info: peer_info.clone(),
            addr: receiver_addr,
        },
    );

    let payload: Vec<u8> = (0..1024 * 1024).map(|i| (i % 251) as u8).collect();
    let source = sender_dir.path().join("shell-roundtrip.bin");
    std::fs::write(&source, &payload).unwrap();

    let started = send_paths(
        &sender,
        &peer_info.fingerprint,
        &[source.display().to_string()],
    )
    .expect("send starts");

    let state = sender
        .orchestrator
        .wait(&started.session_id, Duration::from_secs(60))
        .await
        .expect("session snapshot");
    assert_eq!(
        state,
        SessionState::Done,
        "sessions: {:?}",
        sender.orchestrator.sessions()
    );

    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let received = loop {
        if let Some(path) = find_file(&receiver.data_dir.join("downloads"), "shell-roundtrip.bin") {
            break path;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "received file never appeared under {:?}",
            receiver.data_dir.join("downloads")
        );
        tokio::time::sleep(Duration::from_millis(25)).await;
    };
    assert_eq!(std::fs::read(received).unwrap(), payload);

    // The shell created its own persisted state in both temp profiles.
    assert!(receiver.data_dir.join("identity.json").exists());
    assert!(receiver.data_dir.join("history.db").exists());
    assert!(receiver.data_dir.join("settings.json").exists());
}
