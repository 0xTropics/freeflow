use std::fmt;

use freeflow_crypto::{
    BlobManifest, DeviceId, DevicePublicIdentity, EncryptedPayload, RecoveryBackup,
    SealedEpochKey, VaultId, WrappedDek,
};
use serde::de::{self, Error as _, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

/// 64-byte Ed25519 signature wrapper with clean serde support for both postcard and JSON.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EventSignature(pub [u8; 64]);

impl fmt::Debug for EventSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "EventSignature(..)")
    }
}

impl Serialize for EventSignature {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

impl<'de> Deserialize<'de> for EventSignature {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct SigVisitor;
        impl<'de> Visitor<'de> for SigVisitor {
            type Value = EventSignature;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("64 signature bytes")
            }

            fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<Self::Value, E> {
                if v.len() != 64 {
                    return Err(E::invalid_length(v.len(), &self));
                }
                let mut arr = [0u8; 64];
                arr.copy_from_slice(v);
                Ok(EventSignature(arr))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut arr = [0u8; 64];
                for (i, slot) in arr.iter_mut().enumerate() {
                    *slot = seq
                        .next_element()?
                        .ok_or_else(|| A::Error::invalid_length(i, &self))?;
                }
                Ok(EventSignature(arr))
            }
        }
        deserializer.deserialize_bytes(SigVisitor)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PeerRole {
    Trusted,
    BlindReplica,
}

impl PeerRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Trusted => "trusted",
            Self::BlindReplica => "blind_replica",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "trusted" => Some(Self::Trusted),
            "blind_replica" => Some(Self::BlindReplica),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SyncPolicy {
    /// Eagerly mirror all encrypted blobs regardless of size (desktops & Blind Replicas).
    #[default]
    FullReplica,
    /// Sync metadata eagerly; only auto-download blobs up to `eager_threshold_bytes` (mobile).
    OnDemand { eager_threshold_bytes: u64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ItemKind {
    Text,
    File,
    Image,
    Video,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RetentionPolicy {
    KeepForever,
    Ephemeral {
        expires_at_unix: Option<i64>,
        max_copies: Option<u32>,
    },
}

impl RetentionPolicy {
    pub fn keep_forever() -> Self {
        Self::KeepForever
    }

    pub fn expires_in(ttl_secs: i64, now_unix: i64) -> Self {
        Self::Ephemeral {
            expires_at_unix: Some(now_unix.saturating_add(ttl_secs)),
            max_copies: None,
        }
    }

    pub fn burn_after_copies(max_copies: u32, ttl_secs: i64, now_unix: i64) -> Self {
        Self::Ephemeral {
            expires_at_unix: Some(now_unix.saturating_add(ttl_secs)),
            max_copies: Some(max_copies),
        }
    }

    pub fn expires_at_unix(&self) -> Option<i64> {
        match self {
            Self::KeepForever => None,
            Self::Ephemeral {
                expires_at_unix, ..
            } => *expires_at_unix,
        }
    }

    pub fn max_copies(&self) -> Option<u32> {
        match self {
            Self::KeepForever => None,
            Self::Ephemeral { max_copies, .. } => *max_copies,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemMetadata {
    pub kind: ItemKind,
    pub title_or_filename: String,
    pub mime_type: String,
    pub text_body: Option<String>,
    pub thumbnail_bytes: Option<Vec<u8>>,
    pub byte_size: u64,
    pub created_at_unix: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerRecord {
    pub device_id: DeviceId,
    pub x25519_pk: [u8; 32],
    pub display_name: String,
    pub role: PeerRole,
    pub addrs: Vec<String>,
    pub added_at_unix: i64,
    pub revoked_at_unix: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EventPayload {
    VaultInitialized {
        admin_identity: DevicePublicIdentity,
        admin_name: String,
        admin_addrs: Vec<String>,
        recovery_backup: RecoveryBackup,
    },
    PeerAdded {
        peer: DevicePublicIdentity,
        display_name: String,
        role: PeerRole,
        addrs: Vec<String>,
        epoch: u64,
        sealed_epoch_key: Option<SealedEpochKey>,
    },
    PeerRevoked {
        target_device_id: DeviceId,
        new_epoch: u64,
        sealed_new_epoch_keys: Vec<(DeviceId, SealedEpochKey)>,
    },
    PeerAddressAnnounced {
        addrs: Vec<String>,
    },
    ItemCreated {
        item_id: Uuid,
        epoch: u64,
        wrapped_dek: WrappedDek,
        enc_metadata: EncryptedPayload,
        manifest: Option<BlobManifest>,
        retention: RetentionPolicy,
    },
    CopyRecorded {
        item_id: Uuid,
    },
    ItemDeleted {
        item_id: Uuid,
    },
    ItemRetentionUpdated {
        item_id: Uuid,
        retention: RetentionPolicy,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedEvent {
    pub vault_id: VaultId,
    pub event_id: Uuid,
    pub author: DeviceId,
    pub seq: u64,
    pub timestamp_unix: i64,
    pub payload: EventPayload,
    pub signature: EventSignature,
}

impl SignedEvent {
    pub fn canonical_signing_bytes(
        vault_id: VaultId,
        event_id: Uuid,
        author: DeviceId,
        seq: u64,
        timestamp_unix: i64,
        payload: &EventPayload,
    ) -> Result<Vec<u8>, crate::CoreError> {
        postcard::to_allocvec(&(vault_id, event_id, author, seq, timestamp_unix, payload))
            .map_err(|e| crate::CoreError::Serialization(e.to_string()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BlobAvailability {
    InlineOnly,
    Complete,
    Partial,
    RemoteOnly,
    Burned,
    Deleted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedItemView {
    pub item_id: Uuid,
    pub author: DeviceId,
    pub created_at_unix: i64,
    pub epoch: u64,
    pub kind: ItemKind,
    pub title_or_filename: String,
    pub mime_type: String,
    pub text_body: Option<String>,
    pub thumbnail_bytes: Option<Vec<u8>>,
    pub byte_size: u64,
    pub retention: RetentionPolicy,
    pub copy_count: u32,
    pub availability: BlobAvailability,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CopyOutcome {
    Copied {
        count: u32,
        max_copies: Option<u32>,
        burned_now: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageStats {
    pub total_items: u64,
    pub active_items: u64,
    pub burned_or_deleted_items: u64,
    pub local_chunks_count: u64,
    pub local_blob_bytes: u64,
    pub event_count: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeStatusSnapshot {
    pub vault_id: VaultId,
    pub device_id: DeviceId,
    pub role: PeerRole,
    pub current_epoch: u64,
    pub peers: Vec<PeerRecord>,
    pub storage: StorageStats,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeerPresence {
    pub device_id: DeviceId,
    pub online: bool,
    pub last_seen_unix: Option<i64>,
}
