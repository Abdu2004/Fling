//! Stage 2 integration tests: parallel chunks, resume, multi-recipient,
//! pause/cancel, folder structure. Real TLS servers, real bytes.

use std::net::{SocketAddr, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use fling_core::transfer::SendFile;
use fling_core::{Node, NodeConfig, Orchestrator, SendOptions, SessionState};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener as TokioListener, TcpStream};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn make_node(dir: &Path, alias: &str, port: u16, auto: bool) -> Arc<Node> {
    let mut config = NodeConfig::default()
        .with_alias(alias)
        .with_dirs(dir)
        .with_port(port);
    config.bind_addr = SocketAddr::from(([127, 0, 0, 1], port));
    config.auto_accept = auto;
    Node::new(config).unwrap().into()
}

async fn spawn(node: &Arc<Node>) -> u16 {
    fling_core::serve(node.clone())
        .await
        .unwrap()
        .local_addr
        .port()
}

fn sha(path: &Path) -> String {
    let mut f = std::fs::File::open(path).unwrap();
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        use std::io::Read;
        let n = f.read(&mut buf).unwrap();
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    hex::encode(h.finalize())
}

fn find_file(root: &Path, name: &str) -> Option<PathBuf> {
    fn walk(dir: &Path, name: &str, out: &mut Option<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, name, out);
            } else if p.file_name().and_then(|n| n.to_str()) == Some(name) {
                *out = Some(p);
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
        if let Some(p) = find_file(root, name) {
            return p;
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
    let mut h = Sha256::new();
    h.update(&data);
    hex::encode(h.finalize())
}

/// TCP proxy that kills the first connection once `limit` bytes flow through.
struct FlakyProxy {
    port: u16,
    killed: Arc<AtomicBool>,
}

async fn start_flaky_proxy(upstream: u16, limit: usize) -> FlakyProxy {
    let listener = TokioListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let counter = Arc::new(AtomicUsize::new(0));
    let killed = Arc::new(AtomicBool::new(false));
    let killed2 = killed.clone();
    tokio::spawn(async move {
        loop {
            let Ok((client, _)) = listener.accept().await else {
                break;
            };
            let counter = counter.clone();
            let killed = killed2.clone();
            tokio::spawn(async move {
                let Ok(server) = TcpStream::connect(("127.0.0.1", upstream)).await else {
                    return;
                };
                let (cr, cw) = client.into_split();
                let (sr, sw) = server.into_split();
                let k1 = killed.clone();
                let k2 = killed.clone();
                let c1 = counter.clone();
                let c2 = counter.clone();
                tokio::spawn(pump(cr, sw, c1, limit, k1));
                tokio::spawn(pump(sr, cw, c2, limit, k2));
            });
        }
    });
    FlakyProxy { port, killed }
}

async fn pump(
    mut r: impl AsyncReadExt + Unpin,
    mut w: impl AsyncWriteExt + Unpin,
    counter: Arc<AtomicUsize>,
    limit: usize,
    killed: Arc<AtomicBool>,
) {
    let mut buf = vec![0u8; 16 * 1024];
    while let Ok(n) = r.read(&mut buf).await {
        if n == 0 {
            break;
        }
        let total = counter.fetch_add(n, Ordering::SeqCst) + n;
        if !killed.load(Ordering::SeqCst) && total > limit {
            killed.store(true, Ordering::SeqCst);
            break; // drop both halves -> TLS connection dies
        }
        if w.write_all(&buf[..n]).await.is_err() {
            break;
        }
    }
    let _ = w.shutdown().await;
}

#[tokio::test]
async fn parallel_fast_transfer_matches_hash() {
    let src_dir = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let send_dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let receiver = make_node(dst_dir.path(), "Receiver", port, true);
    spawn(&receiver).await;
    let sender = make_node(send_dir.path(), "Sender", free_port(), true);
    let orch = Orchestrator::new(sender.clone());

    let file = src_dir.path().join("big.bin");
    let digest = write_random(&file, 16 * 1024 * 1024);
    let id = orch
        .send(
            receiver.device_info(),
            SocketAddr::from(([127, 0, 0, 1], port)),
            vec![SendFile::new(&file).unwrap()],
            SendOptions {
                parallelism: 4,
                chunk_size: 512 * 1024,
                ..Default::default()
            },
        )
        .unwrap();
    let state = orch.wait(&id, Duration::from_secs(60)).await.unwrap();
    assert_eq!(state, SessionState::Done, "snapshot: {:?}", orch.sessions());
    let received = wait_file(dst_dir.path(), "big.bin").await;
    assert_eq!(sha(&received), digest);
}

#[tokio::test]
async fn orchestrator_forwards_the_join_token() {
    const TOKEN: &str = "0123456789abcdef0123456789abcdef";
    let src_dir = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let send_dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let mut config = NodeConfig::default()
        .with_alias("Locked")
        .with_dirs(dst_dir.path())
        .with_port(port)
        .with_join_token(TOKEN);
    config.bind_addr = SocketAddr::from(([127, 0, 0, 1], port));
    config.auto_accept = true;
    let receiver: Arc<Node> = Node::new(config).unwrap().into();
    spawn(&receiver).await;
    let sender = make_node(send_dir.path(), "Sender", free_port(), true);
    let orch = Orchestrator::new(sender.clone());

    let file = src_dir.path().join("token.bin");
    let digest = write_random(&file, 256 * 1024);
    let peer = receiver.device_info();
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let opts = SendOptions {
        parallelism: 2,
        chunk_size: 64 * 1024,
        ..Default::default()
    };

    let denied = orch
        .send(
            peer.clone(),
            addr,
            vec![SendFile::new(&file).unwrap()],
            opts.clone(),
        )
        .unwrap();
    let state = orch.wait(&denied, Duration::from_secs(10)).await.unwrap();
    assert_eq!(state, SessionState::Failed, "unsigned send must be refused");

    let allowed = orch
        .send_with_join_token(
            peer,
            addr,
            vec![SendFile::new(&file).unwrap()],
            opts,
            Some(TOKEN.to_string()),
        )
        .unwrap();
    let state = orch.wait(&allowed, Duration::from_secs(30)).await.unwrap();
    assert_eq!(state, SessionState::Done, "snapshot: {:?}", orch.sessions());
    let received = wait_file(dst_dir.path(), "token.bin").await;
    assert_eq!(sha(&received), digest);
}

#[tokio::test]
async fn transfer_resumes_after_connection_is_killed() {
    let src_dir = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let send_dir = tempfile::tempdir().unwrap();
    let backend = free_port();
    let receiver = make_node(dst_dir.path(), "Receiver", backend, true);
    spawn(&receiver).await;
    let sender = make_node(send_dir.path(), "Sender", free_port(), true);
    let orch = Orchestrator::new(sender.clone());

    let file = src_dir.path().join("resume.bin");
    let digest = write_random(&file, 24 * 1024 * 1024);
    let peer = receiver.device_info();
    let opts = SendOptions {
        parallelism: 2,
        chunk_size: 512 * 1024,
        ..Default::default()
    };

    // Kill the connection after ~6 MiB have flowed.
    let proxy = start_flaky_proxy(backend, 6 * 1024 * 1024).await;
    // Advertise the proxy port so the client actually routes through it;
    // otherwise DeviceInfo::port would point straight at the receiver.
    let mut proxy_peer = peer.clone();
    proxy_peer.port = Some(proxy.port);
    let id = orch
        .send(
            proxy_peer.clone(),
            SocketAddr::from(([127, 0, 0, 1], proxy.port)),
            vec![SendFile::new(&file).unwrap()],
            opts.clone(),
        )
        .unwrap();
    let first = orch.wait(&id, Duration::from_secs(30)).await.unwrap();
    assert!(proxy.killed.load(Ordering::SeqCst), "proxy never killed");
    assert_eq!(first, SessionState::Failed, "expected failure mid-transfer");

    // Second attempt through the now-healthy proxy must resume, not restart.
    let id2 = orch
        .send(
            proxy_peer,
            SocketAddr::from(([127, 0, 0, 1], proxy.port)),
            vec![SendFile::new(&file).unwrap()],
            opts,
        )
        .unwrap();
    let second = orch.wait(&id2, Duration::from_secs(60)).await.unwrap();
    assert_eq!(second, SessionState::Done);
    let received = wait_file(dst_dir.path(), "resume.bin").await;
    assert_eq!(sha(&received), digest);
    // Resume must reuse the receiver session, not start a second one.
    let session_dirs = std::fs::read_dir(&receiver.config.download_dir)
        .unwrap()
        .count();
    assert_eq!(
        session_dirs, 1,
        "a second session was created instead of resuming"
    );
    // And the sender manifest is cleared once the transfer completes.
    let outgoing = sender.config.data_dir.join("outgoing");
    let leftovers = std::fs::read_dir(&outgoing).map(|d| d.count()).unwrap_or(0);
    assert_eq!(leftovers, 0, "outgoing resume manifest was not removed");
}

#[tokio::test]
async fn one_sender_to_four_receivers_plus_a_fifth_mid_transfer() {
    let src_dir = tempfile::tempdir().unwrap();
    let send_dir = tempfile::tempdir().unwrap();
    let mut receivers = Vec::new();
    let mut dirs = Vec::new();
    for i in 0..5 {
        let dir = tempfile::tempdir().unwrap();
        let port = free_port();
        let node = make_node(dir.path(), &format!("R{i}"), port, true);
        spawn(&node).await;
        receivers.push((node, port));
        dirs.push(dir);
    }
    let sender = make_node(send_dir.path(), "Sender", free_port(), true);
    let orch = Orchestrator::new(sender);
    let file = src_dir.path().join("multi.bin");
    let digest = write_random(&file, 12 * 1024 * 1024);
    let opts = SendOptions {
        parallelism: 2,
        chunk_size: 512 * 1024,
        ..Default::default()
    };

    let mut ids = Vec::new();
    for (node, port) in receivers.iter().take(4) {
        ids.push(
            orch.send(
                node.device_info(),
                SocketAddr::from(([127, 0, 0, 1], *port)),
                vec![SendFile::new(&file).unwrap()],
                opts.clone(),
            )
            .unwrap(),
        );
    }
    // Add the fifth while the first four are still running.
    tokio::time::sleep(Duration::from_millis(30)).await;
    let (fifth, fifth_port) = &receivers[4];
    ids.push(
        orch.send(
            fifth.device_info(),
            SocketAddr::from(([127, 0, 0, 1], *fifth_port)),
            vec![SendFile::new(&file).unwrap()],
            opts,
        )
        .unwrap(),
    );

    for id in &ids {
        let state = orch.wait(id, Duration::from_secs(90)).await.unwrap();
        assert_eq!(state, SessionState::Done, "session {id} -> {state:?}");
    }
    for dir in &dirs {
        let received = wait_file(dir.path(), "multi.bin").await;
        assert_eq!(sha(&received), digest);
    }
}

#[tokio::test]
async fn cancelling_one_recipient_leaves_the_others_alone() {
    let src_dir = tempfile::tempdir().unwrap();
    let send_dir = tempfile::tempdir().unwrap();
    let mut receivers = Vec::new();
    let mut dirs = Vec::new();
    for i in 0..2 {
        let dir = tempfile::tempdir().unwrap();
        let port = free_port();
        let node = make_node(dir.path(), &format!("R{i}"), port, true);
        spawn(&node).await;
        receivers.push((node, port));
        dirs.push(dir);
    }
    let sender = make_node(send_dir.path(), "Sender", free_port(), true);
    let orch = Orchestrator::new(sender);
    let file = src_dir.path().join("cancel.bin");
    let digest = write_random(&file, 24 * 1024 * 1024);
    // Slow enough that cancellation lands mid-transfer.
    let opts = SendOptions {
        parallelism: 1,
        chunk_size: 64 * 1024,
        ..Default::default()
    };

    let id_a = orch
        .send(
            receivers[0].0.device_info(),
            SocketAddr::from(([127, 0, 0, 1], receivers[0].1)),
            vec![SendFile::new(&file).unwrap()],
            opts.clone(),
        )
        .unwrap();
    let id_b = orch
        .send(
            receivers[1].0.device_info(),
            SocketAddr::from(([127, 0, 0, 1], receivers[1].1)),
            vec![SendFile::new(&file).unwrap()],
            opts,
        )
        .unwrap();
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert!(orch.cancel(&id_a).await);

    let a = orch.wait(&id_a, Duration::from_secs(60)).await.unwrap();
    let b = orch.wait(&id_b, Duration::from_secs(120)).await.unwrap();
    assert_eq!(a, SessionState::Cancelled);
    assert_eq!(b, SessionState::Done);
    let received = wait_file(dirs[1].path(), "cancel.bin").await;
    assert_eq!(sha(&received), digest);
}

#[tokio::test]
async fn pause_stops_progress_and_resume_finishes() {
    let src_dir = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let send_dir = tempfile::tempdir().unwrap();
    let port = free_port();
    let receiver = make_node(dst_dir.path(), "Receiver", port, true);
    spawn(&receiver).await;
    let sender = make_node(send_dir.path(), "Sender", free_port(), true);
    let orch = Orchestrator::new(sender);
    let file = src_dir.path().join("pausable.bin");
    let digest = write_random(&file, 24 * 1024 * 1024);
    let opts = SendOptions {
        parallelism: 1,
        chunk_size: 64 * 1024,
        ..Default::default()
    };
    let id = orch
        .send(
            receiver.device_info(),
            SocketAddr::from(([127, 0, 0, 1], port)),
            vec![SendFile::new(&file).unwrap()],
            opts,
        )
        .unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    if !orch.pause(&id) {
        // Already finished on a fast machine: that is still a correct transfer.
        let state = orch.wait(&id, Duration::from_secs(30)).await.unwrap();
        assert_eq!(state, SessionState::Done);
        assert_eq!(
            sha(&wait_file(dst_dir.path(), "pausable.bin").await),
            digest
        );
        return;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let paused = orch.session(&id).unwrap();
    let frozen = paused.snapshot().sent_bytes;
    tokio::time::sleep(Duration::from_millis(400)).await;
    let after = paused.snapshot().sent_bytes;
    assert!(
        after - frozen < 256 * 1024,
        "moved {after} vs {frozen} while paused"
    );
    assert!(orch.resume(&id));
    let state = orch.wait(&id, Duration::from_secs(120)).await.unwrap();
    assert_eq!(state, SessionState::Done);
    assert_eq!(
        sha(&wait_file(dst_dir.path(), "pausable.bin").await),
        digest
    );
}

#[tokio::test]
async fn folder_transfer_preserves_structure() {
    let src_dir = tempfile::tempdir().unwrap();
    let dst_dir = tempfile::tempdir().unwrap();
    let send_dir = tempfile::tempdir().unwrap();
    let root = src_dir.path().join("album");
    std::fs::create_dir_all(root.join("2024/raw")).unwrap();
    std::fs::write(root.join("cover.jpg"), b"cover").unwrap();
    std::fs::write(root.join("2024/raw/shot.dng"), b"raw-data").unwrap();
    let files = fling_core::collect_folder(&root).unwrap();
    assert_eq!(files.len(), 2);

    let port = free_port();
    let receiver = make_node(dst_dir.path(), "Receiver", port, true);
    spawn(&receiver).await;
    let sender = make_node(send_dir.path(), "Sender", free_port(), true);
    let orch = Orchestrator::new(sender);
    let id = orch
        .send(
            receiver.device_info(),
            SocketAddr::from(([127, 0, 0, 1], port)),
            files,
            SendOptions::default(),
        )
        .unwrap();
    assert_eq!(
        orch.wait(&id, Duration::from_secs(60)).await.unwrap(),
        SessionState::Done
    );
    let shot = wait_file(dst_dir.path(), "shot.dng").await;
    assert!(shot.to_string_lossy().contains("2024/raw/shot.dng"));
    wait_file(dst_dir.path(), "cover.jpg").await;
}
