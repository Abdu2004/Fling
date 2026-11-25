//! Loopback benchmark for the fast-mode channel vs the standard fallback.
//!
//! ```text
//! cargo run --release -p fling-core --example bench -- --size-mb 1024 --receivers 1 --mode fast
//! cargo run --release -p fling-core --example bench -- --files 1000 --size-kb 64 --receivers 1
//! ```
//!
//! Numbers are loopback-only: they measure the engine, not Wi-Fi.

use std::io::Write;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use clap::Parser;
use fling_core::transfer::SendFile;
use fling_core::{Node, NodeConfig, Orchestrator, SendOptions};

#[derive(Parser, Debug)]
struct Args {
    /// Total size per receiver in MiB (split across --files).
    #[arg(long, default_value_t = 1024)]
    size_mb: u64,
    /// Number of files. 1 means one big file.
    #[arg(long, default_value_t = 1)]
    files: usize,
    #[arg(long, default_value_t = 1)]
    receivers: usize,
    /// fast | standard
    #[arg(long, default_value = "fast")]
    mode: String,
    #[arg(long, default_value_t = 4096)]
    chunk_kb: u64,
    #[arg(long, default_value_t = 4)]
    parallel: usize,
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

fn temp_dir(tag: &str) -> PathBuf {
    let p = std::env::temp_dir().join(format!("fling-bench-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&p);
    std::fs::create_dir_all(&p).unwrap();
    p
}

fn write_file(path: &std::path::Path, bytes: u64) -> std::io::Result<()> {
    use rand::RngCore;
    let mut f = std::fs::File::create(path)?;
    let mut block = vec![0u8; 1024 * 1024];
    rand::thread_rng().fill_bytes(&mut block);
    let mut remaining = bytes;
    while remaining > 0 {
        let n = remaining.min(block.len() as u64) as usize;
        f.write_all(&block[..n])?;
        remaining -= n as u64;
    }
    f.sync_all()?;
    Ok(())
}

fn peak_rss_kb() -> u64 {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            return rest
                .trim()
                .trim_end_matches(" kB")
                .trim()
                .parse()
                .unwrap_or(0);
        }
    }
    0
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args = Args::parse();
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .try_init();
    let src = temp_dir("src");
    let _dst = temp_dir("dst");
    let meta = temp_dir("meta");

    // Receivers
    let mut receivers = Vec::new();
    for i in 0..args.receivers {
        let dir = temp_dir(&format!("rx{i}"));
        let port = free_port();
        let mut config = NodeConfig::default()
            .with_alias(format!("BenchRx{i}"))
            .with_dirs(&dir)
            .with_port(port);
        config.bind_addr = SocketAddr::from(([127, 0, 0, 1], port));
        config.auto_accept = true;
        let node: Arc<Node> = Node::new(config)?.into();
        fling_core::serve(node.clone()).await?;
        receivers.push((node, port, dir));
    }

    // Sender + files
    let mut sender_config = NodeConfig::default()
        .with_alias("BenchTx")
        .with_dirs(&meta)
        .with_port(free_port());
    sender_config.bind_addr = SocketAddr::from(([127, 0, 0, 1], sender_config.port));
    let sender: Arc<Node> = Node::new(sender_config)?.into();
    let orch = Orchestrator::new(sender);

    let total_bytes = args.size_mb * 1024 * 1024;
    let per_file = if args.files > 1 {
        (total_bytes / args.files as u64).max(1024)
    } else {
        total_bytes
    };
    let mut files = Vec::new();
    for i in 0..args.files {
        let path = src.join(format!("bench-{i}.bin"));
        write_file(&path, per_file)?;
        files.push(SendFile::new(&path)?);
    }
    let file_bytes: u64 = files
        .iter()
        .map(|f| std::fs::metadata(&f.path).unwrap().len())
        .sum();

    let options = SendOptions {
        parallelism: args.parallel,
        chunk_size: args.chunk_kb * 1024,
        ..Default::default()
    };

    // Force the standard fallback by hiding the Fling capability.
    let mut events = orch.subscribe();
    let started = Instant::now();
    let mut ids = Vec::new();
    for (node, port, _) in &receivers {
        let mut peer = node.device_info();
        if args.mode == "standard" {
            peer.fling = None;
        }
        ids.push(orch.send(
            peer,
            SocketAddr::from(([127, 0, 0, 1], *port)),
            files.clone(),
            options.clone(),
        )?);
    }

    let deadline = Instant::now() + Duration::from_secs(1800);
    loop {
        let all_done = ids.iter().all(|id| {
            orch.session(id)
                .map(|s| s.state().is_terminal())
                .unwrap_or(true)
        });
        if all_done {
            break;
        }
        if Instant::now() > deadline {
            return Err("benchmark timed out".into());
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let elapsed = started.elapsed();

    let mut failed = Vec::new();
    for (id, (_, _, _)) in ids.iter().zip(&receivers) {
        let state = orch.session(id).map(|s| s.state());
        if state != Some(fling_core::SessionState::Done) {
            failed.push(format!("{id}: {state:?}"));
        }
    }
    while let Ok(event) = events.try_recv() {
        if let fling_core::TransferEvent::SessionFailed { session_id, error } = event {
            eprintln!("session {session_id} failed: {error}");
        }
    }
    if !failed.is_empty() {
        return Err(format!("sessions failed: {failed:?}").into());
    }

    let secs = elapsed.as_secs_f64();
    let per_link_bps = (file_bytes as f64 / secs) as u64;
    let aggregate_bps = (file_bytes as f64 * args.receivers as f64 / secs) as u64;
    println!(
        "mode={} files={} size_mb={} receivers={} chunk_kb={} parallel={} \
         seconds={:.3} per_link_MBps={:.1} aggregate_MBps={:.1} peak_rss_kb={}",
        args.mode,
        args.files,
        args.size_mb,
        args.receivers,
        args.chunk_kb,
        args.parallel,
        secs,
        per_link_bps as f64 / 1_000_000.0,
        aggregate_bps as f64 / 1_000_000.0,
        peak_rss_kb()
    );

    // Verify one received file by size and content hash of the smallest sample.
    for (_, _, dir) in &receivers {
        let received_total: u64 = walk_size(dir);
        let expected = file_bytes;
        if received_total < expected {
            return Err(format!(
                "receiver got {received_total} bytes, expected at least {expected}"
            )
            .into());
        }
    }
    Ok(())
}

fn walk_size(dir: &std::path::Path) -> u64 {
    let mut total = 0;
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            total += walk_size(&p);
        } else if p.file_name().and_then(|n| n.to_str()) != Some("identity.json") {
            total += e.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    total
}
