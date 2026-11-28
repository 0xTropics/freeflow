use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use freeflow_core::{
    BlobAvailability, CopyOutcome, CoreError, DeviceId, FeedItemView, FreeFlowNode, ItemKind,
    PairingPayload, PairingRole, PeerRole, RetentionPolicy, SyncPolicy,
};
use freeflow_crypto::CryptoError;
use thiserror::Error;
use uuid::Uuid;

uniffi::setup_scaffolding!();

const DEFAULT_BURN_TTL_SECS: i64 = 3600;
const DEFAULT_BURN_MAX_COPIES: u32 = 3;

#[derive(Debug, Error, uniffi::Error)]
#[uniffi(flat_error)]
pub enum FfiError {
    #[error("vault is not initialized")]
    NotInitialized,

    #[error("vault is already initialized")]
    AlreadyInitialized,

    #[error("core error: {0}")]
    Core(#[from] CoreError),

    #[error("crypto error: {0}")]
    Crypto(#[from] CryptoError),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("runtime error: {0}")]
    Runtime(String),
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiStorageStats {
    pub total_items: u64,
    pub active_items: u64,
    pub burned_or_deleted_items: u64,
    pub local_chunks_count: u64,
    pub local_blob_bytes: u64,
    pub event_count: u64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPeer {
    pub device_id: String,
    pub short_id: String,
    pub display_name: String,
    pub role: String,
    pub addrs: Vec<String>,
    pub added_at_unix: i64,
    pub revoked_at_unix: Option<i64>,
    pub is_self: bool,
    pub online: bool,
    pub last_seen_unix: Option<i64>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiFeedItem {
    pub item_id: String,
    pub author_short_id: String,
    pub created_at_unix: i64,
    pub epoch: u64,
    pub kind: String,
    pub title_or_filename: String,
    pub mime_type: String,
    pub text_body: Option<String>,
    pub thumbnail_bytes: Option<Vec<u8>>,
    pub byte_size: u64,
    pub expires_at_unix: Option<i64>,
    pub max_copies: Option<u32>,
    pub copy_count: u32,
    pub availability: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiNodeState {
    pub initialized: bool,
    pub vault_id: Option<String>,
    pub device_id: Option<String>,
    pub role: Option<String>,
    pub current_epoch: u64,
    pub local_addr: Option<String>,
    pub connected_peers_count: u32,
    pub online_peer_names: Vec<String>,
    pub storage: Option<FfiStorageStats>,
    pub peers: Vec<FfiPeer>,
    pub items: Vec<FfiFeedItem>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiInitResult {
    pub recovery_key: String,
    pub state: FfiNodeState,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPairResult {
    pub sas_code: String,
    pub state: FfiNodeState,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiPairingOffer {
    pub offer_json: String,
    pub role: String,
    pub expires_at_unix: i64,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiCopyOutcome {
    pub count: u32,
    pub max_copies: Option<u32>,
    pub burned_now: bool,
}

#[derive(uniffi::Object)]
pub struct FreeFlowMobileClient {
    data_dir: PathBuf,
    eager_threshold_bytes: u64,
    rt: tokio::runtime::Runtime,
    node: Mutex<Option<FreeFlowNode>>,
}

#[uniffi::export]
impl FreeFlowMobileClient {
    #[uniffi::constructor]
    pub fn new(data_dir: String, eager_threshold_bytes: u64) -> Result<Arc<Self>, FfiError> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| FfiError::Runtime(e.to_string()))?;

        Ok(Arc::new(Self {
            data_dir: PathBuf::from(data_dir),
            eager_threshold_bytes,
            rt,
            node: Mutex::new(None),
        }))
    }

    pub fn is_initialized(&self) -> bool {
        self.data_dir.join("freeflow.db").exists()
    }

    pub fn open_if_exists(
        &self,
        bind_addr: String,
        advertise_addr: Option<String>,
    ) -> Result<FfiNodeState, FfiError> {
        if !self.is_initialized() {
            return Ok(empty_state());
        }

        let mut guard = self.node.lock().unwrap();
        if guard.is_none() {
            let bind = parse_socket_addr(&bind_addr)?;
            let adv = opt_addrs(advertise_addr);
            let policy = self.sync_policy();
            let opened = self
                .rt
                .block_on(FreeFlowNode::open_with_addrs(&self.data_dir, bind, adv, policy))?;
            *guard = Some(opened);
        }

        let node = guard.as_ref().ok_or(FfiError::NotInitialized)?.clone();
        drop(guard);
        self.build_state_async(&node)
    }

    pub fn init_vault(
        &self,
        device_name: String,
        bind_addr: String,
        advertise_addr: Option<String>,
    ) -> Result<FfiInitResult, FfiError> {
        let mut guard = self.node.lock().unwrap();
        if guard.is_some() || self.is_initialized() {
            return Err(FfiError::AlreadyInitialized);
        }

        let bind = parse_socket_addr(&bind_addr)?;
        let adv = opt_addrs(advertise_addr);
        let policy = self.sync_policy();

        let (node, recovery_key) = self.rt.block_on(FreeFlowNode::init_vault_with_addrs(
            &self.data_dir,
            device_name,
            bind,
            adv,
            policy,
        ))?;

        let state = self.build_state_async(&node)?;
        *guard = Some(node);
        Ok(FfiInitResult {
            recovery_key: recovery_key.to_printable_string(),
            state,
        })
    }

    pub fn pair_with_offer(
        &self,
        device_name: String,
        offer_json: String,
        bind_addr: String,
        advertise_addr: Option<String>,
    ) -> Result<FfiPairResult, FfiError> {
        let mut guard = self.node.lock().unwrap();
        if guard.is_some() || self.is_initialized() {
            return Err(FfiError::AlreadyInitialized);
        }

        let offer = PairingPayload::from_qr_string(offer_json.trim())?;
        let bind = parse_socket_addr(&bind_addr)?;
        let adv = opt_addrs(advertise_addr);
        let policy = self.sync_policy();

        let (node, sas_code) = self.rt.block_on(FreeFlowNode::pair_with_offer_and_addrs(
            &self.data_dir,
            device_name,
            bind,
            adv,
            policy,
            &offer,
        ))?;

        let state = self.build_state_async(&node)?;
        *guard = Some(node);
        Ok(FfiPairResult { sas_code, state })
    }

    pub fn create_pairing_offer(
        &self,
        role: String,
        ttl_secs: i64,
    ) -> Result<FfiPairingOffer, FfiError> {
        let pairing_role = match role.trim().to_ascii_lowercase().as_str() {
            "blind_replica" | "blindreplica" | "blind-replica" => PairingRole::BlindReplica,
            "trusted" | "trusted_peer" | "trustedpeer" | "trusted-peer" => {
                PairingRole::TrustedPeer
            }
            other => {
                return Err(FfiError::InvalidInput(format!(
                    "unknown pairing role '{other}'"
                )));
            }
        };

        let guard = self.node.lock().unwrap();
        let node = guard.as_ref().ok_or(FfiError::NotInitialized)?;
        let offer = node.create_pairing_offer(pairing_role, ttl_secs)?;
        Ok(FfiPairingOffer {
            offer_json: offer.to_qr_string()?,
            role,
            expires_at_unix: offer.expires_at_unix,
        })
    }

    pub fn get_state(&self) -> Result<FfiNodeState, FfiError> {
        let guard = self.node.lock().unwrap();
        let Some(node) = guard.as_ref().cloned() else {
            return Ok(empty_state());
        };
        drop(guard);
        self.build_state_async(&node)
    }

    pub fn sync_now(&self) -> Result<FfiNodeState, FfiError> {
        let node = self.clone_node()?;
        self.rt.block_on(node.sync_with_peers())?;
        let _ = node.sweep_expired();
        self.build_state_async(&node)
    }

    pub fn post_text(&self, text: String, burn_mode: bool) -> Result<FfiFeedItem, FfiError> {
        if text.is_empty() {
            return Err(FfiError::InvalidInput("text snippet is empty".into()));
        }
        let node = self.clone_node()?;
        let retention = build_retention(burn_mode);
        let item_id = self.rt.block_on(node.post_text(text, retention))?;
        find_item_view(&node, item_id)
    }

    pub fn post_file(
        &self,
        file_path: String,
        display_name: Option<String>,
        burn_mode: bool,
    ) -> Result<FfiFeedItem, FfiError> {
        let node = self.clone_node()?;
        let path = PathBuf::from(file_path);
        let kind = infer_kind(display_name.as_deref(), &path);
        let retention = build_retention(burn_mode);
        let item_id = self
            .rt
            .block_on(node.post_file(&path, kind, display_name, None, retention))?;
        find_item_view(&node, item_id)
    }

    pub fn record_copy(&self, item_id: String) -> Result<FfiCopyOutcome, FfiError> {
        let uuid = Uuid::parse_str(&item_id).map_err(|e| FfiError::InvalidInput(e.to_string()))?;
        let node = self.clone_node()?;
        let CopyOutcome::Copied {
            count,
            max_copies,
            burned_now,
        } = self.rt.block_on(node.record_copy(uuid))?;
        Ok(FfiCopyOutcome {
            count,
            max_copies,
            burned_now,
        })
    }

    pub fn download_item_blob(
        &self,
        item_id: String,
        dest_path: String,
    ) -> Result<String, FfiError> {
        let uuid = Uuid::parse_str(&item_id).map_err(|e| FfiError::InvalidInput(e.to_string()))?;
        let node = self.clone_node()?;
        let dest = PathBuf::from(&dest_path);
        self.rt.block_on(node.download_item_blob(uuid, &dest))?;
        Ok(dest_path)
    }

    pub fn evict_local_cache(&self, item_id: String) -> Result<(), FfiError> {
        let uuid = Uuid::parse_str(&item_id).map_err(|e| FfiError::InvalidInput(e.to_string()))?;
        let node = self.clone_node()?;
        node.evict_local_cache(uuid)?;
        Ok(())
    }

    pub fn delete_item(&self, item_id: String) -> Result<(), FfiError> {
        let uuid = Uuid::parse_str(&item_id).map_err(|e| FfiError::InvalidInput(e.to_string()))?;
        let node = self.clone_node()?;
        self.rt.block_on(node.delete_item(uuid))?;
        Ok(())
    }

    pub fn revoke_device(&self, device_id_hex: String) -> Result<(), FfiError> {
        let target: DeviceId = device_id_hex.parse()?;
        let node = self.clone_node()?;
        self.rt.block_on(node.revoke_device(target))?;
        Ok(())
    }

    pub fn shutdown(&self) {
        let taken = self.node.lock().unwrap().take();
        if let Some(node) = taken {
            self.rt.block_on(node.shutdown());
        }
    }
}

impl FreeFlowMobileClient {
    fn sync_policy(&self) -> SyncPolicy {
        SyncPolicy::OnDemand {
            eager_threshold_bytes: self.eager_threshold_bytes,
        }
    }

    fn clone_node(&self) -> Result<FreeFlowNode, FfiError> {
        self.node
            .lock()
            .unwrap()
            .clone()
            .ok_or(FfiError::NotInitialized)
    }

    fn build_state_async(&self, node: &FreeFlowNode) -> Result<FfiNodeState, FfiError> {
        let presence = self.rt.block_on(node.peer_presence());
        build_state(node, &presence)
    }
}

fn empty_state() -> FfiNodeState {
    FfiNodeState {
        initialized: false,
        vault_id: None,
        device_id: None,
        role: None,
        current_epoch: 0,
        local_addr: None,
        connected_peers_count: 0,
        online_peer_names: Vec::new(),
        storage: None,
        peers: Vec::new(),
        items: Vec::new(),
    }
}

fn build_state(
    node: &FreeFlowNode,
    presence: &std::collections::HashMap<DeviceId, freeflow_core::PeerPresence>,
) -> Result<FfiNodeState, FfiError> {
    let self_id = node.device_id();
    let stats = node.storage_stats()?;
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
            FfiPeer {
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
        node.list_items()?.iter().map(map_item_view).collect()
    } else {
        Vec::new()
    };

    Ok(FfiNodeState {
        initialized: true,
        vault_id: Some(node.vault_id().to_string()),
        device_id: Some(self_id.to_hex()),
        role: Some(match node.role() {
            PeerRole::Trusted => "Trusted".to_string(),
            PeerRole::BlindReplica => "BlindReplica".to_string(),
        }),
        current_epoch: node.current_epoch()?,
        local_addr: Some(node.local_addr().to_string()),
        connected_peers_count,
        online_peer_names,
        storage: Some(FfiStorageStats {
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

fn find_item_view(node: &FreeFlowNode, item_id: Uuid) -> Result<FfiFeedItem, FfiError> {
    let items = node.list_items()?;
    let view = items
        .into_iter()
        .find(|i| i.item_id == item_id)
        .ok_or_else(|| FfiError::InvalidInput("created item missing from feed".into()))?;
    Ok(map_item_view(&view))
}

fn map_item_view(view: &FeedItemView) -> FfiFeedItem {
    FfiFeedItem {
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
        thumbnail_bytes: view.thumbnail_bytes.clone(),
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

fn build_retention(burn_mode: bool) -> RetentionPolicy {
    if !burn_mode {
        RetentionPolicy::keep_forever()
    } else {
        RetentionPolicy::burn_after_copies(DEFAULT_BURN_MAX_COPIES, DEFAULT_BURN_TTL_SECS, unix_now())
    }
}

fn infer_kind(display_name: Option<&str>, path: &Path) -> ItemKind {
    let ext = display_name
        .and_then(|n| Path::new(n).extension().and_then(|e| e.to_str()))
        .or_else(|| path.extension().and_then(|e| e.to_str()))
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" => ItemKind::Image,
        "mp4" | "mov" | "mkv" | "webm" | "avi" => ItemKind::Video,
        _ => ItemKind::File,
    }
}

fn parse_socket_addr(raw: &str) -> Result<SocketAddr, FfiError> {
    raw.trim()
        .parse::<SocketAddr>()
        .map_err(|e| FfiError::InvalidInput(format!("invalid bind address '{raw}': {e}")))
}

fn opt_addrs(opt: Option<String>) -> Option<Vec<String>> {
    opt.map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(|s| vec![s])
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
