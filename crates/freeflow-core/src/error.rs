use thiserror::Error;
use uuid::Uuid;

use freeflow_crypto::{CryptoError, DeviceId};

#[derive(Debug, Error)]
pub enum CoreError {
    #[error("cryptographic error: {0}")]
    Crypto(#[from] CryptoError),

    #[error("storage error: {0}")]
    Storage(#[from] rusqlite::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("serialization error: {0}")]
    Serialization(String),

    #[error("blind replica cannot hold decryption keys or author vault mutations")]
    BlindReplicaReadOnly,

    #[error("peer {0} is revoked")]
    PeerRevoked(DeviceId),

    #[error("unknown peer {0}")]
    UnknownPeer(DeviceId),

    #[error("invalid event: {0}")]
    InvalidEvent(String),

    #[error("item {0} not found")]
    ItemNotFound(Uuid),

    #[error("item {0} has been burned or deleted")]
    ItemBurnedOrDeleted(Uuid),

    #[error("missing epoch key for epoch {0}")]
    MissingEpochKey(u64),

    #[error("blob for item {0} is not fully available locally or from connected peers")]
    BlobUnavailable(Uuid),

    #[error("pairing rejected: {0}")]
    PairingRejected(String),

    #[error("transport error: {0}")]
    Transport(String),
}
