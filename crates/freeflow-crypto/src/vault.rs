use std::fmt;
use std::str::FromStr;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use rand::RngCore;
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use uuid::Uuid;
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret};
use zeroize::{Zeroize, ZeroizeOnDrop};

use crate::error::CryptoError;
use crate::identity::{decode_hex, encode_hex};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct VaultId(pub [u8; 16]);

impl VaultId {
    pub fn generate() -> Self {
        let mut bytes = [0u8; 16];
        OsRng.fill_bytes(&mut bytes);
        Self(bytes)
    }

    pub fn from_bytes(bytes: [u8; 16]) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8; 16] {
        &self.0
    }

    pub fn to_hex(&self) -> String {
        encode_hex(&self.0)
    }

    pub fn from_hex(hex_str: &str) -> Result<Self, CryptoError> {
        let bytes = decode_hex(hex_str)?;
        if bytes.len() != 16 {
            return Err(CryptoError::InvalidLength {
                expected: 16,
                actual: bytes.len(),
            });
        }
        let mut arr = [0u8; 16];
        arr.copy_from_slice(&bytes);
        Ok(Self(arr))
    }
}

impl fmt::Debug for VaultId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VaultId({})", self.to_hex())
    }
}

impl fmt::Display for VaultId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for VaultId {
    type Err = CryptoError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_hex(s)
    }
}

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct EpochKey(pub [u8; 32]);

impl EpochKey {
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
}

#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct DataEncryptionKey(pub [u8; 32]);

impl DataEncryptionKey {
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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WrappedDek {
    pub nonce: [u8; 24],
    pub ciphertext: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedPayload {
    pub nonce: [u8; 24],
    pub ciphertext: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SealedEpochKey {
    pub ephemeral_x25519_pk: [u8; 32],
    pub nonce: [u8; 24],
    pub ciphertext: Vec<u8>,
}

pub fn wrap_dek(
    epoch_key: &EpochKey,
    dek: &DataEncryptionKey,
    vault_id: &VaultId,
    epoch: u64,
    item_id: Uuid,
) -> Result<WrappedDek, CryptoError> {
    let cipher = XChaCha20Poly1305::new(epoch_key.as_bytes().into());
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut nonce);

    let aad = dek_aad(vault_id, epoch, item_id);
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: dek.as_bytes(),
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::EncryptionFailed)?;

    Ok(WrappedDek { nonce, ciphertext })
}

pub fn unwrap_dek(
    epoch_key: &EpochKey,
    wrapped: &WrappedDek,
    vault_id: &VaultId,
    epoch: u64,
    item_id: Uuid,
) -> Result<DataEncryptionKey, CryptoError> {
    let cipher = XChaCha20Poly1305::new(epoch_key.as_bytes().into());
    let aad = dek_aad(vault_id, epoch, item_id);
    let mut plaintext = cipher
        .decrypt(
            XNonce::from_slice(&wrapped.nonce),
            Payload {
                msg: &wrapped.ciphertext,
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
    Ok(DataEncryptionKey(arr))
}

pub fn encrypt_payload(
    dek: &DataEncryptionKey,
    plaintext: &[u8],
    item_id: Uuid,
    epoch: u64,
) -> Result<EncryptedPayload, CryptoError> {
    let cipher = XChaCha20Poly1305::new(dek.as_bytes().into());
    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut nonce);

    let aad = item_aad(item_id, epoch);
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::EncryptionFailed)?;

    Ok(EncryptedPayload { nonce, ciphertext })
}

pub fn decrypt_payload(
    dek: &DataEncryptionKey,
    encrypted: &EncryptedPayload,
    item_id: Uuid,
    epoch: u64,
) -> Result<Vec<u8>, CryptoError> {
    let cipher = XChaCha20Poly1305::new(dek.as_bytes().into());
    let aad = item_aad(item_id, epoch);
    cipher
        .decrypt(
            XNonce::from_slice(&encrypted.nonce),
            Payload {
                msg: &encrypted.ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::DecryptionFailed)
}

pub fn seal_epoch_key(
    recipient_x25519_pk: &[u8; 32],
    epoch_key: &EpochKey,
    vault_id: &VaultId,
    epoch: u64,
) -> Result<SealedEpochKey, CryptoError> {
    let ephemeral_sk = StaticSecret::random_from_rng(OsRng);
    let ephemeral_pk = X25519PublicKey::from(&ephemeral_sk).to_bytes();
    let recipient_pk = X25519PublicKey::from(*recipient_x25519_pk);
    let shared = ephemeral_sk.diffie_hellman(&recipient_pk);

    let mut wrap_key = derive_epoch_wrap_key(shared.as_bytes(), vault_id, epoch)?;
    let cipher = XChaCha20Poly1305::new((&wrap_key).into());
    wrap_key.zeroize();

    let mut nonce = [0u8; 24];
    OsRng.fill_bytes(&mut nonce);
    let aad = epoch_wrap_aad(vault_id, epoch, &ephemeral_pk);

    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: epoch_key.as_bytes(),
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::EncryptionFailed)?;

    Ok(SealedEpochKey {
        ephemeral_x25519_pk: ephemeral_pk,
        nonce,
        ciphertext,
    })
}

pub fn open_epoch_key(
    recipient_x25519_sk: &StaticSecret,
    sealed: &SealedEpochKey,
    vault_id: &VaultId,
    epoch: u64,
) -> Result<EpochKey, CryptoError> {
    let ephemeral_pk = X25519PublicKey::from(sealed.ephemeral_x25519_pk);
    let shared = recipient_x25519_sk.diffie_hellman(&ephemeral_pk);

    let mut wrap_key = derive_epoch_wrap_key(shared.as_bytes(), vault_id, epoch)?;
    let cipher = XChaCha20Poly1305::new((&wrap_key).into());
    wrap_key.zeroize();

    let aad = epoch_wrap_aad(vault_id, epoch, &sealed.ephemeral_x25519_pk);
    let mut plaintext = cipher
        .decrypt(
            XNonce::from_slice(&sealed.nonce),
            Payload {
                msg: &sealed.ciphertext,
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
    Ok(EpochKey(arr))
}

fn derive_epoch_wrap_key(
    shared_secret: &[u8],
    vault_id: &VaultId,
    epoch: u64,
) -> Result<[u8; 32], CryptoError> {
    let mut salt = Vec::with_capacity(16 + 8);
    salt.extend_from_slice(vault_id.as_bytes());
    salt.extend_from_slice(&epoch.to_be_bytes());

    let hk = Hkdf::<Sha256>::new(Some(&salt), shared_secret);
    let mut okm = [0u8; 32];
    hk.expand(b"freeflow-v1:epoch-wrap", &mut okm)
        .map_err(|e| CryptoError::KeyDerivation(e.to_string()))?;
    Ok(okm)
}

fn dek_aad(vault_id: &VaultId, epoch: u64, item_id: Uuid) -> Vec<u8> {
    let mut aad = Vec::with_capacity(14 + 16 + 8 + 16);
    aad.extend_from_slice(b"freeflow-v1:dek");
    aad.extend_from_slice(vault_id.as_bytes());
    aad.extend_from_slice(&epoch.to_be_bytes());
    aad.extend_from_slice(item_id.as_bytes());
    aad
}

fn item_aad(item_id: Uuid, epoch: u64) -> Vec<u8> {
    let mut aad = Vec::with_capacity(16 + 16 + 8);
    aad.extend_from_slice(b"freeflow-v1:item");
    aad.extend_from_slice(item_id.as_bytes());
    aad.extend_from_slice(&epoch.to_be_bytes());
    aad
}

fn epoch_wrap_aad(vault_id: &VaultId, epoch: u64, ephemeral_pk: &[u8; 32]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(22 + 16 + 8 + 32);
    aad.extend_from_slice(b"freeflow-v1:epoch-wrap");
    aad.extend_from_slice(vault_id.as_bytes());
    aad.extend_from_slice(&epoch.to_be_bytes());
    aad.extend_from_slice(ephemeral_pk);
    aad
}
