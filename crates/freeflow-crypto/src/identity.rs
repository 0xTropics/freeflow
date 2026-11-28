use std::fmt;
use std::str::FromStr;

use ed25519_dalek::pkcs8::EncodePrivateKey;
use ed25519_dalek::{Signature, Signer, SigningKey, Verifier, VerifyingKey};
use rand::rngs::OsRng;
use serde::{Deserialize, Serialize};
use x25519_dalek::{PublicKey as X25519PublicKey, StaticSecret};

use crate::error::CryptoError;

/// Unique 32-byte device identifier equal to the device's Ed25519 verifying key.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DeviceId(pub [u8; 32]);

impl DeviceId {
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

    pub fn short_id(&self) -> String {
        let hex = self.to_hex();
        hex[..12].to_string()
    }
}

impl fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceId({})", self.short_id())
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

impl FromStr for DeviceId {
    type Err = CryptoError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::from_hex(s)
    }
}

impl From<[u8; 32]> for DeviceId {
    fn from(value: [u8; 32]) -> Self {
        Self(value)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DevicePublicIdentity {
    pub device_id: DeviceId,
    pub x25519_pk: [u8; 32],
}

/// Device cryptographic identity combining an Ed25519 signing key and X25519 key-agreement key.
/// Both inner key types (`SigningKey` and `StaticSecret`) zeroize their secret material on drop.
pub struct DeviceKeypair {
    ed25519: SigningKey,
    x25519: StaticSecret,
}

impl DeviceKeypair {
    pub fn generate() -> Self {
        let ed25519 = SigningKey::generate(&mut OsRng);
        let x25519 = StaticSecret::random_from_rng(OsRng);
        Self { ed25519, x25519 }
    }

    pub fn from_bytes(ed25519_sk: [u8; 32], x25519_sk: [u8; 32]) -> Self {
        Self {
            ed25519: SigningKey::from_bytes(&ed25519_sk),
            x25519: StaticSecret::from(x25519_sk),
        }
    }

    pub fn to_bytes(&self) -> ([u8; 32], [u8; 32]) {
        (self.ed25519.to_bytes(), self.x25519.to_bytes())
    }

    pub fn device_id(&self) -> DeviceId {
        DeviceId(self.ed25519.verifying_key().to_bytes())
    }

    pub fn x25519_public_bytes(&self) -> [u8; 32] {
        X25519PublicKey::from(&self.x25519).to_bytes()
    }

    pub fn x25519_secret(&self) -> &StaticSecret {
        &self.x25519
    }

    pub fn public_identity(&self) -> DevicePublicIdentity {
        DevicePublicIdentity {
            device_id: self.device_id(),
            x25519_pk: self.x25519_public_bytes(),
        }
    }

    /// Encodes the Ed25519 signing key in PKCS#8 DER format for TLS certificate generation.
    pub fn ed25519_pkcs8_der(&self) -> Result<Vec<u8>, CryptoError> {
        let doc = self
            .ed25519
            .to_pkcs8_der()
            .map_err(|e| CryptoError::Pkcs8Encoding(e.to_string()))?;
        Ok(doc.as_bytes().to_vec())
    }

    pub fn sign_domain(&self, domain: &[u8], msg: &[u8]) -> [u8; 64] {
        let mut buf = Vec::with_capacity(domain.len() + msg.len());
        buf.extend_from_slice(domain);
        buf.extend_from_slice(msg);
        self.ed25519.sign(&buf).to_bytes()
    }
}

pub fn verify_domain(
    device_id: &DeviceId,
    domain: &[u8],
    msg: &[u8],
    signature: &[u8; 64],
) -> Result<(), CryptoError> {
    let verifying_key =
        VerifyingKey::from_bytes(device_id.as_bytes()).map_err(|_| CryptoError::InvalidSignature)?;
    let sig = Signature::from_bytes(signature);
    let mut buf = Vec::with_capacity(domain.len() + msg.len());
    buf.extend_from_slice(domain);
    buf.extend_from_slice(msg);
    verifying_key
        .verify(&buf, &sig)
        .map_err(|_| CryptoError::InvalidSignature)
}

pub(crate) fn encode_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub(crate) fn decode_hex(s: &str) -> Result<Vec<u8>, CryptoError> {
    let s = s.trim();
    if !s.len().is_multiple_of(2) {
        return Err(CryptoError::InvalidHex("odd hex length".into()));
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for pair in bytes.as_chunks::<2>().0 {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, CryptoError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(CryptoError::InvalidHex(format!(
            "invalid hex character '{}'",
            b as char
        ))),
    }
}
