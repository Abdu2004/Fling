//! End-to-end tests: real HTTPS servers on loopback, two identities, real
//! bytes on the wire. These cover the Stage 1 gate items that can run headless.

use std::net::{SocketAddr, TcpListener};
use std::sync::Arc;
use std::time::Duration;

use fling_core::model::{FileDto, Protocol};
use fling_core::node::NodeEvent;
use fling_core::{Node, NodeConfig, PeerClient};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn make_node(dir: &std::path::Path, alias: &str, port: u16, auto_accept: bool) -> Arc<Node> {
    let mut config = NodeConfig::default()
        .with_alias(alias)
        .with_dirs(dir)
        .with_port(port);
    config.bind_addr = SocketAddr::from(([127, 0, 0, 1], port));
    config.auto_accept = auto_accept;
    config.accept_timeout = Duration::from_secs(3);
    Arc::new(Node::new(config).unwrap())
}

async fn spawn(node: &Arc<Node>) -> SocketAddr {
    fling_core::serve(node.clone()).await.unwrap().local_addr
}

#[tokio::test]
async fn two_nodes_transfer_a_file_with_matching_hash() {
    let a_dir = tempfile::tempdir().unwrap();
    let b_dir = tempfile::tempdir().unwrap();
    let (pa, pb) = (free_port(), free_port());
    let a = make_node(a_dir.path(), "Sender", pa, false);
    let b = make_node(b_dir.path(), "Receiver", pb, true);
    spawn(&a).await;
    spawn(&b).await;

    let client = PeerClient::new("127.0.0.1", pb, Protocol::Https)
        .unwrap()
        .with_pinned_fingerprint(b.fingerprint());
    let payload = b"the quick brown fox jumps over the lazy dog".repeat(1000);
    let session = client
        .send_file(&a.device_info(), "sample.txt", payload.clone())
        .await
        .expect("transfer succeeds");
    assert!(!session.is_empty());

    // Receiver wrote exactly one file with identical bytes.
    let mut found = None;
    for _ in 0..50 {
        let dir = b_dir.path().join("downloads").join(&session);
        if let Ok(mut entries) = tokio::fs::read_dir(&dir).await {
            if let Ok(Some(entry)) = entries.next_entry().await {
                found = Some(tokio::fs::read(entry.path()).await.unwrap());
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let received = found.expect("file should have been written");
    assert_eq!(
        fling_core::crypto::sha256_hex(&received),
        fling_core::crypto::sha256_hex(&payload)
    );
    assert_eq!(received, payload);
}

const JOIN_TOKEN: &str = "0123456789abcdef0123456789abcdef";

#[tokio::test]
async fn join_token_gates_both_upload_channels() {
    let a_dir = tempfile::tempdir().unwrap();
    let b_dir = tempfile::tempdir().unwrap();
    let pb = free_port();
    let a = make_node(a_dir.path(), "Sender", free_port(), false);
    let mut config = NodeConfig::default()
        .with_alias("Receiver")
        .with_dirs(b_dir.path())
        .with_port(pb)
        .with_join_token(JOIN_TOKEN);
    config.bind_addr = SocketAddr::from(([127, 0, 0, 1], pb));
    config.auto_accept = true;
    config.accept_timeout = Duration::from_secs(3);
    let b: Arc<Node> = Arc::new(Node::new(config).unwrap());
    spawn(&b).await;

    // Standard LocalSend channel: metadata is refused without the header.
    let unsigned = PeerClient::new("127.0.0.1", pb, Protocol::Https)
        .unwrap()
        .with_pinned_fingerprint(b.fingerprint());
    let err = unsigned
        .send_file(&a.device_info(), "denied.txt", b"nope".to_vec())
        .await
        .expect_err("missing join token must be rejected");
    assert!(
        matches!(err, fling_core::FlingError::Unauthorized(_)),
        "unexpected error: {err:?}"
    );

    let signed = PeerClient::new("127.0.0.1", pb, Protocol::Https)
        .unwrap()
        .with_pinned_fingerprint(b.fingerprint())
        .with_join_token(JOIN_TOKEN);
    signed
        .send_file(&a.device_info(), "allowed.txt", b"hello".to_vec())
        .await
        .expect("matching join token is accepted");

    // Fast channel: same gate on handshake.
    let err = unsigned
        .ext_handshake(&a.device_info(), vec![], 512 * 1024, None)
        .await
        .expect_err("fast handshake must be rejected without the token");
    assert!(
        matches!(err, fling_core::FlingError::Unauthorized(_)),
        "unexpected error: {err:?}"
    );
    let err = signed
        .ext_handshake(&a.device_info(), vec![], 512 * 1024, None)
        .await
        .expect_err("empty handshake is a bad request");
    assert!(
        matches!(err, fling_core::FlingError::BadRequest(_)),
        "the signed request passed the token gate: {err:?}"
    );
}

#[tokio::test]
async fn sync_index_lists_the_destination_and_sync_lands_there() {
    use fling_core::client::ExtFile;

    let a_dir = tempfile::tempdir().unwrap();
    let b_dir = tempfile::tempdir().unwrap();
    let pb = free_port();
    let a = make_node(a_dir.path(), "Syncer", free_port(), false);
    let b = make_node(b_dir.path(), "Target", pb, true);

    // A file that already exists in the receiver's sync destination.
    let sync_root = b_dir.path().join("sync");
    std::fs::create_dir_all(sync_root.join("Photos")).unwrap();
    std::fs::write(sync_root.join("Photos/old.jpg"), b"old").unwrap();
    spawn(&b).await;

    let client = PeerClient::new("127.0.0.1", pb, Protocol::Https)
        .unwrap()
        .with_pinned_fingerprint(b.fingerprint());
    let index = client.sync_index("Photos").await.unwrap();
    assert_eq!(index.len(), 1);
    assert_eq!(index[0].relative_path, "old.jpg");
    assert_eq!(index[0].size, 3);

    let payload = b"new photo bytes".to_vec();
    let handshake = client
        .ext_handshake(
            &a.device_info(),
            vec![ExtFile {
                id: "photo".into(),
                file_name: "new.jpg".into(),
                size: payload.len() as u64,
                sha256: Some(fling_core::crypto::sha256_hex(&payload)),
            }],
            64 * 1024,
            Some("Photos"),
        )
        .await
        .expect("sync handshake accepted");
    let token = handshake.files.get("photo").unwrap().clone();
    client
        .ext_chunk(&handshake.session_id, "photo", &token, 0, payload)
        .await
        .unwrap();
    let path = client
        .ext_finalize(&handshake.session_id, "photo", &token)
        .await
        .unwrap();
    assert_eq!(path, sync_root.join("Photos/new.jpg").display().to_string());
    assert!(path.starts_with(&sync_root.display().to_string()));

    let index = client.sync_index("Photos").await.unwrap();
    assert_eq!(index.len(), 2);
    assert!(index.iter().any(|f| f.relative_path == "new.jpg"));
}

#[tokio::test]
async fn unknown_device_requires_accept_and_emits_event() {
    let a_dir = tempfile::tempdir().unwrap();
    let b_dir = tempfile::tempdir().unwrap();
    let pb = free_port();
    let a = make_node(a_dir.path(), "Stranger", free_port(), false);
    let b = make_node(b_dir.path(), "Host", pb, false);
    spawn(&b).await;

    let mut events = b.subscribe();
    let client = PeerClient::new("127.0.0.1", pb, Protocol::Https)
        .unwrap()
        .with_pinned_fingerprint(b.fingerprint());

    let dto = FileDto {
        id: "f1".into(),
        file_name: "hello.txt".into(),
        size: 5,
        file_type: "text/plain".into(),
        sha256: None,
        preview: None,
        metadata: None,
    };
    let b2 = b.clone();
    let prepare = tokio::spawn(async move {
        client
            .prepare_upload(a.device_info(), vec![dto])
            .await
            .map(|_| ())
    });

    match tokio::time::timeout(Duration::from_secs(3), events.recv())
        .await
        .expect("request event")
        .unwrap()
    {
        NodeEvent::UploadRequested(pending) => {
            assert_eq!(pending.info.alias, "Stranger");
            assert!(b2.respond(&pending.id, false), "decline applied");
        }
        other => panic!("unexpected event: {other:?}"),
    }

    let err = prepare.await.unwrap().unwrap_err();
    assert_eq!(err.status_code(), 403, "decline maps to 403");
}

#[tokio::test]
async fn fingerprint_pin_mismatch_blocks_transfer() {
    let a_dir = tempfile::tempdir().unwrap();
    let b_dir = tempfile::tempdir().unwrap();
    let pb = free_port();
    let a = make_node(a_dir.path(), "Sender", free_port(), false);
    let b = make_node(b_dir.path(), "Receiver", pb, true);
    spawn(&b).await;

    let client = PeerClient::new("127.0.0.1", pb, Protocol::Https)
        .unwrap()
        .with_pinned_fingerprint("00".repeat(32));
    let err = client
        .send_file(&a.device_info(), "x.txt", b"hi".to_vec())
        .await
        .unwrap_err();
    let text = err.to_string();
    assert!(
        text.contains("fingerprint"),
        "expected fingerprint failure, got: {text}"
    );
}

#[tokio::test]
async fn checksum_mismatch_is_rejected_with_422() {
    let a_dir = tempfile::tempdir().unwrap();
    let b_dir = tempfile::tempdir().unwrap();
    let pb = free_port();
    let a = make_node(a_dir.path(), "Sender", free_port(), false);
    let b = make_node(b_dir.path(), "Receiver", pb, true);
    spawn(&b).await;

    let client = PeerClient::new("127.0.0.1", pb, Protocol::Https)
        .unwrap()
        .with_pinned_fingerprint(b.fingerprint());

    let dto = FileDto {
        id: "f1".into(),
        file_name: "bad.txt".into(),
        size: 3,
        file_type: "text/plain".into(),
        sha256: Some("00".repeat(32)),
        preview: None,
        metadata: None,
    };
    let prepared = client
        .prepare_upload(a.device_info(), vec![dto])
        .await
        .expect("accepted");
    let token = prepared.files["f1"].clone();
    let err = client
        .upload(&prepared.session_id, "f1", &token, b"abc".to_vec())
        .await
        .unwrap_err();
    assert_eq!(err.status_code(), 422);
}

#[tokio::test]
async fn register_round_trip_returns_peer_info() {
    let a_dir = tempfile::tempdir().unwrap();
    let b_dir = tempfile::tempdir().unwrap();
    let pb = free_port();
    let a = make_node(a_dir.path(), "A", free_port(), false);
    let b = make_node(b_dir.path(), "B", pb, true);
    spawn(&b).await;

    let client = PeerClient::new("127.0.0.1", pb, Protocol::Https)
        .unwrap()
        .with_pinned_fingerprint(b.fingerprint());
    let peer = client
        .register(&a.device_info())
        .await
        .unwrap()
        .expect("peer info");
    assert_eq!(peer.alias, "B");
    assert_eq!(peer.fingerprint, b.fingerprint());
    assert!(peer.supports_fast_mode());

    // Registering with our own fingerprint is treated as self-discovery.
    let self_client = PeerClient::new("127.0.0.1", pb, Protocol::Https).unwrap();
    let me = b.device_info();
    assert!(self_client.register(&me).await.unwrap().is_none());
}

#[tokio::test]
async fn filename_traversal_is_rejected_before_acceptance() {
    let a_dir = tempfile::tempdir().unwrap();
    let b_dir = tempfile::tempdir().unwrap();
    let pb = free_port();
    let a = make_node(a_dir.path(), "Attacker", free_port(), false);
    let b = make_node(b_dir.path(), "Victim", pb, true);
    spawn(&b).await;

    let client = PeerClient::new("127.0.0.1", pb, Protocol::Https)
        .unwrap()
        .with_pinned_fingerprint(b.fingerprint());
    let dto = FileDto {
        id: "f1".into(),
        file_name: "../../escape.txt".into(),
        size: 1,
        file_type: "text/plain".into(),
        sha256: None,
        preview: None,
        metadata: None,
    };
    let err = client
        .prepare_upload(a.device_info(), vec![dto])
        .await
        .unwrap_err();
    assert_eq!(err.status_code(), 400);
}
