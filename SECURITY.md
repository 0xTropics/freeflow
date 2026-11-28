# Security Model & Threat Analysis

FreeFlow uses **defense-in-depth**: Tailscale WireGuard provides private network routing and transport encryption, while FreeFlow applies independent **application-layer end-to-end encryption (E2EE)** and mutual peer authentication on top.

## Cryptographic Primitives

| Purpose | Primitive | Notes |
| --- | --- | --- |
| Device Identity & Event Signatures | Ed25519 (`ed25519-dalek`) | Domain-separated signatures (`freeflow-v1:event:`), also used for mutual TLS 1.3 peer certs |
| Key Agreement (Pairing & Epoch Wrap) | X25519 (`x25519-dalek`) + HKDF-SHA256 | Ephemeral-static ECDH with vault ID & epoch bound in salt and AAD |
| Item & DEK Encryption | XChaCha20-Poly1305 | Fresh 256-bit DEK per item; item ID & epoch bound in AAD |
| Large Blob Chunking | 1 MiB chunks + BLAKE3 | Deterministic keyed nonces `(dek, item_id, index, is_final)` + AAD against reordering/truncation |
| Disaster Recovery Backup | Argon2id + XChaCha20-Poly1305 | OWASP params (`64 MiB`, `t=3`, `p=1`) with checksummed Base32 Recovery Key |
| Memory Hygiene | `zeroize` | Secret key types zeroized on drop |

## Security Boundaries

### 1. Blind Replica Isolation
A node paired with `PairingRole::BlindReplica` (such as an always-on headless Linux or macOS server) stores signed event envelopes and encrypted 1 MiB chunk files for offline catch-up:
- **Zero vault keys:** `PeerAdded` for a `BlindReplica` is validated to carry `sealed_epoch_key = None`, and `Storage::store_epoch_key` refuses to persist keys if `role == BlindReplica`.
- **Encrypted metadata:** Filenames, MIME types, text bodies, and thumbnails live inside `enc_metadata` ciphertext, unreadable to a Blind Replica.
- **Read-only enforcement:** Trusted peers reject any vault mutation (`ItemCreated`, `PeerAdded`, `PeerRevoked`, `CopyRecorded`, `ItemDeleted`) signed by a `BlindReplica`; only `PeerAddressAnnounced` is accepted.

### 2. Mutual QUIC Authentication & Revocation
- Every peer presents a self-signed Ed25519 X.509 certificate whose raw public key equals its `DeviceId`.
- Custom `rustls` `ClientCertVerifier` and `ServerCertVerifier` implementations reject unknown or revoked `DeviceId`s during the TLS 1.3 handshake (unknown clients are only permitted while an explicit, unexpired pairing session is open).
- `revoke_device` immediately closes active QUIC connections to the revoked peer, bumps the vault `epoch`, and seals the new `EpochKey` solely for remaining active `Trusted` peers.

## Honest Caveats & Limitations

1. **Offline Burn-After-N Eventual Consistency:** When peers are connected over Tailscale, `CopyRecorded` receipts propagate in milliseconds and burn on copy #3 everywhere. If two trusted devices already cached an item and both go offline simultaneously, each only sees its own local receipts until reconnecting.
2. **Pre-Revocation Compromise:** A stolen trusted device that already decrypted historical items before revocation retains whatever it cached prior to revocation; epoch rotation prevents it from accessing *future* drops and blocks it from the mesh.
3. **OS Clipboard Managers (Client Layer):** Desktop and mobile clients must set platform privacy hints (`ExcludeClipboardContentFromMonitorProcessing` on Windows, `org.nspasteboard.ConcealedType` on macOS, `EXTRA_IS_SENSITIVE` on Android 13+) when copying secrets.
