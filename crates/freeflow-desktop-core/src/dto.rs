use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageStatsDto {
    pub total_items: u64,
    pub active_items: u64,
    pub burned_or_deleted_items: u64,
    pub local_chunks_count: u64,
    pub local_blob_bytes: u64,
    pub event_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerDto {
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedItemDto {
    pub item_id: String,
    pub author_short_id: String,
    pub created_at_unix: i64,
    pub epoch: u64,
    pub kind: String,
    pub title_or_filename: String,
    pub mime_type: String,
    pub text_body: Option<String>,
    pub thumbnail_data_url: Option<String>,
    pub byte_size: u64,
    pub expires_at_unix: Option<i64>,
    pub max_copies: Option<u32>,
    pub copy_count: u32,
    pub availability: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStateDto {
    pub initialized: bool,
    pub vault_id: Option<String>,
    pub device_id: Option<String>,
    pub device_name: String,
    pub role: Option<String>,
    pub current_epoch: u64,
    pub bind_addr: String,
    pub advertise_addrs: Vec<String>,
    pub clipboard_auto_clear_secs: u64,
    pub default_burn_ttl_secs: i64,
    pub default_burn_max_copies: u32,
    pub connected_peers_count: u32,
    pub online_peer_names: Vec<String>,
    pub storage: Option<StorageStatsDto>,
    pub peers: Vec<PeerDto>,
    pub items: Vec<FeedItemDto>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitVaultResultDto {
    pub recovery_key: String,
    pub state: AppStateDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairResultDto {
    pub sas_code: String,
    pub state: AppStateDto,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingOfferDto {
    pub qr_svg: String,
    pub offer_json: String,
    pub role: String,
    pub expires_at_unix: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyItemResultDto {
    pub copied: bool,
    pub count: u32,
    pub max_copies: Option<u32>,
    pub burned_now: bool,
    pub auto_clear_secs: u64,
}
