use std::net::{IpAddr, Ipv4Addr, SocketAddr};

use freeflow_core::{FreeFlowNode, ItemKind, PairingRole, RetentionPolicy, SyncPolicy};
use freeflow_ffi::FreeFlowMobileClient;
use tempfile::tempdir;

fn loopback() -> SocketAddr {
    SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ffi_mobile_client_tiered_sync_share_upload_and_burn_after_3() {
    let host_dir = tempdir().unwrap();
    let mobile_dir = tempdir().unwrap();
    let work_dir = tempdir().unwrap();

    let (host, _) = FreeFlowNode::init_vault(
        host_dir.path(),
        "WinPC",
        loopback(),
        SyncPolicy::FullReplica,
    )
    .await
    .unwrap();

    let offer = host
        .create_pairing_offer(PairingRole::TrustedPeer, 300)
        .unwrap();
    let offer_json = offer.to_qr_string().unwrap();

    // Create FFI mobile client with 512 KiB eager threshold
    let mobile = FreeFlowMobileClient::new(
        mobile_dir.path().to_string_lossy().to_string(),
        512 * 1024,
    )
    .unwrap();
    assert!(!mobile.is_initialized());

    // Pair via blocking FFI inside spawn_blocking (since host runs on this tokio runtime)
    let mobile_pair = mobile.clone();
    let pair_res = tokio::task::spawn_blocking(move || {
        mobile_pair
            .pair_with_offer(
                "PixelPhone".into(),
                offer_json,
                "127.0.0.1:0".into(),
                None,
            )
            .unwrap()
    })
    .await
    .unwrap();
    assert_eq!(pair_res.sas_code.len(), 6);
    assert!(mobile.is_initialized());

    // Host posts a 1.5 MiB video; mobile should receive metadata only (RemoteOnly)
    let big_src = work_dir.path().join("phone_clip.mp4");
    let big_bytes: Vec<u8> = (0..1_572_864).map(|i| ((i * 7 + 3) % 253) as u8).collect();
    std::fs::write(&big_src, &big_bytes).unwrap();
    let big_id = host
        .post_file(
            &big_src,
            ItemKind::Video,
            Some("phone_clip.mp4".into()),
            None,
            RetentionPolicy::keep_forever(),
        )
        .await
        .unwrap();

    let mobile_sync = mobile.clone();
    let state = tokio::task::spawn_blocking(move || mobile_sync.sync_now().unwrap())
        .await
        .unwrap();
    assert_eq!(state.items.len(), 1);
    assert_eq!(state.items[0].availability, "RemoteOnly");
    assert_eq!(state.storage.unwrap().local_blob_bytes, 0);

    // On-demand download via FFI + verify byte-for-byte + evict cache
    let dl_dest = work_dir.path().join("downloaded_clip.mp4");
    let mobile_dl = mobile.clone();
    let dl_id = big_id.to_string();
    let dl_path = dl_dest.to_string_lossy().to_string();
    tokio::task::spawn_blocking(move || mobile_dl.download_item_blob(dl_id, dl_path).unwrap())
        .await
        .unwrap();
    assert_eq!(std::fs::read(&dl_dest).unwrap(), big_bytes);

    mobile.evict_local_cache(big_id.to_string()).unwrap();
    let mobile_state = mobile.clone();
    let post_evict = tokio::task::spawn_blocking(move || mobile_state.get_state().unwrap())
        .await
        .unwrap();
    assert_eq!(post_evict.items[0].availability, "RemoteOnly");

    // Mobile posts secret via Share Sheet flow with burn_mode=true -> copy x3 burns it
    let mobile_post = mobile.clone();
    let secret_item = tokio::task::spawn_blocking(move || {
        mobile_post
            .post_text("MOBILE_SEED_PHRASE".into(), true)
            .unwrap()
    })
    .await
    .unwrap();
    assert_eq!(secret_item.max_copies, Some(3));

    for expected_count in 1..=3 {
        let m = mobile.clone();
        let id = secret_item.item_id.clone();
        let outcome =
            tokio::task::spawn_blocking(move || m.record_copy(id).unwrap())
                .await
                .unwrap();
        assert_eq!(outcome.count, expected_count);
        assert_eq!(outcome.burned_now, expected_count == 3);
    }

    // Mobile shares a photo back to host
    let photo_src = work_dir.path().join("shared_photo.jpg");
    let photo_bytes = vec![0x4Du8; 32 * 1024];
    std::fs::write(&photo_src, &photo_bytes).unwrap();
    let mobile_share = mobile.clone();
    let photo_path = photo_src.to_string_lossy().to_string();
    let shared = tokio::task::spawn_blocking(move || {
        mobile_share
            .post_file(photo_path, Some("shared_photo.jpg".into()), false)
            .unwrap()
    })
    .await
    .unwrap();
    assert_eq!(shared.kind, "Image");

    host.sync_with_peers().await.unwrap();
    let host_items = host.list_items().unwrap();
    assert!(host_items
        .iter()
        .any(|i| i.title_or_filename == "shared_photo.jpg"));

    tokio::task::spawn_blocking(move || {
        mobile.shutdown();
        drop(mobile);
    })
    .await
    .unwrap();
    host.shutdown().await;
}
