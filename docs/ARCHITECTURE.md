# FreeFlow Architecture

## 1. System Overview

FreeFlow is a local-first peer-to-peer mesh built around an **append-only signed event log** (`events`), a deterministic **CRDT-like state machine** (`state.rs`), and a **content-addressed encrypted chunk store** (`chunks/`).

```
apps/ (Desktop Tauri v2, Android Compose, freeflowd)   [Phases 2-4]
                         │
                         ▼
               crates/freeflow-core
   ┌───────────────────────────────────────────────┐
   │ FreeFlowNode (async orchestrator & API)       │
   │  ├─ state.rs     (signature & auth checks)    │
   │  ├─ storage.rs   (SQLite WAL + chunk files)   │
   │  └─ transport.rs (QUIC + mutual Ed25519 TLS)  │
   └───────────────────────────────────────────────┘
                         │
                         ▼
               crates/freeflow-crypto
   (Ed25519, X25519, XChaCha20-Poly1305, BLAKE3, Argon2id)
```

## 2. Event Log & State Convergence

Every mutation is a `SignedEvent` serialized canonically with `postcard` and signed with Ed25519:

- `VaultInitialized` — Establishes `vault_id`, initial admin `Trusted` peer, and Argon2id-wrapped `RecoveryBackup`.
- `PeerAdded` — Admits a `Trusted` device (with an X25519-sealed `EpochKey`) or a `BlindReplica` (with `sealed_epoch_key = None`).
- `PeerRevoked` — Marks a peer revoked, increments `current_epoch`, and distributes sealed keys for the new epoch only to active `Trusted` peers.
- `PeerAddressAnnounced` — Gossips updated `SocketAddr`s across the mesh without requiring Tailscale daemon socket access on Android.
- `ItemCreated` — Publishes `wrapped_dek`, `enc_metadata`, optional `BlobManifest`, and `RetentionPolicy`.
- `CopyRecorded` — Grow-only receipt set (`copy_receipts`) keyed by `(item_id, receipt_event_id)`. Reaching `max_copies` deterministically shreds the item locally across every peer.
- `ItemDeleted` / `ItemRetentionUpdated` — Tombstones items or adjusts TTL/burn policies.

## 3. Tiered Sync & Chunked Blobs

1. **Metadata Eager Everywhere:** `ItemCreated` events (including inline text snippets and encrypted thumbnails) sync to every connected peer.
2. **Full / Blind Replicas (`SyncPolicy::FullReplica`):** Desktops and `freeflowd` mirror all 1 MiB BLAKE3-addressed ciphertext chunks automatically.
3. **Mobile (`SyncPolicy::OnDemand`):** Devices below an `eager_threshold_bytes` policy keep large media as `BlobAvailability::RemoteOnly` until the user triggers `download_item_blob`, and can free space anytime with `evict_local_cache` without deleting the item from the mesh.

## 4. QUIC Wire Protocol (`freeflow/1`)

All peer-to-peer RPCs run over length-prefixed `postcard` frames on mutual TLS 1.3 QUIC streams:
- `SyncEvents { known_event_ids }` -> `Events { events }`
- `PushEvents { events }` -> `Ack`
- `RequestChunk { item_id, chunk_hash }` -> `ChunkData { data }`
- `PairingHandshake { token, joiner_identity, ... }` -> `PairingAccepted { vault_id, current_epoch, events, sealed_past_epochs, sas_code }`
