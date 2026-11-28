pub mod error;
pub mod model;
pub mod node;
mod state;
mod storage;
mod transport;

pub use error::CoreError;
pub use freeflow_crypto::{DeviceId, PairingPayload, PairingRole, RecoveryKey, VaultId};
pub use model::{
    BlobAvailability, CopyOutcome, EventPayload, EventSignature, FeedItemView, ItemKind,
    ItemMetadata, NodeStatusSnapshot, PeerRecord, PeerRole, RetentionPolicy, SignedEvent,
    StorageStats, SyncPolicy,
};
pub use node::FreeFlowNode;
