use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use rand::RngCore;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::CryptoError;
use crate::vault::{EpochKey, VaultId};

const BASE32_ALPHABET: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

/// One-time 256-bit disaster recovery key with checksummed Base32 display formatting.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct RecoveryKey([u8; 32]);

impl RecoveryKey {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 32];
        OsRng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Formats the 32-byte key + 2-byte BLAKE3 checksum as grouped Base32 (`XXXX-XXXX-...`).
    pub fn to_printable_string(&self) -> String {
        let checksum = recovery_checksum(&self.0);
        let mut raw = [0u8; 34];
        raw[..32].copy_from_slice(&self.0);
        raw[32..34].copy_from_slice(&checksum);

        let encoded = base32_encode(&raw);
        raw.zeroize();

        encoded
            .as_bytes()
            .chunks(4)
            .map(|c| std::str::from_utf8(c).expect("ASCII base32"))
            .collect::<Vec<_>>()
            .join("-")
    }

    /// Parses a grouped or ungrouped Base32 recovery key and validates its checksum.
    pub fn parse(input: &str) -> Result<Self, CryptoError> {
        let cleaned: String = input
            .chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .map(|c| c.to_ascii_uppercase())
            .collect();

        let mut decoded = base32_decode(&cleaned)?;
        if decoded.len() != 34 {
            decoded.zeroize();
            return Err(CryptoError::InvalidRecoveryKey);
        }

        let mut key_bytes = [0u8; 32];
        key_bytes.copy_from_slice(&decoded[..32]);
        let expected_checksum = recovery_checksum(&key_bytes);
        let valid = bool::from(decoded[32..34].ct_eq(&expected_checksum));
        decoded.zeroize();

        if !valid {
            key_bytes.zeroize();
            return Err(CryptoError::InvalidRecoveryKey);
        }

        Ok(Self(key_bytes))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecoveryBackup {
    pub vault_id: VaultId,
    pub epoch: u64,
    pub salt: [u8; 16],
    pub argon2_m_kib: u32,
    pub argon2_t_cost: u32,
    pub argon2_p_cost: u32,
    pub nonce: [u8; 24],
    pub ciphertext: Vec<u8>,
}

/// Wraps an epoch key with OWASP-recommended Argon2id parameters (64 MiB, t=3, p=1).
pub fn wrap_vault_with_recovery_key(
    recovery_key: &RecoveryKey,
    vault_id: &VaultId,
    epoch: u64,
    epoch_key: &EpochKey,
) -> Result<RecoveryBackup, CryptoError> {
    wrap_vault_with_recovery_key_params(recovery_key, vault_id, epoch, epoch_key, 65_536, 3, 1)
}

/// Wraps an epoch key with explicit Argon2id parameters (exposed for fast tests).
pub fn wrap_vault_with_recovery_key_params(
    recovery_key: &RecoveryKey,
    vault_id: &VaultId,
    epoch: u64,
    epoch_key: &EpochKey,
    argon2_m_kib: u32,
    argon2_t_cost: u32,
    argon2_p_cost: u32,
) -> Result<RecoveryBackup, CryptoError> {
    let mut salt = [0u8; 16];
    OsRng.fill_bytes(&mut salt);

    let mut kek = derive_recovery_kek(
        recovery_key,
        &salt,
        argon2_m_kib,
        argon2_t_cost,
        argon2_p_cost,
    )?;
    let cipher = XChaCha20Poly1305::new((&kek).into());
    kek.zeroize();

    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut nonce);
    let aad = recovery_aad(vault_id, epoch);

    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: epoch_key.as_bytes(),
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::EncryptionFailed)?;

    Ok(RecoveryBackup {
        vault_id: *vault_id,
        epoch,
        salt,
        argon2_m_kib,
        argon2_t_cost,
        argon2_p_cost,
        nonce,
        ciphertext,
    })
}

pub fn recover_vault_key(
    recovery_key: &RecoveryKey,
    backup: &RecoveryBackup,
) -> Result<EpochKey, CryptoError> {
    let mut kek = derive_recovery_kek(
        recovery_key,
        &backup.salt,
        backup.argon2_m_kib,
        backup.argon2_t_cost,
        backup.argon2_p_cost,
    )?;
    let cipher = XChaCha20Poly1305::new((&kek).into());
    kek.zeroize();

    let aad = recovery_aad(&backup.vault_id, backup.epoch);
    let mut plaintext = cipher
        .decrypt(
            XNonce::from_slice(&backup.nonce),
            Payload {
                msg: &backup.ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::DecryptionFailed)?;

    if plaintext.len() != 32 {
        plaintext.zeroize();
        return Err(CryptoError::InvalidLength {
            expected: 32,
            actual: plaintext.len(),
        });
    }

    let mut arr = [0u8; 32];
    arr.copy_from_slice(&plaintext);
    plaintext.zeroize();
    Ok(EpochKey::from_bytes(arr))
}

fn derive_recovery_kek(
    recovery_key: &RecoveryKey,
    salt: &[u8; 16],
    m_kib: u32,
    t_cost: u32,
    p_cost: u32,
) -> Result<[u8; 32], CryptoError> {
    let params = Params::new(m_kib, t_cost, p_cost, Some(32))
        .map_err(|e| CryptoError::KeyDerivation(e.to_string()))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = [0u8; 32];
    argon2
        .hash_password_into(recovery_key.as_bytes(), salt, &mut out)
        .map_err(|e| CryptoError::KeyDerivation(e.to_string()))?;
    Ok(out)
}

fn recovery_aad(vault_id: &VaultId, epoch: u64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(20 + 16 + 8);
    aad.extend_from_slice(b"freeflow-v1:recovery");
    aad.extend_from_slice(vault_id.as_bytes());
    aad.extend_from_slice(&epoch.to_be_bytes());
    aad
}

fn recovery_checksum(key: &[u8; 32]) -> [u8; 2] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"freeflow-v1:recovery-checksum");
    hasher.update(key);
    let hash = hasher.finalize();
    let b = hash.as_bytes();
    [b[0], b[1]]
}

fn base32_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity((data.len() * 8).div_ceil(5));
    let mut buffer: u16 = 0;
    let mut bits_left: u8 = 0;

    for &byte in data {
        buffer = (buffer << 8) | u16::from(byte);
        bits_left += 8;
        while bits_left >= 5 {
            bits_left -= 5;
            let idx = ((buffer >> bits_left) & 0x1f) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
        }
    }

    if bits_left > 0 {
        let idx = ((buffer << (5 - bits_left)) & 0x1f) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }

    out
}

fn base32_decode(input: &str) -> Result<Vec<u8>, CryptoError> {
    let mut out = Vec::with_capacity(input.len() * 5 / 8);
    let mut buffer: u16 = 0;
    let mut bits_left: u8 = 0;

    for ch in input.bytes() {
        let val = match ch {
            b'A'..=b'Z' => ch - b'A',
            b'2'..=b'7' => ch - b'2' + 26,
            _ => return Err(CryptoError::InvalidRecoveryKey),
        };
        buffer = (buffer << 5) | u16::from(val);
        bits_left += 5;
        if bits_left >= 8 {
            bits_left -= 8;
            out.push((buffer >> bits_left) as u8);
        }
    }

    // Any leftover trailing bits must be zero padding.
    if bits_left > 0 && ((buffer & ((1 << bits_left) - 1)) != 0) {
        return Err(CryptoError::InvalidRecoveryKey);
    }

    Ok(out)
}
