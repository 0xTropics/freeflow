use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use freeflow_core::{
    BlobAvailability, CopyOutcome, CoreError, FreeFlowNode, ItemKind, PairingRole, PeerRole,
    RetentionPolicy, SyncPolicy,
};
use tempfile::tempdir;

fn loopback() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

fn deterministic_bytes(len: usize, seed: u8) -> Vec<u8> {
    let mut out = Vec::with_capacity(len);
    let mut x = seed.wrapping_add(17);
    for i in 0..len {
        x = x.wrapping_mul(31).wrapping_add((i & 0xff) as u8).rotate_left(3);
        out.push(x);
    }
    out
}

fn write_test_file(path: &Path, data: &[u8]) {
    std::fs::write(path, data).unwrap();
}

#[tokio::test]
async fn offline_catchup_via_blind_replica_and_key_isolation() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let dir_c = tempdir().unwrap();
    let work_dir = tempdir().unwrap();

    let (node_a, _rk) = FreeFlowNode::init_vault(
        dir_a.path(),
        "WinPC",
        loopback(),
        SyncPolicy::FullReplica,
    )
    .await
    .unwrap();

    // Pair Mac mini as Blind Replica
    let offer_b = node_a
        .create_pairing_offer(PairingRole::BlindReplica, 300)
        .unwrap();
    let (node_b, _sas_b) = FreeFlowNode::pair_with_offer(
        dir_b.path(),
        "MacMini",
        loopback(),
        SyncPolicy::FullReplica,
        &offer_b,
    )
    .await
    .unwrap();
    assert_eq!(node_b.role(), PeerRole::BlindReplica);

    // Blind Replica strictly refuses read/write vault operations
    assert!(matches!(
        node_b.list_items(),
        Err(CoreError::BlindReplicaReadOnly)
    ));
    assert!(matches!(
        node_b
            .post_text("nope", RetentionPolicy::keep_forever())
            .await,
        Err(CoreError::BlindReplicaReadOnly)
    ));

    // Pair Windows Laptop as Trusted Peer
    let offer_c = node_a
        .create_pairing_offer(PairingRole::TrustedPeer, 300)
        .unwrap();
    let (node_c, _sas_c) = FreeFlowNode::pair_with_offer(
        dir_c.path(),
        "WinLaptop",
        loopback(),
        SyncPolicy::FullReplica,
        &offer_c,
    )
    .await
    .unwrap();
    assert_eq!(node_c.role(), PeerRole::Trusted);

    // Shut down WinLaptop before posting on WinPC
    node_c.shutdown().await;

    let text_id = node_a
        .post_text("API_KEY=ff_live_987654", RetentionPolicy::keep_forever())
        .await
        .unwrap();

    let src_file = work_dir.path().join("clip.bin");
    let expected_bytes = deterministic_bytes(2_621_440, 0x3A); // 2.5 MiB -> 3 chunks
    write_test_file(&src_file, &expected_bytes);

    let file_id = node_a
        .post_file(
            &src_file,
            ItemKind::Video,
            Some("clip.bin".into()),
            None,
            RetentionPolicy::keep_forever(),
        )
        .await
        .unwrap();

    node_a.sync_with_peers().await.unwrap();
    let b_stats = node_b.storage_stats().unwrap();
    assert_eq!(b_stats.local_chunks_count, 3);
    assert_eq!(b_stats.active_items, 2);

    // Take WinPC completely offline; only Blind Replica MacMini remains online
    node_a.shutdown().await;

    // Bring WinLaptop back online and catch up solely from Blind Replica
    let node_c = FreeFlowNode::open(dir_c.path(), loopback(), SyncPolicy::FullReplica)
        .await
        .unwrap();
    node_c.sync_with_peers().await.unwrap();

    let items = node_c.list_items().unwrap();
    assert_eq!(items.len(), 2);
    let text_item = items.iter().find(|i| i.item_id == text_id).unwrap();
    assert_eq!(text_item.text_body.as_deref(), Some("API_KEY=ff_live_987654"));

    let restored_file = work_dir.path().join("restored_clip.bin");
    node_c
        .download_item_blob(file_id, &restored_file)
        .await
        .unwrap();
    assert_eq!(std::fs::read(&restored_file).unwrap(), expected_bytes);

    node_b.shutdown().await;
    node_c.shutdown().await;
}

#[tokio::test]
async fn burn_after_3_copies_and_ttl_expiry_shred_across_mesh() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let dir_c = tempdir().unwrap();
    let work_dir = tempdir().unwrap();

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
    let (node_b, _) = FreeFlowNode::pair_with_offer(
        dir_b.path(),
        "MacMini",
        loopback(),
        SyncPolicy::FullReplica,
        &offer_b,
    )
    .await
    .unwrap();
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

    let secret_id = node_a
        .post_text(
            "twelve word seed phrase example",
            RetentionPolicy::burn_after_copies(3, 3600, unix_now()),
        )
        .await
        .unwrap();

    node_c.sync_with_peers().await.unwrap();

    // Copy 1 on A
    assert_eq!(
        node_a.record_copy(secret_id).await.unwrap(),
        CopyOutcome::Copied {
            count: 1,
            max_copies: Some(3),
            burned_now: false,
        }
    );

    // Copy 2 on C
    node_c.sync_with_peers().await.unwrap();
    assert_eq!(
        node_c.record_copy(secret_id).await.unwrap(),
        CopyOutcome::Copied {
            count: 2,
            max_copies: Some(3),
            burned_now: false,
        }
    );
    assert_eq!(node_c.list_items().unwrap().len(), 1);

    // Copy 3 on C triggers burn everywhere
    assert_eq!(
        node_c.record_copy(secret_id).await.unwrap(),
        CopyOutcome::Copied {
            count: 3,
            max_copies: Some(3),
            burned_now: true,
        }
    );
    assert!(node_c.list_items().unwrap().is_empty());
    assert!(matches!(
        node_c.record_copy(secret_id).await,
        Err(CoreError::ItemBurnedOrDeleted(_))
    ));

    node_a.sync_with_peers().await.unwrap();
    assert!(node_a.list_items().unwrap().is_empty());
    let b_stats = node_b.storage_stats().unwrap();
    assert_eq!(b_stats.active_items, 0);
    assert_eq!(b_stats.burned_or_deleted_items, 1);

    // Also test TTL expiry sweep shreds encrypted chunks on disk
    let ttl_file = work_dir.path().join("ephemeral.dat");
    write_test_file(&ttl_file, &deterministic_bytes(64 * 1024, 0x77));
    let _ttl_id = node_a
        .post_file(
            &ttl_file,
            ItemKind::File,
            None,
            None,
            RetentionPolicy::expires_in(1, unix_now()),
        )
        .await
        .unwrap();

    assert_eq!(node_a.storage_stats().unwrap().local_chunks_count, 1);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(node_a.sweep_expired().unwrap(), 1);
    assert_eq!(node_a.storage_stats().unwrap().local_chunks_count, 0);
    assert!(node_a.list_items().unwrap().is_empty());

    node_a.shutdown().await;
    node_b.shutdown().await;
    node_c.shutdown().await;
}

#[tokio::test]
async fn tiered_sync_on_demand_download_and_cache_eviction() {
    let dir_a = tempdir().unwrap();
    let dir_b = tempdir().unwrap();
    let dir_d = tempdir().unwrap();
    let work_dir = tempdir().unwrap();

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
    let (node_b, _) = FreeFlowNode::pair_with_offer(
        dir_b.path(),
        "MacMini",
        loopback(),
        SyncPolicy::FullReplica,
        &offer_b,
    )
    .await
    .unwrap();

    // Android-style OnDemand policy with 512 KiB eager threshold
    let offer_d = node_a
        .create_pairing_offer(PairingRole::TrustedPeer, 300)
        .unwrap();
    let (node_d, _) = FreeFlowNode::pair_with_offer(
        dir_d.path(),
        "AndroidPhone",
        loopback(),
        SyncPolicy::OnDemand {
            eager_threshold_bytes: 512 * 1024,
        },
        &offer_d,
    )
    .await
    .unwrap();

    let big_file = work_dir.path().join("photo_archive.zip");
    let big_bytes = deterministic_bytes(1_572_864, 0x91); // 1.5 MiB -> 2 chunks
    write_test_file(&big_file, &big_bytes);

    let item_id = node_a
        .post_file(
            &big_file,
            ItemKind::File,
            Some("photo_archive.zip".into()),
            None,
            RetentionPolicy::keep_forever(),
        )
        .await
        .unwrap();

    node_b.sync_with_peers().await.unwrap();
    node_d.sync_with_peers().await.unwrap();

    // Presence reports active QUIC peers as online
    let d_presence = node_d.peer_presence().await;
    assert!(d_presence.get(&node_a.device_id()).is_some_and(|p| p.online));

    // Blind Replica eagerly mirrored all 2 chunks; Android kept metadata only
    assert_eq!(node_b.storage_stats().unwrap().local_chunks_count, 2);
    assert_eq!(node_d.storage_stats().unwrap().local_blob_bytes, 0);
    let d_items = node_d.list_items().unwrap();
    assert_eq!(d_items.len(), 1);
    assert_eq!(d_items[0].availability, BlobAvailability::RemoteOnly);

    // On-demand download succeeds and verifies BLAKE3 + AEAD
    let downloaded = work_dir.path().join("downloaded.zip");
    node_d
        .download_item_blob(item_id, &downloaded)
        .await
        .unwrap();
    assert_eq!(std::fs::read(&downloaded).unwrap(), big_bytes);
    assert_eq!(
        node_d.list_items().unwrap()[0].availability,
        BlobAvailability::Complete
    );
    assert!(node_d.storage_stats().unwrap().local_blob_bytes > 0);

    // Evicting local cache on Android frees phone space without harming MacMini replica
    node_d.evict_local_cache(item_id).unwrap();
    assert_eq!(node_d.storage_stats().unwrap().local_blob_bytes, 0);
    assert_eq!(
        node_d.list_items().unwrap()[0].availability,
        BlobAvailability::RemoteOnly
    );
    assert_eq!(node_b.storage_stats().unwrap().local_chunks_count, 2);

    node_a.shutdown().await;
    node_b.shutdown().await;
    node_d.shutdown().await;
}

#[tokio::test]
async fn device_revocation_bumps_epoch_and_blocks_revoked_peer() {
    let dir_a = tempdir().unwrap();
    let dir_c = tempdir().unwrap();
    let dir_d = tempdir().unwrap();

    let (node_a, _) = FreeFlowNode::init_vault(
        dir_a.path(),
        "WinPC",
        loopback(),
        SyncPolicy::FullReplica,
    )
    .await
    .unwrap();
    let offer_c = node_a
        .create_pairing_offer(PairingRole::TrustedPeer, 300)
        .unwrap();
    let (node_c, _) = FreeFlowNode::pair_with_offer(
        dir_c.path(),
        "LostLaptop",
        loopback(),
        SyncPolicy::FullReplica,
        &offer_c,
    )
    .await
    .unwrap();
    let offer_d = node_a
        .create_pairing_offer(PairingRole::TrustedPeer, 300)
        .unwrap();
    let (node_d, _) = FreeFlowNode::pair_with_offer(
        dir_d.path(),
        "AndroidPhone",
        loopback(),
        SyncPolicy::FullReplica,
        &offer_d,
    )
    .await
    .unwrap();

    node_a
        .post_text("epoch-1-item", RetentionPolicy::keep_forever())
        .await
        .unwrap();
    node_c.sync_with_peers().await.unwrap();
    node_d.sync_with_peers().await.unwrap();
    assert_eq!(node_c.list_items().unwrap().len(), 1);

    // Revoke LostLaptop -> rotates epoch from 1 to 2
    node_a.revoke_device(node_c.device_id()).await.unwrap();
    assert_eq!(node_a.current_epoch().unwrap(), 2);

    // Post secret under Epoch 2
    node_a
        .post_text("epoch-2-top-secret", RetentionPolicy::keep_forever())
        .await
        .unwrap();

    // Remaining trusted peer D receives Epoch 2 and decrypts the new item
    node_d.sync_with_peers().await.unwrap();
    assert_eq!(node_d.current_epoch().unwrap(), 2);
    let d_items = node_d.list_items().unwrap();
    assert!(d_items.iter().any(|i| i.text_body.as_deref() == Some("epoch-2-top-secret")));

    // Revoked peer C is rejected at TLS/QUIC layer and stays stuck at Epoch 1
    node_c.sync_with_peers().await.unwrap();
    assert_eq!(node_c.current_epoch().unwrap(), 1);
    let c_items = node_c.list_items().unwrap();
    assert_eq!(c_items.len(), 1);
    assert!(!c_items.iter().any(|i| i.text_body.as_deref() == Some("epoch-2-top-secret")));

    node_a.shutdown().await;
    node_c.shutdown().await;
    node_d.shutdown().await;
}

#[tokio::test]
async fn unpaired_device_cannot_pair_with_wrong_token_or_connect() {
    let dir_a = tempdir().unwrap();
    let dir_rogue = tempdir().unwrap();

    let (node_a, _) = FreeFlowNode::init_vault(
        dir_a.path(),
        "WinPC",
        loopback(),
        SyncPolicy::FullReplica,
    )
    .await
    .unwrap();

    let mut bad_offer = node_a
        .create_pairing_offer(PairingRole::TrustedPeer, 300)
        .unwrap();
    bad_offer.token[0] ^= 0xff; // Tamper pairing token

    let res = FreeFlowNode::pair_with_offer(
        dir_rogue.path(),
        "RogueDevice",
        loopback(),
        SyncPolicy::FullReplica,
        &bad_offer,
    )
    .await;
    assert!(matches!(res, Err(CoreError::PairingRejected(_))));

    node_a.shutdown().await;
}
