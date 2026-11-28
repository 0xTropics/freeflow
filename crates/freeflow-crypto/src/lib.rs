pub mod chunks;
pub mod error;
pub mod identity;
pub mod pairing;
pub mod recovery;
pub mod vault;

pub use chunks::{
    BlobManifest, CHUNK_SIZE, ChunkDescriptor, ChunkHash, compute_manifest_root_hash,
    decrypt_chunk, derive_chunk_nonce, encrypt_chunk,
};
pub use error::CryptoError;
pub use identity::{DeviceId, DeviceKeypair, DevicePublicIdentity, verify_domain};
pub use pairing::{PairingPayload, PairingRole, derive_sas_code};
pub use recovery::{
    RecoveryBackup, RecoveryKey, recover_vault_key, wrap_vault_with_recovery_key,
    wrap_vault_with_recovery_key_params,
};
pub use vault::{
    DataEncryptionKey, EncryptedPayload, EpochKey, SealedEpochKey, VaultId, WrappedDek,
    decrypt_payload, encrypt_payload, open_epoch_key, seal_epoch_key, unwrap_dek, wrap_dek,
};
