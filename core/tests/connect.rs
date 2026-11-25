//! Stage 3/4 integration: a QR descriptor parsed from its wire payload drives a
//! real pinned TLS transfer, and a sync plan sends only changed files.
//!
//! Hotspot creation itself needs Android/Windows hardware and is not exercised
//! here; the flow is driven through its `hotspot_ready` transition to prove the
//! state machine and descriptor survive to the transfer.

use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fling_core::qr::now_unix;
use fling_core::sync::{scan_folder, IgnoreRules, RemoteFile};
use fling_core::transfer::SendFile;
use fling_core::{
    ConflictPolicy, ConnectionDescriptor, ConnectionFlow, Node, NodeConfig, Orchestrator,
    SendOptions, SessionState, SyncPlan, SyncStatus,
};
use sha2::{Digest, Sha256};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn make_node(dir: &Path, alias: &str, port: u16) -> Arc<Node> {
    let mut config = NodeConfig::default()
        .with_alias(alias)
        .with_dirs(dir)
        .with_port(port);
    config.bind_addr = SocketAddr::from(([127, 0, 0, 1], port));
    config.auto_accept = true;
    Node::new(config).unwrap().into()
}

async fn spawn(node: &Arc<Node>) -> u16 {
    fling_core::serve(node.clone())
        .await
        .unwrap()
        .local_addr
        .port()
}

fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    fn walk(dir: &Path, name: &str, out: &mut Option<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, name, out);
            } else if path.file_name().and_then(|n| n.to_str()) == Some(name) {
                *out = Some(path);
            }
        }
    }
    let mut found = None;
    walk(root, name, &mut found);
    found
}

async fn wait_file(root: &Path, name: &str) -> PathBuf {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        if let Some(path) = find_file(root, name) {
            return path;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("file {name} never appeared under {}", root.display());
}

fn write_random(path: &Path, len: usize) -> String {
    use rand::RngCore;
    let mut data = vec![0u8; len];
    rand::thread_rng().fill_bytes(&mut data);
    std::fs::write(path, &data).unwrap();
    let mut hasher = Sha256::new();
    hasher.update(&data);
    hex::encode(hasher.finalize())
}

fn sha(path: &Path) -> String {
    let data = std::fs::read(path).unwrap();
    let mut hasher = Sha256::new();
    hasher.update(&data);
    hex::encode(hasher.finalize())
}

#[tokio::test]
async fn qr_descriptor_drives_a_pinned_transfer() {
    let src_dir = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let send_dir = tempfile::tempdir().unwrap();
    let receiver = make_node(dst_dir.path(), "Receiver", free_port());
    let port = spawn(&receiver).await;
    let sender = make_node(send_dir.path(), "Sender", free_port());
    let orch = Orchestrator::new(sender.clone());

    // What the host puts in the QR code.
    let descriptor = ConnectionDescriptor::new(
        "Fling-QR-Test",
        "correct horse battery",
        "127.0.0.1",
        port,
        receiver.fingerprint().to_string(),
        300,
    )
    .unwrap();
    let payload = descriptor.to_payload().unwrap();

    // What the joining device gets after scanning.
    let scanned = ConnectionDescriptor::parse(&payload, now_unix()).unwrap();
    assert_eq!(scanned, descriptor);
    assert_eq!(scanned.fingerprint, receiver.fingerprint());

    // A scanned descriptor that was edited in transit is rejected before any
    // network action.
    let mut tampered = payload.clone().into_bytes();
    let index = "fling://connect/".len() + 5;
    tampered[index] = if tampered[index] == b'A' { b'B' } else { b'A' };
    assert!(
        ConnectionDescriptor::parse(std::str::from_utf8(&tampered).unwrap(), now_unix()).is_err()
    );

    // Host side: hotspot "comes up", peer count tracks the connection.
    let mut flow = ConnectionFlow::with_default_timeout();
    flow.start(descriptor.clone(), true).unwrap();
    let started = Instant::now();
    flow.hotspot_ready(started).unwrap();
    assert_eq!(flow.peer_joined().unwrap(), 1);
    assert_eq!(flow.qr_payload().unwrap().unwrap(), payload);

    let file = src_dir.path().join("qr-payload.bin");
    let digest = write_random(&file, 2 * 1024 * 1024);
    let mut peer = receiver.device_info();
    // Route exactly as the QR says: host address, port and pinned fingerprint.
    peer.port = Some(scanned.port);
    peer.fingerprint = scanned.fingerprint.clone();
    let id = orch
        .send(
            peer,
            SocketAddr::from(([127, 0, 0, 1], scanned.port)),
            vec![SendFile::new(&file).unwrap()],
            SendOptions {
                parallelism: 4,
                chunk_size: 256 * 1024,
                ..Default::default()
            },
        )
        .unwrap();
    let state = orch.wait(&id, Duration::from_secs(60)).await.unwrap();
    assert_eq!(state, SessionState::Done, "snapshot: {:?}", orch.sessions());
    assert_eq!(
        sha(&wait_file(dst_dir.path(), "qr-payload.bin").await),
        digest
    );

    assert_eq!(flow.peer_left(started).unwrap(), 0);
    assert_eq!(flow.stage(), fling_core::ConnectionStage::WaitingForPeers);
    assert!(flow.tick(started + Duration::from_secs(179)).is_none());
    assert!(flow.tick(started + Duration::from_secs(181)).is_some());
    assert!(flow.descriptor().unwrap().ssid.is_empty());
}

#[tokio::test]
async fn sync_plan_sends_changed_files_and_renames_conflicts() {
    let src_dir = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let send_dir = tempfile::tempdir().unwrap();
    std::fs::write(src_dir.path().join("same.txt"), b"unchanged").unwrap();
    std::fs::write(src_dir.path().join("changed.txt"), b"fresh contents").unwrap();

    let local = scan_folder(src_dir.path(), &IgnoreRules::default()).unwrap();
    // The receiver already has `same.txt` byte-for-byte (same size/mtime) and a
    // different `changed.txt`; the latter becomes a rename conflict.
    let same = local
        .iter()
        .find(|f| f.relative_path == "same.txt")
        .unwrap()
        .clone();
    let changed = local
        .iter()
        .find(|f| f.relative_path == "changed.txt")
        .unwrap()
        .clone();
    let remote = vec![
        same,
        RemoteFile {
            relative_path: "changed.txt".into(),
            size: changed.size + 1,
            modified_unix: changed.modified_unix,
        },
    ];
    let plan = SyncPlan::build(src_dir.path(), &local, &remote, ConflictPolicy::Rename);
    assert_eq!(plan.status(), SyncStatus::Pending);
    assert_eq!(plan.files_to_send().count(), 1);
    assert_eq!(plan.skipped_conflicts(), 0);
    let changed_entry = plan
        .entries
        .iter()
        .find(|e| e.relative_path == "changed.txt")
        .unwrap();
    assert_eq!(changed_entry.target_path, "changed (1).txt");
    let same_entry = plan
        .entries
        .iter()
        .find(|e| e.relative_path == "same.txt")
        .unwrap();
    assert_eq!(same_entry.action, fling_core::sync::SyncAction::Same);

    let receiver = make_node(dst_dir.path(), "Receiver", free_port());
    let port = spawn(&receiver).await;
    let sender = make_node(send_dir.path(), "Sender", free_port());
    let orch = Orchestrator::new(sender.clone());
    let id = orch
        .send(
            receiver.device_info(),
            SocketAddr::from(([127, 0, 0, 1], port)),
            plan.send_files(),
            SendOptions {
                parallelism: 2,
                chunk_size: 256 * 1024,
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(
        orch.wait(&id, Duration::from_secs(60)).await.unwrap(),
        SessionState::Done
    );

    let renamed = wait_file(dst_dir.path(), "changed (1).txt").await;
    assert_eq!(std::fs::read(&renamed).unwrap(), b"fresh contents");
    // The unchanged file was not re-sent.
    assert!(find_file(dst_dir.path(), "same.txt").is_none());
    assert!(find_file(dst_dir.path(), "changed.txt").is_none());
}
