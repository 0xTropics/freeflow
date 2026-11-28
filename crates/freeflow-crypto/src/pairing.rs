use serde::{Deserialize, Serialize};

use crate::error::CryptoError;
use crate::identity::DeviceId;
use crate::vault::VaultId;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PairingRole {
    TrustedPeer,
    BlindReplica,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PairingPayload {
    pub version: u8,
    pub vault_id: VaultId,
    pub host_device_id: DeviceId,
    pub host_x25519_pk: [u8; 32],
    pub host_addrs: Vec<String>,
    pub token: [u8; 32],
    pub role: PairingRole,
    pub expires_at_unix: i64,
}

impl PairingPayload {
    pub fn to_qr_string(&self) -> Result<String, CryptoError> {
        serde_json::to_string(self).map_err(|e| CryptoError::InvalidPairingPayload(e.to_string()))
    }

    pub fn from_qr_string(raw: &str) -> Result<Self, CryptoError> {
        let parsed: Self = serde_json::from_str(raw)
            .map_err(|e| CryptoError::InvalidPairingPayload(e.to_string()))?;
        if parsed.version != 1 {
            return Err(CryptoError::InvalidPairingPayload(format!(
                "unsupported version {}",
                parsed.version
            )));
        }
        Ok(parsed)
    }
}

/// Derives a deterministic 6-digit Short Authentication String (SAS) for human verification.
pub fn derive_sas_code(
    vault_id: &VaultId,
    host_device_id: &DeviceId,
    joiner_device_id: &DeviceId,
    token: &[u8; 32],
) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"freeflow-v1:pairing-sas");
    hasher.update(vault_id.as_bytes());
    hasher.update(host_device_id.as_bytes());
    hasher.update(joiner_device_id.as_bytes());
    hasher.update(token);
    let digest = hasher.finalize();
    let bytes = digest.as_bytes();
    let num = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) % 1_000_000;
    format!("{num:06}")
}
