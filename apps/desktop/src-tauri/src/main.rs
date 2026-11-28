#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod clipboard;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use freeflow_desktop_core::{
    AppStateDto, CopyItemResultDto, DesktopController, FeedItemDto, InitVaultResultDto,
    PairResultDto, PairingOfferDto,
};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{Emitter, Manager, State};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use crate::clipboard::OsClipboardBackend;

struct AppHandleState {
    controller: Arc<DesktopController>,
}

fn map_err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::command]
async fn get_state(state: State<'_, AppHandleState>) -> Result<AppStateDto, String> {
    state.controller.get_state().await.map_err(map_err)
}

#[tauri::command]
async fn init_vault(
    state: State<'_, AppHandleState>,
    device_name: String,
    bind_addr: Option<String>,
    advertise_addr: Option<String>,
) -> Result<InitVaultResultDto, String> {
    state
        .controller
        .init_vault(device_name, bind_addr, advertise_addr)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn pair_with_offer(
    state: State<'_, AppHandleState>,
    device_name: String,
    offer_json: String,
    bind_addr: Option<String>,
    advertise_addr: Option<String>,
) -> Result<PairResultDto, String> {
    state
        .controller
        .pair_with_offer(device_name, offer_json, bind_addr, advertise_addr)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn create_pairing_offer(
    state: State<'_, AppHandleState>,
    role: String,
    ttl_secs: Option<i64>,
) -> Result<PairingOfferDto, String> {
    state
        .controller
        .create_pairing_offer(role, ttl_secs)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn post_text(
    state: State<'_, AppHandleState>,
    text: String,
    burn_mode: bool,
) -> Result<FeedItemDto, String> {
    state
        .controller
        .post_text(text, burn_mode, None, None)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn push_clipboard(
    state: State<'_, AppHandleState>,
    burn_mode: bool,
) -> Result<FeedItemDto, String> {
    state
        .controller
        .push_clipboard(burn_mode)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn post_file(
    state: State<'_, AppHandleState>,
    path: String,
    burn_mode: bool,
) -> Result<FeedItemDto, String> {
    state
        .controller
        .post_file(PathBuf::from(path).as_path(), burn_mode)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn copy_item(
    state: State<'_, AppHandleState>,
    item_id: String,
) -> Result<CopyItemResultDto, String> {
    state.controller.copy_item(&item_id).await.map_err(map_err)
}

#[tauri::command]
async fn download_item(
    state: State<'_, AppHandleState>,
    item_id: String,
    dest_path: String,
) -> Result<String, String> {
    state
        .controller
        .download_item(&item_id, PathBuf::from(dest_path).as_path())
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn evict_local_cache(state: State<'_, AppHandleState>, item_id: String) -> Result<(), String> {
    state
        .controller
        .evict_local_cache(&item_id)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn delete_item(state: State<'_, AppHandleState>, item_id: String) -> Result<(), String> {
    state
        .controller
        .delete_item(&item_id)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn revoke_device(state: State<'_, AppHandleState>, device_id: String) -> Result<(), String> {
    state
        .controller
        .revoke_device(&device_id)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn sync_now(state: State<'_, AppHandleState>) -> Result<AppStateDto, String> {
    state.controller.sync_now().await.map_err(map_err)
}

#[tauri::command]
async fn update_settings(
    state: State<'_, AppHandleState>,
    clipboard_auto_clear_secs: u64,
    advertise_addr: Option<String>,
) -> Result<AppStateDto, String> {
    state
        .controller
        .update_settings(clipboard_auto_clear_secs, advertise_addr)
        .await
        .map_err(map_err)
}

#[tauri::command]
async fn clear_clipboard_now(state: State<'_, AppHandleState>) -> Result<(), String> {
    state
        .controller
        .clear_clipboard_now()
        .await
        .map_err(map_err)
}

fn toggle_main_window(app: &tauri::AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        if win.is_visible().unwrap_or(false) {
            let _ = win.hide();
        } else {
            let _ = win.show();
            let _ = win.set_focus();
            let _ = app.emit("freeflow://updated", ());
        }
    }
}

fn main() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .setup(|app| {
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("resolve OS app data dir");
            let controller = Arc::new(
                DesktopController::new(data_dir, Arc::new(OsClipboardBackend))
                    .expect("init desktop controller"),
            );

            let boot_controller = Arc::clone(&controller);
            let boot_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                if let Err(err) = boot_controller.init_or_load().await {
                    warn!(error = %err, "failed to auto-load vault on startup");
                }
                let _ = boot_handle.emit("freeflow://updated", ());
            });

            // Lightweight diff-aware background mesh sync loop (every 30s)
            let sync_controller = Arc::clone(&controller);
            let sync_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_secs(30));
                tick.tick().await;
                loop {
                    tick.tick().await;
                    if let Ok(true) = sync_controller.sync_background().await {
                        let visible = sync_handle
                            .get_webview_window("main")
                            .and_then(|w| w.is_visible().ok())
                            .unwrap_or(false);
                        if visible {
                            let _ = sync_handle.emit("freeflow://updated", ());
                        }
                    }
                }
            });

            // System tray / menu bar menu
            let show_item = MenuItem::with_id(app, "toggle", "Show / Hide FreeFlow", true, None::<&str>)?;
            let clip_item = MenuItem::with_id(app, "push_clip", "Push Clipboard", true, None::<&str>)?;
            let sync_item = MenuItem::with_id(app, "sync", "Sync Mesh Now", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_item, &clip_item, &sync_item, &quit_item])?;

            let tray_controller = Arc::clone(&controller);
            let mut tray_builder = TrayIconBuilder::new()
                .tooltip("FreeFlow")
                .menu(&menu)
                .on_menu_event(move |app_handle, event| match event.id.as_ref() {
                    "toggle" => toggle_main_window(app_handle),
                    "push_clip" => {
                        let ctrl = Arc::clone(&tray_controller);
                        let handle = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            if ctrl.push_clipboard(false).await.is_ok() {
                                let _ = handle.emit("freeflow://updated", ());
                            }
                        });
                    }
                    "sync" => {
                        let ctrl = Arc::clone(&tray_controller);
                        let handle = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            if ctrl.sync_now().await.is_ok() {
                                let _ = handle.emit("freeflow://updated", ());
                            }
                        });
                    }
                    "quit" => {
                        let ctrl = Arc::clone(&tray_controller);
                        let handle = app_handle.clone();
                        tauri::async_runtime::spawn(async move {
                            ctrl.shutdown().await;
                            handle.exit(0);
                        });
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        toggle_main_window(tray.app_handle());
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }

            tray_builder.build(app)?;

            // Global hotkey: Ctrl+Shift+C (Windows) / Cmd+Shift+C (macOS)
            let shortcut = Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyC);
            let win_shortcut = Shortcut::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyC);
            let active_shortcut = if cfg!(target_os = "macos") {
                shortcut
            } else {
                win_shortcut
            };

            let sc_controller = Arc::clone(&controller);
            let sc_handle = app.handle().clone();
            if let Err(err) = app.global_shortcut().on_shortcut(active_shortcut, move |_app, _sc, event| {
                if event.state() == ShortcutState::Pressed {
                    let ctrl = Arc::clone(&sc_controller);
                    let handle = sc_handle.clone();
                    tauri::async_runtime::spawn(async move {
                        match ctrl.push_clipboard(false).await {
                            Ok(_) => {
                                info!("global shortcut pushed clipboard to mesh");
                                let _ = handle.emit("freeflow://updated", ());
                            }
                            Err(e) => warn!(error = %e, "global shortcut push failed"),
                        }
                    });
                }
            }) {
                warn!(error = %err, "failed to register global clipboard hotkey");
            }

            app.manage(AppHandleState { controller });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_state,
            init_vault,
            pair_with_offer,
            create_pairing_offer,
            post_text,
            push_clipboard,
            post_file,
            copy_item,
            download_item,
            evict_local_cache,
            delete_item,
            revoke_device,
            sync_now,
            update_settings,
            clear_clipboard_now,
        ])
        .run(tauri::generate_context!())
        .expect("error running FreeFlow desktop application");
}
