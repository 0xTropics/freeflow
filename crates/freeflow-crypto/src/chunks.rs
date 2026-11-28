use std::fmt;
use std::str::FromStr;

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use uuid::Uuid;

use crate::error::CryptoError;
use crate::identity::{decode_hex, encode_hex};
use crate::vault::DataEncryptionKey;

/// Default plaintext chunk size: 1 MiB.
pub const CHUNK_SIZE: usize = 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ChunkHash(pub [u8; 32]);

impl ChunkHash {
    pub fn of_bytes(data: &[u8]) -> Self {
        Self(*blake3::hash(data).as_bytes())
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    pub fn to_hex(&self) -> String {
        encode_hex(&self.0)
    }

    pub fn from_hex(hex_str: &str) -> Result<Self, CryptoError> {
        let bytes = decode_hex(hex_str)?;
        if bytes.len() != 32 {
            return Err(CryptoError::InvalidLength {
                expected: 32,
                actual: bytes.len(),
            });
        }
        let mut arr = [0u8; 32];
        arr.copy_from_slice(&bytes);
        Ok(Self(arr))
    }
}

impl fmt::Debug for ChunkHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ChunkHash({})", &self.to_hex()[..12])
    }
}

impl fmt::Display for ChunkHash {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for ChunkHash {
    type Err = CryptoError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_hex(s)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkDescriptor {
    pub index: u32,
    pub ciphertext_hash: ChunkHash,
    pub ciphertext_len: u32,
    pub plaintext_len: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlobManifest {
    pub total_plaintext_len: u64,
    pub chunk_size: u32,
    pub chunks: Vec<ChunkDescriptor>,
    pub root_hash: [u8; 32],
}

/// Derives a unique, deterministic 24-byte XChaCha20 nonce per `(dek, item_id, chunk_index, is_final)`.
pub fn derive_chunk_nonce(
    dek: &DataEncryptionKey,
    item_id: Uuid,
    chunk_index: u32,
    is_final: bool,
) -> [u8; 24] {
    let mut hasher = blake3::Hasher::new_keyed(dek.as_bytes());
    hasher.update(b"freeflow-v1:chunk-nonce");
    hasher.update(item_id.as_bytes());
    hasher.update(&chunk_index.to_be_bytes());
    hasher.update(&[u8::from(is_final)]);
    let mut out = [0u8; 24];
    hasher.finalize_xof().fill(&mut out);
    out
}

pub fn encrypt_chunk(
    dek: &DataEncryptionKey,
    item_id: Uuid,
    chunk_index: u32,
    is_final: bool,
    plaintext: &[u8],
) -> Result<(ChunkDescriptor, Vec<u8>), CryptoError> {
    let cipher = XChaCha20Poly1305::new(dek.as_bytes().into());
    let nonce = derive_chunk_nonce(dek, item_id, chunk_index, is_final);
    let aad = chunk_aad(item_id, chunk_index, is_final);

    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plaintext,
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::EncryptionFailed)?;

    let ciphertext_hash = ChunkHash::of_bytes(&ciphertext);
    let descriptor = ChunkDescriptor {
        index: chunk_index,
        ciphertext_hash,
        ciphertext_len: u32::try_from(ciphertext.len())
            .map_err(|_| CryptoError::EncryptionFailed)?,
        plaintext_len: u32::try_from(plaintext.len())
            .map_err(|_| CryptoError::EncryptionFailed)?,
    };
    Ok((descriptor, ciphertext))
}

pub fn decrypt_chunk(
    dek: &DataEncryptionKey,
    item_id: Uuid,
    chunk_index: u32,
    is_final: bool,
    expected_hash: &ChunkHash,
    ciphertext: &[u8],
) -> Result<Vec<u8>, CryptoError> {
    let actual_hash = ChunkHash::of_bytes(ciphertext);
    if !bool::from(actual_hash.as_bytes().ct_eq(expected_hash.as_bytes())) {
        return Err(CryptoError::ChunkIntegrityMismatch);
    }

    let cipher = XChaCha20Poly1305::new(dek.as_bytes().into());
    let nonce = derive_chunk_nonce(dek, item_id, chunk_index, is_final);
    let aad = chunk_aad(item_id, chunk_index, is_final);

    cipher
        .decrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: ciphertext,
                aad: &aad,
            },
        )
        .map_err(|_| CryptoError::DecryptionFailed)
}

pub fn compute_manifest_root_hash(chunks: &[ChunkDescriptor]) -> [u8; 32] {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"freeflow-v1:manifest");
    hasher.update(&(chunks.len() as u64).to_be_bytes());
    for c in chunks {
        hasher.update(&c.index.to_be_bytes());
        hasher.update(c.ciphertext_hash.as_bytes());
        hasher.update(&c.ciphertext_len.to_be_bytes());
        hasher.update(&c.plaintext_len.to_be_bytes());
    }
    *hasher.finalize().as_bytes()
}

fn chunk_aad(item_id: Uuid, chunk_index: u32, is_final: bool) -> Vec<u8> {
    let mut aad = Vec::with_capacity(17 + 16 + 4 + 1);
    aad.extend_from_slice(b"freeflow-v1:chunk");
    aad.extend_from_slice(item_id.as_bytes());
    aad.extend_from_slice(&chunk_index.to_be_bytes());
    aad.push(u8::from(is_final));
    aad
}
