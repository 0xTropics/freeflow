use std::fs;
use std::io::{self, Read, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};
use freeflow_core::{
    CoreError, FreeFlowNode, NodeStatusSnapshot, PairingPayload, PairingRole, PeerRole,
    StorageStats, SyncPolicy,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing::{info, warn};

#[derive(Debug, Error)]
pub enum DaemonError {
    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("crypto error: {0}")]
    Crypto(#[from] freeflow_crypto::CryptoError),

    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    #[error("JSON formatting error: {0}")]
    Json(#[from] serde_json::Error),
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum OfferRoleArg {
    BlindReplica,
    Trusted,
}

impl From<OfferRoleArg> for PairingRole {
    fn from(value: OfferRoleArg) -> Self {
        match value {
            OfferRoleArg::BlindReplica => Self::BlindReplica,
            OfferRoleArg::Trusted => Self::TrustedPeer,
        }
    }
}

#[derive(Debug, Parser)]
#[command(
    name = "freeflowd",
    version,
    about = "Headless FreeFlow P2P mesh daemon (always-on Blind Replica & CLI)"
)]
pub struct Cli {
    /// Directory storing the encrypted SQLite event log and 1 MiB chunk cache.
    #[arg(long, global = true, env = "FREEFLOW_DATA_DIR")]
    pub data_dir: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Initialize a brand new vault (admin node) and print the one-time Recovery Key.
    Init {
        #[arg(long, default_value = "Admin")]
        name: String,

        #[arg(long, env = "FREEFLOW_BIND_ADDR", default_value = "127.0.0.1:4433")]
        bind: SocketAddr,

        #[arg(long, env = "FREEFLOW_ADVERTISE_ADDR")]
        advertise_addr: Vec<String>,
    },

    /// Pair this machine with an existing vault using a pairing JSON offer.
    Pair {
        /// Pairing payload JSON, '@path/to/offer.json', or '-' to read from stdin.
        #[arg(long)]
        offer: String,

        #[arg(long, default_value = "freeflowd")]
        name: String,

        #[arg(long, env = "FREEFLOW_BIND_ADDR", default_value = "0.0.0.0:4433")]
        bind: SocketAddr,

        #[arg(long, env = "FREEFLOW_ADVERTISE_ADDR")]
        advertise_addr: Vec<String>,
    },

    /// Run the background P2P replica daemon (sync + TTL expiry sweeper).
    Run {
        #[arg(long, env = "FREEFLOW_BIND_ADDR", default_value = "0.0.0.0:4433")]
        bind: SocketAddr,

        #[arg(long, env = "FREEFLOW_ADVERTISE_ADDR")]
        advertise_addr: Vec<String>,

        #[arg(long, default_value_t = 30)]
        sync_interval_secs: u64,

        #[arg(long, default_value_t = 60)]
        sweep_interval_secs: u64,
    },

    /// Print vault identity, peer list, and storage metrics without binding a port.
    Status {
        #[arg(long)]
        json: bool,
    },

    /// Open a Trusted node temporarily to generate a pairing offer for another device.
    ServeOffer {
        #[arg(long, value_enum, default_value_t = OfferRoleArg::BlindReplica)]
        role: OfferRoleArg,

        #[arg(long, default_value_t = 300)]
        ttl_secs: i64,

        #[arg(long, env = "FREEFLOW_BIND_ADDR", default_value = "0.0.0.0:4433")]
        bind: SocketAddr,

        #[arg(long, env = "FREEFLOW_ADVERTISE_ADDR")]
        advertise_addr: Vec<String>,

        #[arg(long, default_value_t = 300)]
        wait_secs: u64,
    },
}

pub fn default_data_dir() -> PathBuf {
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        #[cfg(target_os = "macos")]
        {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("FreeFlow");
        }
        #[cfg(not(target_os = "macos"))]
        {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("freeflow");
        }
    }
    PathBuf::from("./freeflow-data")
}

pub async fn run_cli(cli: Cli) -> Result<(), DaemonError> {
    let data_dir = cli.data_dir.unwrap_or_else(default_data_dir);

    match cli.command {
        Commands::Init {
            name,
            bind,
            advertise_addr,
        } => {
            warn_if_unspecified_bind(bind, &advertise_addr);
            let adv = non_empty_vec(advertise_addr);
            let (node, recovery_key) = FreeFlowNode::init_vault_with_addrs(
                &data_dir,
                name,
                bind,
                adv,
                SyncPolicy::FullReplica,
            )
            .await?;

            println!("Vault initialized.");
            println!("Vault ID:     {}", node.vault_id());
            println!("Device ID:    {}", node.device_id());
            println!("Role:         {:?}", node.role());
            println!("Data Dir:     {}", data_dir.display());
            println!();
            println!("ONE-TIME RECOVERY KEY (store offline — cannot be shown again):");
            println!("  {}", recovery_key.to_printable_string());

            node.shutdown().await;
            Ok(())
        }

        Commands::Pair {
            offer,
            name,
            bind,
            advertise_addr,
        } => {
            warn_if_unspecified_bind(bind, &advertise_addr);
            let payload = load_offer(&offer)?;
            let adv = non_empty_vec(advertise_addr);
            let (node, sas_code) = FreeFlowNode::pair_with_offer_and_addrs(
                &data_dir,
                name,
                bind,
                adv,
                SyncPolicy::FullReplica,
                &payload,
            )
            .await?;

            println!("Paired successfully.");
            println!("Vault ID:     {}", node.vault_id());
            println!("Device ID:    {}", node.device_id());
            println!("Role:         {:?}", node.role());
            println!("SAS Code:     {sas_code}");
            println!("Data Dir:     {}", data_dir.display());

            node.shutdown().await;
            Ok(())
        }

        Commands::Run {
            bind,
            advertise_addr,
            sync_interval_secs,
            sweep_interval_secs,
        } => {
            warn_if_unspecified_bind(bind, &advertise_addr);
            let adv = non_empty_vec(advertise_addr);
            let node = FreeFlowNode::open_with_addrs(
                &data_dir,
                bind,
                adv,
                SyncPolicy::FullReplica,
            )
            .await?;

            info!(
                device_id = %node.device_id(),
                vault_id = %node.vault_id(),
                role = ?node.role(),
                bind = %node.local_addr(),
                advertise = ?node.advertise_addrs(),
                epoch = node.current_epoch()?,
                "freeflowd running"
            );

            let mut sync_tick =
                tokio::time::interval(Duration::from_secs(sync_interval_secs.max(1)));
            let mut sweep_tick =
                tokio::time::interval(Duration::from_secs(sweep_interval_secs.max(1)));

            loop {
                tokio::select! {
                    _ = sync_tick.tick() => {
                        if let Err(err) = node.sync_with_peers().await {
                            warn!(error = %err, "periodic sync failed");
                        }
                    }
                    _ = sweep_tick.tick() => {
                        match node.sweep_expired() {
                            Ok(0) => {}
                            Ok(count) => info!(shredded = count, "swept expired items"),
                            Err(err) => warn!(error = %err, "TTL sweep failed"),
                        }
                    }
                    _ = shutdown_signal() => {
                        info!("shutdown signal received, closing QUIC mesh");
                        break;
                    }
                }
            }

            node.shutdown().await;
            Ok(())
        }

        Commands::Status { json } => {
            let snapshot = FreeFlowNode::inspect_offline(&data_dir)?;
            if json {
                let out = StatusJsonOutput::from(&snapshot);
                println!("{}", serde_json::to_string_pretty(&out)?);
            } else {
                print_status_table(&data_dir, &snapshot);
            }
            Ok(())
        }

        Commands::ServeOffer {
            role,
            ttl_secs,
            bind,
            advertise_addr,
            wait_secs,
        } => {
            warn_if_unspecified_bind(bind, &advertise_addr);
            let adv = non_empty_vec(advertise_addr);
            let node = FreeFlowNode::open_with_addrs(
                &data_dir,
                bind,
                adv,
                SyncPolicy::FullReplica,
            )
            .await?;

            let initial_peers = node.list_peers()?.len();
            let offer = node.create_pairing_offer(role.into(), ttl_secs)?;
            let qr_json = offer.to_qr_string()?;
            println!("{qr_json}");
            io::stdout().flush()?;

            let deadline = tokio::time::sleep(Duration::from_secs(wait_secs.max(1)));
            tokio::pin!(deadline);
            let mut poll = tokio::time::interval(Duration::from_millis(300));

            loop {
                tokio::select! {
                    _ = &mut deadline => {
                        info!("pairing window closed");
                        break;
                    }
                    _ = poll.tick() => {
                        if node.list_peers()?.len() > initial_peers {
                            tokio::time::sleep(Duration::from_millis(400)).await;
                            info!("new peer paired");
                            break;
                        }
                    }
                    _ = shutdown_signal() => {
                        break;
                    }
                }
            }

            node.shutdown().await;
            Ok(())
        }
    }
}

fn non_empty_vec(v: Vec<String>) -> Option<Vec<String>> {
    let clean: Vec<String> = v
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if clean.is_empty() { None } else { Some(clean) }
}

fn warn_if_unspecified_bind(bind: SocketAddr, advertise_addr: &[String]) {
    if bind.ip().is_unspecified() && advertise_addr.iter().all(|s| s.trim().is_empty()) {
        warn!(
            bind = %bind,
            "binding unspecified address without --advertise-addr; peers may fail to dial 0.0.0.0 — pass --advertise-addr <TAILSCALE_IP:{}>",
            bind.port()
        );
    }
}

fn load_offer(spec: &str) -> Result<PairingPayload, DaemonError> {
    let raw = if spec.trim() == "-" {
        let mut buf = String::new();
        io::stdin().read_to_string(&mut buf)?;
        buf
    } else if let Some(path) = spec.strip_prefix('@') {
        fs::read_to_string(path)?
    } else {
        spec.to_string()
    };
    Ok(PairingPayload::from_qr_string(raw.trim())?)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatusJsonOutput {
    pub vault_id: String,
    pub device_id: String,
    pub short_id: String,
    pub role: PeerRole,
    pub current_epoch: u64,
    pub storage: StorageStats,
    pub peers: Vec<PeerStatusJson>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PeerStatusJson {
    pub device_id: String,
    pub short_id: String,
    pub x25519_pk: String,
    pub display_name: String,
    pub role: PeerRole,
    pub addrs: Vec<String>,
    pub added_at_unix: i64,
    pub revoked_at_unix: Option<i64>,
}

impl From<&NodeStatusSnapshot> for StatusJsonOutput {
    fn from(snap: &NodeStatusSnapshot) -> Self {
        Self {
            vault_id: snap.vault_id.to_string(),
            device_id: snap.device_id.to_hex(),
            short_id: snap.device_id.short_id(),
            role: snap.role,
            current_epoch: snap.current_epoch,
            storage: snap.storage,
            peers: snap
                .peers
                .iter()
                .map(|p| PeerStatusJson {
                    device_id: p.device_id.to_hex(),
                    short_id: p.device_id.short_id(),
                    x25519_pk: bytes_to_hex(&p.x25519_pk),
                    display_name: p.display_name.clone(),
                    role: p.role,
                    addrs: p.addrs.clone(),
                    added_at_unix: p.added_at_unix,
                    revoked_at_unix: p.revoked_at_unix,
                })
                .collect(),
        }
    }
}

fn bytes_to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

fn print_status_table(data_dir: &Path, snap: &NodeStatusSnapshot) {
    println!("FreeFlow Node Status");
    println!("  Data Dir:      {}", data_dir.display());
    println!("  Vault ID:      {}", snap.vault_id);
    println!("  Device ID:     {}", snap.device_id);
    println!("  Role:          {:?}", snap.role);
    println!("  Epoch:         {}", snap.current_epoch);
    println!("Storage:");
    println!(
        "  Items:         {} active / {} total ({} burned/deleted)",
        snap.storage.active_items,
        snap.storage.total_items,
        snap.storage.burned_or_deleted_items
    );
    println!(
        "  Chunks:        {} chunks ({})",
        snap.storage.local_chunks_count,
        format_bytes(snap.storage.local_blob_bytes)
    );
    println!("  Events:        {}", snap.storage.event_count);
    println!("Peers ({}):", snap.peers.len());
    for peer in &snap.peers {
        let state = if peer.revoked_at_unix.is_some() {
            "revoked"
        } else {
            "active"
        };
        println!(
            "  - {} ({:?}, {}, {}) addrs={:?}",
            peer.display_name,
            peer.role,
            state,
            peer.device_id.short_id(),
            peer.addrs
        );
    }
}

fn format_bytes(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.2} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut sigterm =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
                .expect("install SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = sigterm.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
