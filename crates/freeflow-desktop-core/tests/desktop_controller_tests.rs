use std::sync::{Arc, Mutex};
use std::time::Duration;

use freeflow_desktop_core::{ClipboardBackend, ClipboardCoordinator, DesktopController};
use tempfile::tempdir;

#[derive(Default)]
struct MockClipboard {
    content: Mutex<Option<String>>,
    writes: Mutex<Vec<String>>,
}

impl MockClipboard {
    fn current(&self) -> Option<String> {
        self.content.lock().unwrap().clone()
    }
}

impl ClipboardBackend for MockClipboard {
    fn read_text(&self) -> Result<String, String> {
        self.content
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| "clipboard empty".to_string())
    }

    fn write_secret_text(&self, text: &str) -> Result<(), String> {
        *self.content.lock().unwrap() = Some(text.to_string());
        self.writes.lock().unwrap().push(text.to_string());
        Ok(())
    }

    fn clear(&self) -> Result<(), String> {
        *self.content.lock().unwrap() = None;
        Ok(())
    }
}

#[tokio::test]
async fn desktop_controller_full_lifecycle_qr_clipboard_burn_and_files() {
    let dir = tempdir().unwrap();
    let work = tempdir().unwrap();
    let clip = Arc::new(MockClipboard::default());
    let controller = DesktopController::new(dir.path().to_path_buf(), clip.clone()).unwrap();

    let state0 = controller.init_or_load().await.unwrap();
    assert!(!state0.initialized);

    let init = controller
        .init_vault("WinPC".into(), Some("127.0.0.1:0".into()), None)
        .await
        .unwrap();
    assert!(init.state.initialized);
    assert!(!init.recovery_key.is_empty());

    // Pairing offer renders valid SVG QR code
    let offer = controller
        .create_pairing_offer("blind_replica".into(), Some(300))
        .await
        .unwrap();
    assert!(offer.qr_svg.contains("<svg"));
    assert!(offer.offer_json.contains("BlindReplica"));

    // Push clipboard with burn mode (3 copies / 1h)
    clip.write_secret_text("SECRET_TOKEN=xyz123").unwrap();
    let item = controller.push_clipboard(true).await.unwrap();
    assert_eq!(item.text_body.as_deref(), Some("SECRET_TOKEN=xyz123"));
    assert_eq!(item.max_copies, Some(3));

    // Disable auto-clear for deterministic copy count test
    controller.update_settings(0, None).await.unwrap();

    let c1 = controller.copy_item(&item.item_id).await.unwrap();
    assert_eq!(c1.count, 1);
    assert!(!c1.burned_now);
    assert_eq!(clip.current().as_deref(), Some("SECRET_TOKEN=xyz123"));

    let c2 = controller.copy_item(&item.item_id).await.unwrap();
    assert_eq!(c2.count, 2);
    assert!(!c2.burned_now);

    let c3 = controller.copy_item(&item.item_id).await.unwrap();
    assert_eq!(c3.count, 3);
    assert!(c3.burned_now);
    assert!(controller.get_state().await.unwrap().items.is_empty());

    // File upload with real PNG thumbnail generation, download, cache eviction, delete
    let src = work.path().join("photo.png");
    let png_data = minimal_valid_1x1_png();
    std::fs::write(&src, &png_data).unwrap();
    let file_item = controller.post_file(&src, false).await.unwrap();
    assert_eq!(file_item.kind, "Image");
    assert_eq!(file_item.availability, "Complete");
    assert!(file_item
        .thumbnail_data_url
        .as_deref()
        .is_some_and(|u| u.starts_with("data:image/jpeg;base64,")));

    let dest = work.path().join("restored.png");
    controller.download_item(&file_item.item_id, &dest).await.unwrap();
    assert_eq!(std::fs::read(&dest).unwrap(), png_data);

    // Clear clipboard now wipes immediately
    clip.write_secret_text("TO_BE_WIPED").unwrap();
    controller.clear_clipboard_now().await.unwrap();
    assert_eq!(clip.current(), None);

    controller.evict_local_cache(&file_item.item_id).await.unwrap();
    let state_after_evict = controller.get_state().await.unwrap();
    assert_eq!(state_after_evict.items[0].availability, "RemoteOnly");

    controller.delete_item(&file_item.item_id).await.unwrap();
    assert!(controller.get_state().await.unwrap().items.is_empty());
    assert!(!controller.sync_background().await.unwrap());

    controller.shutdown().await;
}

#[tokio::test]
async fn clipboard_auto_clear_generation_prevents_stale_timer_from_wiping_newer_copy() {
    let clip = Arc::new(MockClipboard::default());
    let coord = ClipboardCoordinator::new(clip.clone());

    coord
        .copy_with_auto_clear_duration("SECRET_A", Some(Duration::from_millis(120)))
        .unwrap();
    tokio::time::sleep(Duration::from_millis(40)).await;

    coord
        .copy_with_auto_clear_duration("SECRET_B", Some(Duration::from_millis(160)))
        .unwrap();

    // At t=140ms, SECRET_A's timer has fired, but SECRET_B MUST remain intact!
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(clip.current().as_deref(), Some("SECRET_B"));

    // After SECRET_B's timer completes (~t=240ms), clipboard is cleared.
    tokio::time::sleep(Duration::from_millis(120)).await;
    assert_eq!(clip.current(), None);
}

fn minimal_valid_1x1_png() -> Vec<u8> {
    // 1x1 RGB PNG (8-bit, mint pixel)
    vec![
        0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48,
        0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
        0x00, 0x90, 0x77, 0x53, 0xde, 0x00, 0x00, 0x00, 0x0c, 0x49, 0x44, 0x41, 0x54, 0x78,
        0x9c, 0x63, 0x10, 0xd8, 0xd9, 0x08, 0x00, 0x02, 0x27, 0x01, 0x4b, 0x45, 0x09, 0x17,
        0x71, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
    ]
}
