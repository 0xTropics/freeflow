use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD as BASE64;
use freeflow_core::{
    BlobAvailability, CopyOutcome, DeviceId, FeedItemView, FreeFlowNode, ItemKind, PairingPayload,
    PairingRole, PeerRole, RetentionPolicy, SyncPolicy,
};
use qrcode::QrCode;
use qrcode::render::svg;
use tokio::sync::Mutex as AsyncMutex;
use uuid::Uuid;

use crate::clipboard::{ClipboardBackend, ClipboardCoordinator};
use crate::config::DesktopConfig;
use crate::dto::{
    AppStateDto, CopyItemResultDto, FeedItemDto, InitVaultResultDto, PairResultDto,
    PairingOfferDto, PeerDto, StorageStatsDto,
};
use crate::error::DesktopError;

pub struct DesktopController {
    data_dir: PathBuf,
    node: AsyncMutex<Option<FreeFlowNode>>,
    config: AsyncMutex<DesktopConfig>,
    clipboard: ClipboardCoordinator,
}

impl DesktopController {
    pub fn new(data_dir: PathBuf, clipboard_backend: Arc<dyn ClipboardBackend>) -> Result<Self, DesktopError> {
        let config = DesktopConfig::load_or_default(&data_dir)?;
        Ok(Self {
            data_dir,
            node: AsyncMutex::new(None),
            config: AsyncMutex::new(config),
            clipboard: ClipboardCoordinator::new(clipboard_backend),
        })
    }

    pub fn clipboard(&self) -> &ClipboardCoordinator {
        &self.clipboard
    }

    /// Loads an existing vault if `<data_dir>/freeflow.db` exists, or returns uninitialized state.
    pub async fn init_or_load(&self) -> Result<AppStateDto, DesktopError> {
        if self.data_dir.join("freeflow.db").exists() {
            let mut guard = self.node.lock().await;
            if guard.is_none() {
                let cfg = self.config.lock().await.clone();
                let bind = parse_bind_addr(&cfg.bind_addr)?;
                let adv = opt_vec(&cfg.advertise_addr);
                let opened =
                    FreeFlowNode::open_with_addrs(&self.data_dir, bind, adv, SyncPolicy::FullReplica)
                        .await?;
                *guard = Some(opened);
            }
        }
        self.get_state().await
    }

    pub async fn get_state(&self) -> Result<AppStateDto, DesktopError> {
        let cfg = self.config.lock().await.clone();
        let guard = self.node.lock().await;

        let Some(node) = guard.as_ref() else {
            return Ok(AppStateDto {
                initialized: false,
                vault_id: None,
                device_id: None,
                device_name: cfg.device_name,
                role: None,
                current_epoch: 0,
                bind_addr: cfg.bind_addr,
                advertise_addrs: cfg.advertise_addr.into_iter().collect(),
                clipboard_auto_clear_secs: cfg.clipboard_auto_clear_secs,
                default_burn_ttl_secs: cfg.default_burn_ttl_secs,
                default_burn_max_copies: cfg.default_burn_max_copies,
                connected_peers_count: 0,
                online_peer_names: Vec::new(),
                storage: None,
                peers: Vec::new(),
                items: Vec::new(),
            });
        };

        build_app_state(node, &cfg).await
    }

    pub async fn init_vault(
        &self,
        device_name: String,
        bind_addr: Option<String>,
        advertise_addr: Option<String>,
    ) -> Result<InitVaultResultDto, DesktopError> {
        let mut guard = self.node.lock().await;
        if guard.is_some() || self.data_dir.join("freeflow.db").exists() {
            return Err(DesktopError::AlreadyInitialized);
        }

        let mut cfg = self.config.lock().await;
        if !device_name.trim().is_empty() {
            cfg.device_name = device_name.trim().to_string();
        }
        if let Some(b) = bind_addr.filter(|s| !s.trim().is_empty()) {
            cfg.bind_addr = b;
        }
        if advertise_addr.is_some() {
            cfg.advertise_addr = advertise_addr.filter(|s| !s.trim().is_empty());
        }
        let bind = parse_bind_addr(&cfg.bind_addr)?;
        let adv = opt_vec(&cfg.advertise_addr);

        let (node, recovery_key) = FreeFlowNode::init_vault_with_addrs(
            &self.data_dir,
            cfg.device_name.clone(),
            bind,
            adv,
            SyncPolicy::FullReplica,
        )
        .await?;

        cfg.save(&self.data_dir)?;
        let state = build_app_state(&node, &cfg).await?;
        *guard = Some(node);

        Ok(InitVaultResultDto {
            recovery_key: recovery_key.to_printable_string(),
            state,
        })
    }

    pub async fn pair_with_offer(
        &self,
        device_name: String,
        offer_json: String,
        bind_addr: Option<String>,
        advertise_addr: Option<String>,
    ) -> Result<PairResultDto, DesktopError> {
        let mut guard = self.node.lock().await;
        if guard.is_some() || self.data_dir.join("freeflow.db").exists() {
            return Err(DesktopError::AlreadyInitialized);
        }

        let offer = PairingPayload::from_qr_string(offer_json.trim())?;
        let mut cfg = self.config.lock().await;
        if !device_name.trim().is_empty() {
            cfg.device_name = device_name.trim().to_string();
        }
        if let Some(b) = bind_addr.filter(|s| !s.trim().is_empty()) {
            cfg.bind_addr = b;
        }
        if advertise_addr.is_some() {
            cfg.advertise_addr = advertise_addr.filter(|s| !s.trim().is_empty());
        }
        let bind = parse_bind_addr(&cfg.bind_addr)?;
        let adv = opt_vec(&cfg.advertise_addr);

        let (node, sas_code) = FreeFlowNode::pair_with_offer_and_addrs(
            &self.data_dir,
            cfg.device_name.clone(),
            bind,
            adv,
            SyncPolicy::FullReplica,
            &offer,
        )
        .await?;

        cfg.save(&self.data_dir)?;
        let state = build_app_state(&node, &cfg).await?;
        *guard = Some(node);

        Ok(PairResultDto { sas_code, state })
    }

    pub async fn create_pairing_offer(
        &self,
        role: String,
        ttl_secs: Option<i64>,
    ) -> Result<PairingOfferDto, DesktopError> {
        let pairing_role = match role.trim().to_ascii_lowercase().as_str() {
            "blind_replica" | "blindreplica" | "blind-replica" => PairingRole::BlindReplica,
            "trusted" | "trusted_peer" | "trustedpeer" | "trusted-peer" => {
                PairingRole::TrustedPeer
            }
            other => {
                return Err(DesktopError::InvalidInput(format!(
                    "unknown pairing role '{other}'"
                )));
            }
        };

        let guard = self.node.lock().await;
        let node = guard.as_ref().ok_or(DesktopError::NotInitialized)?;
        let offer = node.create_pairing_offer(pairing_role, ttl_secs.unwrap_or(300))?;
        let offer_json = offer.to_qr_string()?;
        let qr = QrCode::new(offer_json.as_bytes())
            .map_err(|e| DesktopError::InvalidInput(format!("QR encode failed: {e}")))?;
        let qr_svg = qr
            .render()
            .min_dimensions(220, 220)
            .dark_color(svg::Color("#0f172a"))
            .light_color(svg::Color("#ffffff"))
            .build();

        Ok(PairingOfferDto {
            qr_svg,
            offer_json,
            role,
            expires_at_unix: offer.expires_at_unix,
        })
    }

    pub async fn post_text(
        &self,
        text: String,
        burn_mode: bool,
        custom_ttl_secs: Option<i64>,
        custom_max_copies: Option<u32>,
    ) -> Result<FeedItemDto, DesktopError> {
        if text.is_empty() {
            return Err(DesktopError::InvalidInput("text snippet is empty".into()));
        }
        let cfg = self.config.lock().await.clone();
        let retention = build_retention(&cfg, burn_mode, custom_ttl_secs, custom_max_copies);

        let guard = self.node.lock().await;
        let node = guard.as_ref().ok_or(DesktopError::NotInitialized)?;
        let item_id = node.post_text(text, retention).await?;
        let items = node.list_items()?;
        let view = items
            .into_iter()
            .find(|i| i.item_id == item_id)
            .ok_or_else(|| DesktopError::InvalidInput("created item missing".into()))?;
        Ok(map_item_dto(&view))
    }

    pub async fn push_clipboard(&self, burn_mode: bool) -> Result<FeedItemDto, DesktopError> {
        let text = self
            .clipboard
            .read_text()
            .map_err(DesktopError::Clipboard)?;
        if text.trim().is_empty() {
            return Err(DesktopError::InvalidInput("clipboard has no text".into()));
        }
        self.post_text(text, burn_mode, None, None).await
    }

    pub async fn post_file(&self, path: &Path, burn_mode: bool) -> Result<FeedItemDto, DesktopError> {
        let cfg = self.config.lock().await.clone();
        let retention = build_retention(&cfg, burn_mode, None, None);
        let kind = infer_item_kind(path);

        let guard = self.node.lock().await;
        let node = guard.as_ref().ok_or(DesktopError::NotInitialized)?;
        let item_id = node.post_file(path, kind, None, None, retention).await?;
        let items = node.list_items()?;
        let view = items
            .into_iter()
            .find(|i| i.item_id == item_id)
            .ok_or_else(|| DesktopError::InvalidInput("created file item missing".into()))?;
        Ok(map_item_dto(&view))
    }

    pub async fn copy_item(&self, item_id_str: &str) -> Result<CopyItemResultDto, DesktopError> {
        let item_id = Uuid::parse_str(item_id_str)
            .map_err(|e| DesktopError::InvalidInput(e.to_string()))?;
        let cfg = self.config.lock().await.clone();
        let guard = self.node.lock().await;
        let node = guard.as_ref().ok_or(DesktopError::NotInitialized)?;

        let items = node.list_items()?;
        let item = items
            .into_iter()
            .find(|i| i.item_id == item_id)
            .ok_or_else(|| DesktopError::InvalidInput("item not found or already burned".into()))?;
        let text = item
            .text_body
            .ok_or_else(|| DesktopError::InvalidInput("item has no text body to copy".into()))?;

        self.clipboard
            .copy_with_auto_clear(&text, cfg.clipboard_auto_clear_secs)
            .map_err(DesktopError::Clipboard)?;

        let CopyOutcome::Copied {
            count,
            max_copies,
            burned_now,
        } = node.record_copy(item_id).await?;

        Ok(CopyItemResultDto {
            copied: true,
            count,
            max_copies,
            burned_now,
            auto_clear_secs: cfg.clipboard_auto_clear_secs,
        })
    }

    pub async fn download_item(
        &self,
        item_id_str: &str,
        dest_path: &Path,
    ) -> Result<String, DesktopError> {
        let item_id = Uuid::parse_str(item_id_str)
            .map_err(|e| DesktopError::InvalidInput(e.to_string()))?;
        let guard = self.node.lock().await;
        let node = guard.as_ref().ok_or(DesktopError::NotInitialized)?;
        node.download_item_blob(item_id, dest_path).await?;
        Ok(dest_path.to_string_lossy().to_string())
    }

    pub async fn evict_local_cache(&self, item_id_str: &str) -> Result<(), DesktopError> {
        let item_id = Uuid::parse_str(item_id_str)
            .map_err(|e| DesktopError::InvalidInput(e.to_string()))?;
        let guard = self.node.lock().await;
        let node = guard.as_ref().ok_or(DesktopError::NotInitialized)?;
        node.evict_local_cache(item_id)?;
        Ok(())
    }

    pub async fn delete_item(&self, item_id_str: &str) -> Result<(), DesktopError> {
        let item_id = Uuid::parse_str(item_id_str)
            .map_err(|e| DesktopError::InvalidInput(e.to_string()))?;
        let guard = self.node.lock().await;
        let node = guard.as_ref().ok_or(DesktopError::NotInitialized)?;
        node.delete_item(item_id).await?;
        Ok(())
    }

    pub async fn revoke_device(&self, device_id_hex: &str) -> Result<(), DesktopError> {
        let target: DeviceId = device_id_hex.parse()?;
        let guard = self.node.lock().await;
        let node = guard.as_ref().ok_or(DesktopError::NotInitialized)?;
        node.revoke_device(target).await?;
        Ok(())
    }

    pub async fn sync_now(&self) -> Result<AppStateDto, DesktopError> {
        let cfg = self.config.lock().await.clone();
        let guard = self.node.lock().await;
        let node = guard.as_ref().ok_or(DesktopError::NotInitialized)?;
        node.sync_with_peers().await?;
        let _ = node.sweep_expired();
        build_app_state(node, &cfg).await
    }

    /// Lightweight background sync that avoids decrypting items or encoding thumbnails
    /// unless vault state or peer presence actually changed.
    pub async fn sync_background(&self) -> Result<bool, DesktopError> {
        let guard = self.node.lock().await;
        let Some(node) = guard.as_ref() else {
            return Ok(false);
        };

        let self_id = node.device_id();
        let before_stats = node.storage_stats()?;
        let before_online = node
            .peer_presence()
            .await
            .into_iter()
            .filter(|(id, pr)| *id != self_id && pr.online)
            .count();

        node.sync_with_peers().await?;
        let swept = node.sweep_expired().unwrap_or(0);

        let after_stats = node.storage_stats()?;
        let after_online = node
            .peer_presence()
            .await
            .into_iter()
            .filter(|(id, pr)| *id != self_id && pr.online)
            .count();

        Ok(swept > 0
            || after_stats.event_count != before_stats.event_count
            || after_stats.active_items != before_stats.active_items
            || after_stats.local_chunks_count != before_stats.local_chunks_count
            || after_online != before_online)
    }

    pub async fn clear_clipboard_now(&self) -> Result<(), DesktopError> {
        self.clipboard
            .clear_now()
            .map_err(DesktopError::Clipboard)
    }

    pub async fn update_settings(
        &self,
        clipboard_auto_clear_secs: u64,
        advertise_addr: Option<String>,
    ) -> Result<AppStateDto, DesktopError> {
        {
            let mut cfg = self.config.lock().await;
            cfg.clipboard_auto_clear_secs = clipboard_auto_clear_secs;
            cfg.advertise_addr = advertise_addr.filter(|s| !s.trim().is_empty());
            cfg.save(&self.data_dir)?;
        }
        self.get_state().await
    }

    pub async fn shutdown(&self) {
        if let Some(node) = self.node.lock().await.take() {
            node.shutdown().await;
        }
    }
}

async fn build_app_state(
    node: &FreeFlowNode,
    cfg: &DesktopConfig,
) -> Result<AppStateDto, DesktopError> {
    let self_id = node.device_id();
    let stats = node.storage_stats()?;
    let presence = node.peer_presence().await;
    let mut connected_peers_count = 0u32;
    let mut online_peer_names = Vec::new();

    let peers = node
        .list_peers()?
        .into_iter()
        .map(|p| {
            let is_self = p.device_id == self_id;
            let pres = presence.get(&p.device_id);
            let online = !is_self
                && p.revoked_at_unix.is_none()
                && pres.is_some_and(|pr| pr.online);
            if online {
                connected_peers_count += 1;
                online_peer_names.push(p.display_name.clone());
            }
            PeerDto {
                device_id: p.device_id.to_hex(),
                short_id: p.device_id.short_id(),
                display_name: p.display_name,
                role: match p.role {
                    PeerRole::Trusted => "Trusted".to_string(),
                    PeerRole::BlindReplica => "BlindReplica".to_string(),
                },
                addrs: p.addrs,
                added_at_unix: p.added_at_unix,
                revoked_at_unix: p.revoked_at_unix,
                is_self,
                online,
                last_seen_unix: pres.and_then(|pr| pr.last_seen_unix),
            }
        })
        .collect();

    let items = if node.role() == PeerRole::Trusted {
        node.list_items()?.iter().map(map_item_dto).collect()
    } else {
        Vec::new()
    };

    Ok(AppStateDto {
        initialized: true,
        vault_id: Some(node.vault_id().to_string()),
        device_id: Some(self_id.to_hex()),
        device_name: cfg.device_name.clone(),
        role: Some(match node.role() {
            PeerRole::Trusted => "Trusted".to_string(),
            PeerRole::BlindReplica => "BlindReplica".to_string(),
        }),
        current_epoch: node.current_epoch()?,
        bind_addr: node.local_addr().to_string(),
        advertise_addrs: node.advertise_addrs().to_vec(),
        clipboard_auto_clear_secs: cfg.clipboard_auto_clear_secs,
        default_burn_ttl_secs: cfg.default_burn_ttl_secs,
        default_burn_max_copies: cfg.default_burn_max_copies,
        connected_peers_count,
        online_peer_names,
        storage: Some(StorageStatsDto {
            total_items: stats.total_items,
            active_items: stats.active_items,
            burned_or_deleted_items: stats.burned_or_deleted_items,
            local_chunks_count: stats.local_chunks_count,
            local_blob_bytes: stats.local_blob_bytes,
            event_count: stats.event_count,
        }),
        peers,
        items,
    })
}

fn map_item_dto(view: &FeedItemView) -> FeedItemDto {
    let thumbnail_data_url = view
        .thumbnail_bytes
        .as_ref()
        .map(|bytes| format!("data:image/jpeg;base64,{}", BASE64.encode(bytes)));

    FeedItemDto {
        item_id: view.item_id.to_string(),
        author_short_id: view.author.short_id(),
        created_at_unix: view.created_at_unix,
        epoch: view.epoch,
        kind: match view.kind {
            ItemKind::Text => "Text".to_string(),
            ItemKind::File => "File".to_string(),
            ItemKind::Image => "Image".to_string(),
            ItemKind::Video => "Video".to_string(),
        },
        title_or_filename: view.title_or_filename.clone(),
        mime_type: view.mime_type.clone(),
        text_body: view.text_body.clone(),
        thumbnail_data_url,
        byte_size: view.byte_size,
        expires_at_unix: view.retention.expires_at_unix(),
        max_copies: view.retention.max_copies(),
        copy_count: view.copy_count,
        availability: match view.availability {
            BlobAvailability::InlineOnly => "InlineOnly".to_string(),
            BlobAvailability::Complete => "Complete".to_string(),
            BlobAvailability::Partial => "Partial".to_string(),
            BlobAvailability::RemoteOnly => "RemoteOnly".to_string(),
            BlobAvailability::Burned => "Burned".to_string(),
            BlobAvailability::Deleted => "Deleted".to_string(),
        },
    }
}

fn build_retention(
    cfg: &DesktopConfig,
    burn_mode: bool,
    custom_ttl_secs: Option<i64>,
    custom_max_copies: Option<u32>,
) -> RetentionPolicy {
    if !burn_mode && custom_ttl_secs.is_none() && custom_max_copies.is_none() {
        return RetentionPolicy::keep_forever();
    }
    let now = unix_now();
    let ttl = custom_ttl_secs.unwrap_or(cfg.default_burn_ttl_secs);
    let max_copies = custom_max_copies.unwrap_or(cfg.default_burn_max_copies);
    RetentionPolicy::burn_after_copies(max_copies, ttl, now)
}

fn infer_item_kind(path: &Path) -> ItemKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" => ItemKind::Image,
        "mp4" | "mov" | "mkv" | "webm" | "avi" => ItemKind::Video,
        _ => ItemKind::File,
    }
}

fn parse_bind_addr(raw: &str) -> Result<SocketAddr, DesktopError> {
    raw.trim()
        .parse::<SocketAddr>()
        .map_err(|e| DesktopError::InvalidInput(format!("invalid bind address '{raw}': {e}")))
}

fn opt_vec(opt: &Option<String>) -> Option<Vec<String>> {
    opt.as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| vec![s])
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
