use thiserror::Error;

#[derive(Debug, Error)]
pub enum DesktopError {
    #[error("vault is not initialized yet")]
    NotInitialized,

    #[error("vault is already initialized in this data directory")]
    AlreadyInitialized,

    #[error("clipboard error: {0}")]
    Clipboard(String),

    #[error("core error: {0}")]
    Core(#[from] freeflow_core::CoreError),

    #[error("crypto error: {0}")]
    Crypto(#[from] freeflow_crypto::CryptoError),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("invalid input: {0}")]
    InvalidInput(String),
}
