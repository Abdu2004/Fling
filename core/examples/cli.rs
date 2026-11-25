//! Headless test harness for the Fling core.
//!
//! ```text
//! cargo run -p fling-core --example cli -- serve --alias MyPC --port 53317 --auto-accept
//! cargo run -p fling-core --example cli -- discover --seconds 5
//! cargo run -p fling-core --example cli -- send --ip 192.168.1.20 --port 53317 file1.zip
//! ```
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use clap::{Parser, Subcommand};
use fling_core::model::Protocol;
use fling_core::{Discovery, Node, NodeConfig, NodeEvent, PeerClient};
use tracing_subscriber::EnvFilter;

#[derive(Parser)]
#[command(name = "fling-cli", about = "Fling core harness (LocalSend v2)")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Run a node: HTTPS server + multicast discovery + accept prompts in the log.
    Serve {
        #[arg(long, default_value = "fling-node")]
        alias: String,
        #[arg(long, default_value_t = 53317)]
        port: u16,
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Accept every incoming transfer without prompting.
        #[arg(long)]
        auto_accept: bool,
        /// Seconds to run before exiting (0 = run forever).
        #[arg(long, default_value_t = 0)]
        seconds: u64,
    },
    /// Listen for announcements and print each peer found.
    Discover {
        #[arg(long, default_value_t = 5)]
        seconds: u64,
    },
    /// Send files to a peer, pinning its certificate fingerprint.
    Send {
        #[arg(long)]
        ip: String,
        #[arg(long, default_value_t = 53317)]
        port: u16,
        /// Expected certificate fingerprint; required for HTTPS peers.
        #[arg(long)]
        fingerprint: Option<String>,
        #[arg(long)]
        alias: Option<String>,
        files: Vec<PathBuf>,
    },
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .with_target(false)
        .init();

    match Cli::parse().command {
        Command::Serve {
            alias,
            port,
            dir,
            auto_accept,
            seconds,
        } => serve(alias, port, dir, auto_accept, seconds).await?,
        Command::Discover { seconds } => discover(seconds).await?,
        Command::Send {
            ip,
            port,
            fingerprint,
            alias,
            files,
        } => send(ip, port, fingerprint, alias, files).await?,
    }
    Ok(())
}

async fn serve(
    alias: String,
    port: u16,
    dir: Option<PathBuf>,
    auto_accept: bool,
    seconds: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let data_dir = dir.unwrap_or_else(|| PathBuf::from(format!(".fling-{port}")));
    let mut config = NodeConfig::default()
        .with_alias(alias)
        .with_port(port)
        .with_dirs(&data_dir);
    config.auto_accept = auto_accept;
    let discovery_port = config.discovery_port;
    let node = Arc::new(Node::new(config)?);
    let me = node.device_info();
    println!(
        "node '{}' fingerprint {} listening on https://0.0.0.0:{}",
        me.alias,
        node.fingerprint(),
        port
    );

    let server = fling_core::serve(node.clone()).await?;
    let _ = server.local_addr;
    let mut events = node.subscribe();
    let discovery = Discovery::bind(discovery_port).await.ok();
    if let Some(d) = &discovery {
        d.announce(&me).await?;
    } else {
        eprintln!("warning: multicast unavailable; manual add-by-IP still works");
    }

    let events_task = tokio::spawn(async move {
        while let Ok(event) = events.recv().await {
            match event {
                NodeEvent::DeviceDiscovered { info, addr } => {
                    println!(
                        "peer: {} ({}:{}) fp={} fast={}",
                        info.alias,
                        addr.ip(),
                        info.port.unwrap_or(0),
                        info.fingerprint,
                        info.supports_fast_mode()
                    );
                }
                NodeEvent::UploadRequested(req) => {
                    println!(
                        "INCOMING from {}: {} file(s), {} bytes (id {})",
                        req.info.alias,
                        req.files.len(),
                        req.total_bytes(),
                        req.id
                    );
                }
                NodeEvent::FileReceived { path, .. } => println!("received {path:?}"),
                NodeEvent::SessionFinished {
                    received_by_peer, ..
                } => println!("session finished ({received_by_peer} files)"),
                NodeEvent::UploadRejected { peer, reason, .. } => {
                    println!("rejected {peer}: {reason}")
                }
                other => println!("event: {other:?}"),
            }
        }
    });

    // Answer announcements from other nodes (spec §3.1 register path).
    if let Some(d) = discovery.map(Arc::new) {
        let me = me.clone();
        tokio::spawn(async move {
            loop {
                let Ok((info, from)) = d.recv().await else {
                    break;
                };
                if info.fingerprint == me.fingerprint {
                    continue;
                }
                let host = from.ip().to_string();
                let peer_port = info.port.unwrap_or(53317);
                let client =
                    PeerClient::new(host, peer_port, info.protocol.unwrap_or(Protocol::Https));
                if let Ok(client) = client {
                    let client = client.with_pinned_fingerprint(info.fingerprint.clone());
                    if let Ok(Some(peer)) = client.register(&me).await {
                        println!("registered with {} ({})", peer.alias, peer.fingerprint);
                    }
                }
                // Multicast reply for peers that cannot reach us over HTTP.
                let _ = d.reply(&me, from).await;
            }
        });
    }

    if seconds == 0 {
        events_task.await?;
    } else {
        tokio::time::timeout(Duration::from_secs(seconds), events_task)
            .await
            .ok();
    }
    Ok(())
}

async fn discover(seconds: u64) -> Result<(), Box<dyn std::error::Error>> {
    let discovery = Discovery::bind(53317).await?;
    println!("listening for announcements for {seconds}s");
    let deadline = tokio::time::Instant::now() + Duration::from_secs(seconds);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        match tokio::time::timeout(remaining, discovery.recv()).await {
            Ok(Ok((info, from))) => println!(
                "{} @ {} fp={} fast={}",
                info.alias,
                from,
                info.fingerprint,
                info.supports_fast_mode()
            ),
            _ => break,
        }
    }
    Ok(())
}

async fn send(
    ip: String,
    port: u16,
    fingerprint: Option<String>,
    alias: Option<String>,
    files: Vec<PathBuf>,
) -> Result<(), Box<dyn std::error::Error>> {
    if files.is_empty() {
        return Err("no files given".into());
    }
    let config = NodeConfig::default()
        .with_alias(alias.unwrap_or_else(fling_core::config::random_alias))
        .with_port(0)
        .with_dirs(std::env::temp_dir().join("fling-cli-sender"));
    let node = Node::new(config)?;
    let mut client = PeerClient::new(ip, port, Protocol::Https)?;
    if let Some(fp) = fingerprint {
        client = client.with_pinned_fingerprint(fp);
    } else {
        eprintln!("warning: no --fingerprint given; certificate is not pinned");
    }
    for path in files {
        let data = std::fs::read(&path)?;
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("bad file name")?
            .to_string();
        let size = data.len();
        let session = client
            .send_file(&node.device_info(), &name, data)
            .await
            .map_err(|e| format!("{name}: {e}"))?;
        println!("sent {name} ({size} bytes) session {session}");
    }
    Ok(())
}
