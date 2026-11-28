use thiserror::Error;

#[derive(Debug, Error)]
pub enum CryptoError {
    #[error("invalid key or identifier length: expected {expected}, got {actual}")]
    InvalidLength { expected: usize, actual: usize },

    #[error("invalid hex encoding: {0}")]
    InvalidHex(String),

    #[error("invalid recovery key format or checksum")]
    InvalidRecoveryKey,

    #[error("invalid signature")]
    InvalidSignature,

    #[error("AEAD encryption failed")]
    EncryptionFailed,

    #[error("AEAD decryption failed or ciphertext was tampered")]
    DecryptionFailed,

    #[error("chunk integrity verification failed (BLAKE3 mismatch)")]
    ChunkIntegrityMismatch,

    #[error("key derivation failed: {0}")]
    KeyDerivation(String),

    #[error("PKCS#8 key encoding failed: {0}")]
    Pkcs8Encoding(String),

    #[error("invalid pairing payload: {0}")]
    InvalidPairingPayload(String),
}
