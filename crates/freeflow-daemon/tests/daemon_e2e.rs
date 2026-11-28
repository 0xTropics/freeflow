use std::io::Write;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::process::{Command, Stdio};
use std::time::Duration;

use freeflow_core::{FreeFlowNode, ItemKind, PairingRole, PeerRole, RetentionPolicy, SyncPolicy};
use freeflow_daemon::StatusJsonOutput;
use tempfile::tempdir;

fn loopback() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

fn free_udp_port() -> u16 {
    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.local_addr().unwrap().port()
}

fn daemon_bin() -> &'static str {
    env!("CARGO_BIN_EXE_freeflowd")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn daemon_blind_replica_offline_catchup_and_live_status() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let dir_c = tempdir().unwrap();
    let work_dir = tempdir().unwrap();

    // 0. Check reported binary version matches workspace version
    let ver_out = Command::new(daemon_bin()).arg("--version").output().unwrap();
    assert!(ver_out.status.success());
    assert!(String::from_utf8_lossy(&ver_out.stdout).contains("0.1.3"));

    // 1. Start Trusted Node A (simulating Windows PC)
    let (node_a, _) = FreeFlowNode::init_vault(
        dir_a.path(),
        "WinPC",
        loopback(),
        SyncPolicy::FullReplica,
    )
    .await
    .unwrap();

    let offer_b = node_a
        .create_pairing_offer(PairingRole::BlindReplica, 300)
        .unwrap();
    let offer_b_json = offer_b.to_qr_string().unwrap();

    // 2. Pair freeflowd on Mac mini (Blind Replica) via CLI stdin
    let daemon_port = free_udp_port();
    let daemon_addr = format!("127.0.0.1:{daemon_port}");

    let mut pair_child = Command::new(daemon_bin())
        .args([
            "--data-dir",
            dir_b.path().to_str().unwrap(),
            "pair",
            "--offer",
            "-",
            "--name",
            "MacMini",
            "--bind",
            &daemon_addr,
            "--advertise-addr",
            &daemon_addr,
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    pair_child
        .stdin
        .take()
        .unwrap()
        .write_all(offer_b_json.as_bytes())
        .unwrap();

    let pair_out = tokio::task::spawn_blocking(move || pair_child.wait_with_output().unwrap())
        .await
        .unwrap();
    assert!(
        pair_out.status.success(),
        "pair failed: {}",
        String::from_utf8_lossy(&pair_out.stderr)
    );
    let pair_stdout = String::from_utf8_lossy(&pair_out.stdout);
    assert!(pair_stdout.contains("BlindReplica"));
    assert!(pair_stdout.contains("SAS Code:"));

    // 3. Launch live `freeflowd run` process
    let mut daemon = Command::new(daemon_bin())
        .args([
            "--data-dir",
            dir_b.path().to_str().unwrap(),
            "run",
            "--bind",
            &daemon_addr,
            "--advertise-addr",
            &daemon_addr,
            "--sync-interval-secs",
            "1",
            "--sweep-interval-secs",
            "1",
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();

    // Wait briefly so QUIC listener is bound
    tokio::time::sleep(Duration::from_millis(300)).await;

    // 4. Pair Trusted Node C (Windows Laptop), then take it offline
    let offer_c = node_a
        .create_pairing_offer(PairingRole::TrustedPeer, 300)
        .unwrap();
    let (node_c, _) = FreeFlowNode::pair_with_offer(
        dir_c.path(),
        "WinLaptop",
        loopback(),
        SyncPolicy::FullReplica,
        &offer_c,
    )
    .await
    .unwrap();
    node_c.shutdown().await;

    // 5. Post secret text + 1.5 MiB file on Node A while WinLaptop is offline
    let text_id = node_a
        .post_text("SSH_KEY_TEST=ok", RetentionPolicy::keep_forever())
        .await
        .unwrap();

    let src_file = work_dir.path().join("archive.bin");
    let expected_bytes: Vec<u8> = (0..1_572_864).map(|i| ((i * 13 + 7) % 251) as u8).collect();
    std::fs::write(&src_file, &expected_bytes).unwrap();

    let file_id = node_a
        .post_file(
            &src_file,
            ItemKind::File,
            Some("archive.bin".into()),
            None,
            RetentionPolicy::keep_forever(),
        )
        .await
        .unwrap();

    node_a.sync_with_peers().await.unwrap();

    // 6. Poll `freeflowd status --json` concurrently with the live daemon
    let mut synced_snapshot: Option<StatusJsonOutput> = None;
    for _ in 0..20 {
        let status_out = Command::new(daemon_bin())
            .args([
                "--data-dir",
                dir_b.path().to_str().unwrap(),
                "status",
                "--json",
            ])
            .output()
            .unwrap();
        if status_out.status.success() {
            let snap: StatusJsonOutput = serde_json::from_slice(&status_out.stdout).unwrap();
            if snap.storage.active_items == 2 && snap.storage.local_chunks_count == 2 {
                synced_snapshot = Some(snap);
                break;
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }

    let snap = synced_snapshot.expect("live freeflowd did not mirror both items + 2 chunks in time");
    assert_eq!(snap.role, PeerRole::BlindReplica);
    assert_eq!(snap.device_id.len(), 64);
    assert!(snap.device_id.chars().all(|c| c.is_ascii_hexdigit()));
    assert!(!snap.peers.is_empty());
    for peer in &snap.peers {
        assert_eq!(peer.device_id.len(), 64);
        assert!(peer.device_id.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(peer.x25519_pk.len(), 64);
        assert!(peer.x25519_pk.chars().all(|c| c.is_ascii_hexdigit()));
    }

    // 7. Take Node A offline; only live `freeflowd` Blind Replica remains
    node_a.shutdown().await;

    // 8. Bring WinLaptop back online and catch up solely from `freeflowd`
    let node_c = FreeFlowNode::open(dir_c.path(), loopback(), SyncPolicy::FullReplica)
        .await
        .unwrap();
    node_c.sync_with_peers().await.unwrap();

    let items = node_c.list_items().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(
        items
            .iter()
            .find(|i| i.item_id == text_id)
            .unwrap()
            .text_body
            .as_deref(),
        Some("SSH_KEY_TEST=ok")
    );

    let restored = work_dir.path().join("restored_archive.bin");
    node_c.download_item_blob(file_id, &restored).await.unwrap();
    assert_eq!(std::fs::read(&restored).unwrap(), expected_bytes);

    node_c.shutdown().await;
    let _ = daemon.kill();
    let _ = daemon.wait();
}
