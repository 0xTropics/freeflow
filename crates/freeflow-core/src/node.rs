use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::future::Future;
use std::io::{Read, Write};
use std::net::SocketAddr;
use std::path::Path;
use std::pin::Pin;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use freeflow_crypto::{
    BlobManifest, CHUNK_SIZE, ChunkHash, DataEncryptionKey, DeviceId, DeviceKeypair,
    DevicePublicIdentity, EpochKey, PairingPayload, PairingRole, RecoveryKey, VaultId,
    compute_manifest_root_hash, decrypt_chunk, decrypt_payload, derive_sas_code, encrypt_chunk,
    encrypt_payload, open_epoch_key, seal_epoch_key, unwrap_dek, wrap_dek,
    wrap_vault_with_recovery_key,
};
use quinn::{Connection, Endpoint};
use rand::RngCore;
use rand::rngs::OsRng;
use tokio::sync::Mutex as AsyncMutex;
use tokio::task::JoinHandle;
use uuid::Uuid;

use crate::error::CoreError;
use crate::model::{
    CopyOutcome, EventPayload, EventSignature, FeedItemView, ItemKind, ItemMetadata,
    NodeStatusSnapshot, PeerPresence, PeerRecord, PeerRole, RetentionPolicy, SignedEvent,
    StorageStats, SyncPolicy,
};
use crate::state::{EVENT_SIGNATURE_DOMAIN, apply_event};
use crate::storage::Storage;
use crate::transport::{
    PeerAuthRegistry, PendingPairingSession, WireRequest, WireResponse, build_quic_endpoint,
    extract_peer_device_id, read_frame, write_frame,
};

#[derive(Clone)]
pub struct FreeFlowNode {
    inner: Arc<NodeInner>,
}

struct NodeInner {
    storage: Mutex<Storage>,
    sync_policy: SyncPolicy,
    endpoint: Endpoint,
    local_addr: SocketAddr,
    advertise_addrs: Vec<String>,
    auth_registry: Arc<RwLock<PeerAuthRegistry>>,
    connections: AsyncMutex<HashMap<DeviceId, Vec<Connection>>>,
    last_seen: Mutex<HashMap<DeviceId, i64>>,
    accept_task: Mutex<Option<JoinHandle<()>>>,
}

impl FreeFlowNode {
    /// Creates a brand new encrypted vault on this device and returns the one-time Recovery Key.
    pub async fn init_vault(
        data_dir: &Path,
        device_name: impl Into<String>,
        bind_addr: SocketAddr,
        sync_policy: SyncPolicy,
    ) -> Result<(Self, RecoveryKey), CoreError> {
        Self::init_vault_with_addrs(data_dir, device_name, bind_addr, None, sync_policy).await
    }

    /// Creates a new encrypted vault while advertising explicit mesh addresses (e.g. Tailscale IP).
    pub async fn init_vault_with_addrs(
        data_dir: &Path,
        device_name: impl Into<String>,
        bind_addr: SocketAddr,
        advertise_addrs: Option<Vec<String>>,
        sync_policy: SyncPolicy,
    ) -> Result<(Self, RecoveryKey), CoreError> {
        let device_name = device_name.into();
        let vault_id = VaultId::generate();
        let keypair = DeviceKeypair::generate();
        let epoch_key = EpochKey::generate();
        let recovery_key = RecoveryKey::generate();
        let recovery_backup =
            wrap_vault_with_recovery_key(&recovery_key, &vault_id, 1, &epoch_key)?;

        let auth_registry = Arc::new(RwLock::new(PeerAuthRegistry::default()));
        let endpoint = build_quic_endpoint(bind_addr, &keypair, Arc::clone(&auth_registry))?;
        let local_addr = endpoint
            .local_addr()
            .map_err(|e| CoreError::Transport(e.to_string()))?;
        let advertised = resolve_advertise_addrs(local_addr, advertise_addrs);

        let storage = Storage::init_new(
            data_dir,
            vault_id,
            keypair,
            PeerRole::Trusted,
            device_name.clone(),
            1,
        )?;
        storage.store_epoch_key(1, &epoch_key)?;

        let init_payload = EventPayload::VaultInitialized {
            admin_identity: storage.keypair().public_identity(),
            admin_name: device_name,
            admin_addrs: advertised.clone(),
            recovery_backup,
        };
        let event = build_signed_event(&storage, init_payload)?;
        apply_event(&storage, &event, unix_now())?;
        refresh_auth_registry(&storage, &auth_registry)?;

        let node = Self::spawn_with(
            storage,
            sync_policy,
            endpoint,
            local_addr,
            advertised,
            auth_registry,
        );
        Ok((node, recovery_key))
    }

    /// Re-opens an existing FreeFlow node (Trusted Peer or Blind Replica) from `data_dir`.
    pub async fn open(
        data_dir: &Path,
        bind_addr: SocketAddr,
        sync_policy: SyncPolicy,
    ) -> Result<Self, CoreError> {
        Self::open_with_addrs(data_dir, bind_addr, None, sync_policy).await
    }

    /// Re-opens an existing FreeFlow node while advertising explicit mesh addresses.
    pub async fn open_with_addrs(
        data_dir: &Path,
        bind_addr: SocketAddr,
        advertise_addrs: Option<Vec<String>>,
        sync_policy: SyncPolicy,
    ) -> Result<Self, CoreError> {
        let storage = Storage::open_existing(data_dir)?;
        let auth_registry = Arc::new(RwLock::new(PeerAuthRegistry::default()));
        refresh_auth_registry(&storage, &auth_registry)?;

        let endpoint =
            build_quic_endpoint(bind_addr, storage.keypair(), Arc::clone(&auth_registry))?;
        let local_addr = endpoint
            .local_addr()
            .map_err(|e| CoreError::Transport(e.to_string()))?;
        let advertised = resolve_advertise_addrs(local_addr, advertise_addrs);

        let node = Self::spawn_with(
            storage,
            sync_policy,
            endpoint,
            local_addr,
            advertised,
            auth_registry,
        );

        // Announce updated socket address to the mesh (permitted for both Trusted and BlindReplica).
        let _ = node.announce_local_address().await;
        Ok(node)
    }

    /// Reads node identity, peers, and storage stats from disk without binding a QUIC port.
    /// Safe to call concurrently while a daemon (`freeflowd run`) is active.
    pub fn inspect_offline(data_dir: &Path) -> Result<NodeStatusSnapshot, CoreError> {
        let storage = Storage::open_existing(data_dir)?;
        Ok(NodeStatusSnapshot {
            vault_id: storage.vault_id(),
            device_id: storage.device_id(),
            role: storage.role(),
            current_epoch: storage.current_epoch()?,
            peers: storage.list_peers()?,
            storage: storage.storage_stats()?,
        })
    }

    /// Pairs a new device (Trusted Peer or Blind Replica) to an existing vault using a QR offer.
    /// Returns the running node and the 6-digit SAS verification code.
    pub async fn pair_with_offer(
        data_dir: &Path,
        device_name: impl Into<String>,
        bind_addr: SocketAddr,
        sync_policy: SyncPolicy,
        offer: &PairingPayload,
    ) -> Result<(Self, String), CoreError> {
        Self::pair_with_offer_and_addrs(data_dir, device_name, bind_addr, None, sync_policy, offer)
            .await
    }

    /// Pairs a new device using a QR offer while advertising explicit mesh addresses.
    pub async fn pair_with_offer_and_addrs(
        data_dir: &Path,
        device_name: impl Into<String>,
        bind_addr: SocketAddr,
        advertise_addrs: Option<Vec<String>>,
        sync_policy: SyncPolicy,
        offer: &PairingPayload,
    ) -> Result<(Self, String), CoreError> {
        if offer.expires_at_unix <= unix_now() {
            return Err(CoreError::PairingRejected("pairing offer has expired".into()));
        }

        let device_name = device_name.into();
        let keypair = DeviceKeypair::generate();
        let role = match offer.role {
            PairingRole::TrustedPeer => PeerRole::Trusted,
            PairingRole::BlindReplica => PeerRole::BlindReplica,
        };

        let auth_registry = Arc::new(RwLock::new(PeerAuthRegistry {
            expected_pairing_host: Some(offer.host_device_id),
            ..Default::default()
        }));

        let endpoint = build_quic_endpoint(bind_addr, &keypair, Arc::clone(&auth_registry))?;
        let local_addr = endpoint
            .local_addr()
            .map_err(|e| CoreError::Transport(e.to_string()))?;
        let advertised = resolve_advertise_addrs(local_addr, advertise_addrs);

        let mut last_err = None;
        let mut conn_opt = None;
        for addr_str in &offer.host_addrs {
            if let Ok(sock) = addr_str.parse::<SocketAddr>() {
                match dial_addr(&endpoint, sock).await {
                    Ok(c) => {
                        conn_opt = Some(c);
                        break;
                    }
                    Err(e) => last_err = Some(e),
                }
            }
        }
        let conn = conn_opt.ok_or_else(|| {
            last_err.unwrap_or_else(|| CoreError::PairingRejected("no valid host address".into()))
        })?;

        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| CoreError::Transport(e.to_string()))?;
        let req = WireRequest::PairingHandshake {
            token: offer.token,
            joiner_device_id: keypair.device_id(),
            joiner_x25519_pk: keypair.x25519_public_bytes(),
            display_name: device_name.clone(),
            listen_addr: advertised[0].clone(),
        };
        write_frame(&mut send, &req).await?;
        let resp: WireResponse = read_frame(&mut recv).await?;

        let (vault_id, current_epoch, events, sealed_past_epochs, sas_code) = match resp {
            WireResponse::PairingAccepted {
                vault_id,
                current_epoch,
                events,
                sealed_past_epochs,
                sas_code,
            } => (
                vault_id,
                current_epoch,
                events,
                sealed_past_epochs,
                sas_code,
            ),
            WireResponse::Error(msg) => return Err(CoreError::PairingRejected(msg)),
            _ => return Err(CoreError::PairingRejected("unexpected pairing response".into())),
        };

        let expected_sas = derive_sas_code(
            &offer.vault_id,
            &offer.host_device_id,
            &keypair.device_id(),
            &offer.token,
        );
        if sas_code != expected_sas || vault_id != offer.vault_id {
            return Err(CoreError::PairingRejected("SAS or vault_id mismatch".into()));
        }

        let storage = Storage::init_new(
            data_dir,
            vault_id,
            keypair,
            role,
            device_name,
            current_epoch,
        )?;

        if role == PeerRole::Trusted {
            for (ep, sealed) in sealed_past_epochs {
                let key = open_epoch_key(
                    storage.keypair().x25519_secret(),
                    &sealed,
                    &vault_id,
                    ep,
                )?;
                storage.store_epoch_key(ep, &key)?;
            }
        }

        let now = unix_now();
        apply_event_batch(&storage, &events, now)?;

        if let Ok(mut reg) = auth_registry.write() {
            reg.expected_pairing_host = None;
        }
        refresh_auth_registry(&storage, &auth_registry)?;

        let node = Self::spawn_with(
            storage,
            sync_policy,
            endpoint,
            local_addr,
            advertised,
            auth_registry,
        );
        node.register_connection(offer.host_device_id, conn.clone())
            .await;
        {
            let node_bg = node.clone();
            let conn_bg = conn;
            tokio::spawn(async move {
                node_bg.handle_connection(conn_bg).await;
            });
        }
        node.sync_missing_blobs().await?;

        Ok((node, sas_code))
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.inner.local_addr
    }

    pub fn advertise_addrs(&self) -> &[String] {
        &self.inner.advertise_addrs
    }

    pub fn device_id(&self) -> DeviceId {
        self.inner.storage.lock().unwrap().device_id()
    }

    pub fn vault_id(&self) -> VaultId {
        self.inner.storage.lock().unwrap().vault_id()
    }

    pub fn role(&self) -> PeerRole {
        self.inner.storage.lock().unwrap().role()
    }

    pub fn current_epoch(&self) -> Result<u64, CoreError> {
        self.inner.storage.lock().unwrap().current_epoch()
    }

    pub fn list_peers(&self) -> Result<Vec<PeerRecord>, CoreError> {
        self.inner.storage.lock().unwrap().list_peers()
    }

    pub async fn peer_presence(&self) -> HashMap<DeviceId, PeerPresence> {
        let mut conns = self.inner.connections.lock().await;
        let seen_snapshot = self.inner.last_seen.lock().unwrap().clone();
        let peers = self
            .inner
            .storage
            .lock()
            .unwrap()
            .list_peers()
            .unwrap_or_default();

        let mut map = HashMap::new();
        for peer in peers {
            let online = if let Some(list) = conns.get_mut(&peer.device_id) {
                list.retain(|c| c.close_reason().is_none());
                !list.is_empty()
            } else {
                false
            };
            let last_seen_unix = seen_snapshot.get(&peer.device_id).copied();
            map.insert(
                peer.device_id,
                PeerPresence {
                    device_id: peer.device_id,
                    online,
                    last_seen_unix,
                },
            );
        }
        map
    }

    pub fn storage_stats(&self) -> Result<StorageStats, CoreError> {
        self.inner.storage.lock().unwrap().storage_stats()
    }

    /// Creates a QR-encodable pairing offer valid for `ttl_secs`. Only Trusted peers may pair others.
    pub fn create_pairing_offer(
        &self,
        role: PairingRole,
        ttl_secs: i64,
    ) -> Result<PairingPayload, CoreError> {
        let storage = self.inner.storage.lock().unwrap();
        if storage.role() != PeerRole::Trusted {
            return Err(CoreError::BlindReplicaReadOnly);
        }

        let mut token = [0u8; 32];
        OsRng.fill_bytes(&mut token);
        let expires_at_unix = unix_now().saturating_add(ttl_secs);

        if let Ok(mut reg) = self.inner.auth_registry.write() {
            reg.pending_pairings.insert(
                token,
                PendingPairingSession {
                    role,
                    expires_at_unix,
                },
            );
        }

        Ok(PairingPayload {
            version: 1,
            vault_id: storage.vault_id(),
            host_device_id: storage.device_id(),
            host_x25519_pk: storage.keypair().x25519_public_bytes(),
            host_addrs: self.inner.advertise_addrs.clone(),
            token,
            role,
            expires_at_unix,
        })
    }

    /// Posts an encrypted text snippet or secret to the feed.
    pub async fn post_text(
        &self,
        text: impl Into<String>,
        retention: RetentionPolicy,
    ) -> Result<Uuid, CoreError> {
        let text = text.into();
        let now = unix_now();
        let item_id = Uuid::new_v4();
        let metadata = ItemMetadata {
            kind: ItemKind::Text,
            title_or_filename: "Snippet".into(),
            mime_type: "text/plain; charset=utf-8".into(),
            byte_size: text.len() as u64,
            text_body: Some(text),
            thumbnail_bytes: None,
            created_at_unix: now,
        };

        let event = {
            let storage = self.inner.storage.lock().unwrap();
            if storage.role() != PeerRole::Trusted {
                return Err(CoreError::BlindReplicaReadOnly);
            }
            let epoch = storage.current_epoch()?;
            let epoch_key = storage.load_epoch_key(epoch)?;
            let dek = DataEncryptionKey::generate();

            let wrapped_dek = wrap_dek(&epoch_key, &dek, &storage.vault_id(), epoch, item_id)?;
            let meta_bytes = postcard::to_allocvec(&metadata)
                .map_err(|e| CoreError::Serialization(e.to_string()))?;
            let enc_metadata = encrypt_payload(&dek, &meta_bytes, item_id, epoch)?;

            let payload = EventPayload::ItemCreated {
                item_id,
                epoch,
                wrapped_dek,
                enc_metadata,
                manifest: None,
                retention,
            };
            let ev = build_signed_event(&storage, payload)?;
            apply_event(&storage, &ev, now)?;
            ev
        };

        self.broadcast_events(&[event]).await;
        Ok(item_id)
    }

    /// Streams `path` in 1 MiB encrypted BLAKE3-addressed chunks and publishes it to the mesh.
    pub async fn post_file(
        &self,
        path: &Path,
        kind: ItemKind,
        title_or_filename: Option<String>,
        thumbnail_bytes: Option<Vec<u8>>,
        retention: RetentionPolicy,
    ) -> Result<Uuid, CoreError> {
        let mut file = File::open(path)?;
        let file_meta = file.metadata()?;
        let total_len = file_meta.len();
        let item_id = Uuid::new_v4();
        let now = unix_now();

        let filename = title_or_filename.unwrap_or_else(|| {
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("file.bin")
                .to_string()
        });

        let mime_type = match kind {
            ItemKind::Text => "text/plain",
            ItemKind::Image => "image/jpeg",
            ItemKind::Video => "video/mp4",
            ItemKind::File => "application/octet-stream",
        }
        .to_string();

        let resolved_thumb = match (kind, thumbnail_bytes) {
            (_, Some(explicit)) => Some(explicit),
            (ItemKind::Image, None) => crate::thumbnail::generate_image_thumbnail(path),
            (_, None) => None,
        };

        let metadata = ItemMetadata {
            kind,
            title_or_filename: filename,
            mime_type,
            text_body: None,
            thumbnail_bytes: resolved_thumb,
            byte_size: total_len,
            created_at_unix: now,
        };

        let dek = DataEncryptionKey::generate();
        let mut descriptors = Vec::new();
        let mut encrypted_chunks = Vec::new();

        if total_len == 0 {
            let (desc, ct) = encrypt_chunk(&dek, item_id, 0, true, &[])?;
            descriptors.push(desc);
            encrypted_chunks.push((0u32, ct));
        } else {
            let mut buf = vec![0u8; CHUNK_SIZE];
            let mut bytes_read_total = 0u64;
            let mut idx = 0u32;
            loop {
                let n = read_exact_or_eof(&mut file, &mut buf)?;
                if n == 0 {
                    break;
                }
                bytes_read_total += n as u64;
                let is_final = bytes_read_total >= total_len;
                let (desc, ct) = encrypt_chunk(&dek, item_id, idx, is_final, &buf[..n])?;
                descriptors.push(desc);
                encrypted_chunks.push((idx, ct));
                idx += 1;
                if is_final {
                    break;
                }
            }
        }

        let root_hash = compute_manifest_root_hash(&descriptors);
        let manifest = BlobManifest {
            total_plaintext_len: total_len,
            chunk_size: CHUNK_SIZE as u32,
            chunks: descriptors.clone(),
            root_hash,
        };

        let event = {
            let storage = self.inner.storage.lock().unwrap();
            if storage.role() != PeerRole::Trusted {
                return Err(CoreError::BlindReplicaReadOnly);
            }
            let epoch = storage.current_epoch()?;
            let epoch_key = storage.load_epoch_key(epoch)?;
            let wrapped_dek = wrap_dek(&epoch_key, &dek, &storage.vault_id(), epoch, item_id)?;
            let meta_bytes = postcard::to_allocvec(&metadata)
                .map_err(|e| CoreError::Serialization(e.to_string()))?;
            let enc_metadata = encrypt_payload(&dek, &meta_bytes, item_id, epoch)?;

            let payload = EventPayload::ItemCreated {
                item_id,
                epoch,
                wrapped_dek,
                enc_metadata,
                manifest: Some(manifest),
                retention,
            };
            let ev = build_signed_event(&storage, payload)?;
            apply_event(&storage, &ev, now)?;

            for (idx, ct) in &encrypted_chunks {
                let desc = &descriptors[*idx as usize];
                storage.store_chunk(item_id, *idx, &desc.ciphertext_hash, ct)?;
            }
            ev
        };

        self.broadcast_events(&[event]).await;
        Ok(item_id)
    }

    /// Lists and decrypts active feed items. Refused on Blind Replicas.
    pub fn list_items(&self) -> Result<Vec<FeedItemView>, CoreError> {
        let storage = self.inner.storage.lock().unwrap();
        if storage.role() == PeerRole::BlindReplica {
            return Err(CoreError::BlindReplicaReadOnly);
        }

        let now = unix_now();
        let _ = storage.sweep_expired(now)?;
        let rows = storage.list_items()?;
        let mut views = Vec::new();

        for row in rows {
            if row.burned || row.deleted {
                continue;
            }
            let Some(wrapped_dek) = &row.wrapped_dek else {
                continue;
            };
            let Some(enc_meta) = &row.enc_metadata else {
                continue;
            };
            let Ok(epoch_key) = storage.load_epoch_key(row.epoch) else {
                continue;
            };
            let dek = unwrap_dek(
                &epoch_key,
                wrapped_dek,
                &storage.vault_id(),
                row.epoch,
                row.item_id,
            )?;
            let meta_bytes = decrypt_payload(&dek, enc_meta, row.item_id, row.epoch)?;
            let meta: ItemMetadata = postcard::from_bytes(&meta_bytes)
                .map_err(|e| CoreError::Serialization(e.to_string()))?;
            let copy_count = storage.count_copy_receipts(row.item_id)?;
            let availability = storage.item_blob_availability(&row)?;

            views.push(FeedItemView {
                item_id: row.item_id,
                author: row.author,
                created_at_unix: row.created_at_unix,
                epoch: row.epoch,
                kind: meta.kind,
                title_or_filename: meta.title_or_filename,
                mime_type: meta.mime_type,
                text_body: meta.text_body,
                thumbnail_bytes: meta.thumbnail_bytes,
                byte_size: meta.byte_size,
                retention: row.retention,
                copy_count,
                availability,
            });
        }

        Ok(views)
    }

    /// Records a user Copy action and shreds the item everywhere once `max_copies` is reached.
    pub async fn record_copy(&self, item_id: Uuid) -> Result<CopyOutcome, CoreError> {
        let now = unix_now();
        let (event, count, max_copies, burned_now) = {
            let storage = self.inner.storage.lock().unwrap();
            if storage.role() != PeerRole::Trusted {
                return Err(CoreError::BlindReplicaReadOnly);
            }
            let item = storage
                .get_item(item_id)?
                .ok_or(CoreError::ItemNotFound(item_id))?;
            if item.burned || item.deleted {
                return Err(CoreError::ItemBurnedOrDeleted(item_id));
            }

            let ev = build_signed_event(&storage, EventPayload::CopyRecorded { item_id })?;
            apply_event(&storage, &ev, now)?;
            let count = storage.count_copy_receipts(item_id)?;
            let after = storage.get_item(item_id)?;
            let burned_now = after.is_none_or(|r| r.burned);
            (ev, count, item.max_copies, burned_now)
        };

        self.broadcast_events(&[event]).await;
        Ok(CopyOutcome::Copied {
            count,
            max_copies,
            burned_now,
        })
    }

    /// Downloads any missing encrypted chunks from connected peers, verifies BLAKE3 hashes,
    /// and decrypts the full file to `dest_path`.
    pub async fn download_item_blob(&self, item_id: Uuid, dest_path: &Path) -> Result<(), CoreError> {
        let (epoch, wrapped_dek, manifest) = {
            let storage = self.inner.storage.lock().unwrap();
            if storage.role() != PeerRole::Trusted {
                return Err(CoreError::BlindReplicaReadOnly);
            }
            let row = storage
                .get_item(item_id)?
                .ok_or(CoreError::ItemNotFound(item_id))?;
            if row.burned || row.deleted {
                return Err(CoreError::ItemBurnedOrDeleted(item_id));
            }
            let wrapped_dek = row
                .wrapped_dek
                .ok_or(CoreError::ItemBurnedOrDeleted(item_id))?;
            let manifest = row
                .manifest
                .ok_or_else(|| CoreError::BlobUnavailable(item_id))?;
            (row.epoch, wrapped_dek, manifest)
        };

        self.fetch_missing_chunks_for_item(item_id, &manifest).await?;

        let storage = self.inner.storage.lock().unwrap();
        let epoch_key = storage.load_epoch_key(epoch)?;
        let dek = unwrap_dek(&epoch_key, &wrapped_dek, &storage.vault_id(), epoch, item_id)?;

        let tmp_dest = dest_path.with_extension("freeflow.tmp");
        let mut out = File::create(&tmp_dest)?;
        let total_chunks = manifest.chunks.len();

        for (i, desc) in manifest.chunks.iter().enumerate() {
            let is_final = i + 1 == total_chunks;
            let ciphertext = storage
                .read_chunk(item_id, &desc.ciphertext_hash)?
                .ok_or(CoreError::BlobUnavailable(item_id))?;
            let plaintext = decrypt_chunk(
                &dek,
                item_id,
                desc.index,
                is_final,
                &desc.ciphertext_hash,
                &ciphertext,
            )?;
            out.write_all(&plaintext)?;
        }
        out.flush()?;
        std::fs::rename(tmp_dest, dest_path)?;
        Ok(())
    }

    pub fn evict_local_cache(&self, item_id: Uuid) -> Result<(), CoreError> {
        self.inner.storage.lock().unwrap().evict_local_blobs(item_id)
    }

    pub async fn delete_item(&self, item_id: Uuid) -> Result<(), CoreError> {
        let now = unix_now();
        let event = {
            let storage = self.inner.storage.lock().unwrap();
            if storage.role() != PeerRole::Trusted {
                return Err(CoreError::BlindReplicaReadOnly);
            }
            if storage.get_item(item_id)?.is_none() {
                return Err(CoreError::ItemNotFound(item_id));
            }
            let ev = build_signed_event(&storage, EventPayload::ItemDeleted { item_id })?;
            apply_event(&storage, &ev, now)?;
            ev
        };

        self.broadcast_events(&[event]).await;
        Ok(())
    }

    /// Revokes `target_device_id`, bumps the vault epoch, re-wraps the new epoch key solely
    /// for remaining Trusted peers, and immediately drops any active connection to the target.
    pub async fn revoke_device(&self, target_device_id: DeviceId) -> Result<(), CoreError> {
        let now = unix_now();
        let event = {
            let storage = self.inner.storage.lock().unwrap();
            if storage.role() != PeerRole::Trusted {
                return Err(CoreError::BlindReplicaReadOnly);
            }
            if target_device_id == storage.device_id() {
                return Err(CoreError::InvalidEvent(
                    "cannot revoke self directly".into(),
                ));
            }
            let target = storage
                .get_peer(&target_device_id)?
                .ok_or(CoreError::UnknownPeer(target_device_id))?;
            if target.revoked_at_unix.is_some() {
                return Err(CoreError::PeerRevoked(target_device_id));
            }

            let new_epoch = storage.current_epoch()? + 1;
            let new_epoch_key = EpochKey::generate();
            let peers = storage.list_peers()?;
            let mut sealed_keys = Vec::new();

            for peer in peers {
                if peer.revoked_at_unix.is_none()
                    && peer.device_id != target_device_id
                    && peer.role == PeerRole::Trusted
                {
                    let sealed = seal_epoch_key(
                        &peer.x25519_pk,
                        &new_epoch_key,
                        &storage.vault_id(),
                        new_epoch,
                    )?;
                    sealed_keys.push((peer.device_id, sealed));
                }
            }

            let ev = build_signed_event(
                &storage,
                EventPayload::PeerRevoked {
                    target_device_id,
                    new_epoch,
                    sealed_new_epoch_keys: sealed_keys,
                },
            )?;
            apply_event(&storage, &ev, now)?;
            refresh_auth_registry(&storage, &self.inner.auth_registry)?;
            ev
        };

        self.disconnect_peer(&target_device_id).await;
        self.broadcast_events(&[event]).await;
        Ok(())
    }

    pub async fn announce_local_address(&self) -> Result<(), CoreError> {
        let now = unix_now();
        let event = {
            let storage = self.inner.storage.lock().unwrap();
            let ev = build_signed_event(
                &storage,
                EventPayload::PeerAddressAnnounced {
                    addrs: self.inner.advertise_addrs.clone(),
                },
            )?;
            apply_event(&storage, &ev, now)?;
            ev
        };
        self.broadcast_events(&[event]).await;
        Ok(())
    }

    /// Synchronizes all missing events and policy-eligible blobs with all reachable active peers.
    pub async fn sync_with_peers(&self) -> Result<(), CoreError> {
        let peers = self.active_remote_peers()?;
        for peer in peers {
            if let Ok(conn) = self.ensure_peer_connection(&peer).await {
                let _ = self.sync_events_with_conn(&conn).await;
            }
        }
        self.sync_missing_blobs().await?;
        Ok(())
    }

    pub fn sweep_expired(&self) -> Result<usize, CoreError> {
        self.inner
            .storage
            .lock()
            .unwrap()
            .sweep_expired(unix_now())
    }

    pub async fn shutdown(&self) {
        if let Some(handle) = self.inner.accept_task.lock().unwrap().take() {
            handle.abort();
        }
        {
            let mut conns = self.inner.connections.lock().await;
            for (_, vec) in conns.drain() {
                for c in vec {
                    c.close(0u32.into(), b"shutdown");
                }
            }
        }
        self.inner.endpoint.close(0u32.into(), b"shutdown");
        self.inner.endpoint.wait_idle().await;
    }

    fn spawn_with(
        storage: Storage,
        sync_policy: SyncPolicy,
        endpoint: Endpoint,
        local_addr: SocketAddr,
        advertise_addrs: Vec<String>,
        auth_registry: Arc<RwLock<PeerAuthRegistry>>,
    ) -> Self {
        let inner = Arc::new(NodeInner {
            storage: Mutex::new(storage),
            sync_policy,
            endpoint: endpoint.clone(),
            local_addr,
            advertise_addrs,
            auth_registry,
            connections: AsyncMutex::new(HashMap::new()),
            last_seen: Mutex::new(HashMap::new()),
            accept_task: Mutex::new(None),
        });

        let weak_inner = Arc::downgrade(&inner);
        let handle = tokio::spawn(async move {
            while let Some(incoming) = endpoint.accept().await {
                let Some(strong) = weak_inner.upgrade() else {
                    break;
                };
                let node = FreeFlowNode { inner: strong };
                tokio::spawn(async move {
                    if let Ok(conn) = incoming.await {
                        node.handle_connection(conn).await;
                    }
                });
            }
        });

        *inner.accept_task.lock().unwrap() = Some(handle);
        Self { inner }
    }

    fn handle_connection(self, conn: Connection) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(async move {
            let peer_id = match extract_peer_device_id(&conn) {
                Ok(id) => id,
                Err(_) => {
                    conn.close(1u32.into(), b"invalid identity");
                    return;
                }
            };

            {
                let is_known_active = self
                    .inner
                    .storage
                    .lock()
                    .unwrap()
                    .get_peer(&peer_id)
                    .ok()
                    .flatten()
                    .is_some_and(|p| p.revoked_at_unix.is_none());
                if is_known_active {
                    self.register_connection(peer_id, conn.clone()).await;
                }
            }

            while let Ok((mut send, mut recv)) = conn.accept_bi().await {
                let req: WireRequest = match read_frame(&mut recv).await {
                    Ok(r) => r,
                    Err(_) => break,
                };
                let resp = self.handle_request(peer_id, &conn, req).await;
                if write_frame(&mut send, &resp).await.is_err() {
                    break;
                }
            }
        })
    }

    async fn handle_request(
        &self,
        tls_peer_id: DeviceId,
        conn: &Connection,
        req: WireRequest,
    ) -> WireResponse {
        if !matches!(req, WireRequest::PairingHandshake { .. })
            && !self.is_active_peer(&tls_peer_id)
        {
            conn.close(2u32.into(), b"peer revoked");
            return WireResponse::Error("peer revoked".into());
        }
        self.mark_peer_seen(tls_peer_id);

        match req {
            WireRequest::SyncEvents { known_event_ids } => {
                let known: HashSet<Uuid> = known_event_ids.into_iter().collect();
                let storage = self.inner.storage.lock().unwrap();
                match storage.list_all_events() {
                    Ok(events) => {
                        let missing: Vec<SignedEvent> = events
                            .into_iter()
                            .filter(|e| !known.contains(&e.event_id))
                            .collect();
                        WireResponse::Events { events: missing }
                    }
                    Err(e) => WireResponse::Error(e.to_string()),
                }
            }
            WireRequest::PushEvents { events } => {
                let (applied, revoked_peers, new_items) = {
                    let storage = self.inner.storage.lock().unwrap();
                    let before = storage.event_count().unwrap_or(0);
                    let now = unix_now();
                    let outcome = match apply_event_batch(&storage, &events, now) {
                        Ok(o) => o,
                        Err(e) => return WireResponse::Error(e.to_string()),
                    };
                    let applied = storage.event_count().unwrap_or(before).saturating_sub(before);
                    let _ = refresh_auth_registry(&storage, &self.inner.auth_registry);
                    (applied, outcome.0, outcome.1)
                };

                if applied > 0 {
                    tracing::info!(
                        peer = %tls_peer_id.short_id(),
                        applied_events = applied,
                        new_items = new_items.len(),
                        "received pushed events from peer"
                    );
                }

                for rev in revoked_peers {
                    self.disconnect_peer(&rev).await;
                }
                if !new_items.is_empty() {
                    let _ = self.sync_missing_blobs().await;
                }
                WireResponse::Ack
            }
            WireRequest::RequestChunk {
                item_id,
                chunk_hash,
            } => {
                let storage = self.inner.storage.lock().unwrap();
                match storage.read_chunk(item_id, &chunk_hash) {
                    Ok(data) => WireResponse::ChunkData { data },
                    Err(e) => WireResponse::Error(e.to_string()),
                }
            }
            WireRequest::PairingHandshake {
                token,
                joiner_device_id,
                joiner_x25519_pk,
                display_name,
                listen_addr,
            } => {
                if joiner_device_id != tls_peer_id {
                    return WireResponse::Error("TLS identity mismatch".into());
                }

                let session = {
                    let now = unix_now();
                    let mut reg = self.inner.auth_registry.write().unwrap();
                    match reg.pending_pairings.remove(&token) {
                        Some(s) if s.expires_at_unix > now => s,
                        _ => return WireResponse::Error("invalid or expired pairing token".into()),
                    }
                };

                let (peer_added_event, response) = {
                    let storage = self.inner.storage.lock().unwrap();
                    if storage.role() != PeerRole::Trusted {
                        return WireResponse::Error("blind replica cannot accept pairing".into());
                    }

                    let current_epoch = match storage.current_epoch() {
                        Ok(e) => e,
                        Err(e) => return WireResponse::Error(e.to_string()),
                    };
                    let role = match session.role {
                        PairingRole::TrustedPeer => PeerRole::Trusted,
                        PairingRole::BlindReplica => PeerRole::BlindReplica,
                    };

                    let (sealed_current, sealed_past) = if role == PeerRole::Trusted {
                        let cur_key = match storage.load_epoch_key(current_epoch) {
                            Ok(k) => k,
                            Err(e) => return WireResponse::Error(e.to_string()),
                        };
                        let sealed_cur = match seal_epoch_key(
                            &joiner_x25519_pk,
                            &cur_key,
                            &storage.vault_id(),
                            current_epoch,
                        ) {
                            Ok(s) => s,
                            Err(e) => return WireResponse::Error(e.to_string()),
                        };

                        let mut past = Vec::new();
                        if let Ok(all_epochs) = storage.load_all_epoch_keys() {
                            for (ep, k) in all_epochs {
                                if let Ok(s) = seal_epoch_key(
                                    &joiner_x25519_pk,
                                    &k,
                                    &storage.vault_id(),
                                    ep,
                                ) {
                                    past.push((ep, s));
                                }
                            }
                        }
                        (Some(sealed_cur), past)
                    } else {
                        (None, Vec::new())
                    };

                    let payload = EventPayload::PeerAdded {
                        peer: DevicePublicIdentity {
                            device_id: joiner_device_id,
                            x25519_pk: joiner_x25519_pk,
                        },
                        display_name,
                        role,
                        addrs: vec![listen_addr],
                        epoch: current_epoch,
                        sealed_epoch_key: sealed_current,
                    };

                    let ev = match build_signed_event(&storage, payload) {
                        Ok(ev) => ev,
                        Err(e) => return WireResponse::Error(e.to_string()),
                    };
                    if let Err(e) = apply_event(&storage, &ev, unix_now()) {
                        return WireResponse::Error(e.to_string());
                    }
                    let _ = refresh_auth_registry(&storage, &self.inner.auth_registry);

                    let all_events = match storage.list_all_events() {
                        Ok(evs) => evs,
                        Err(e) => return WireResponse::Error(e.to_string()),
                    };
                    let sas_code = derive_sas_code(
                        &storage.vault_id(),
                        &storage.device_id(),
                        &joiner_device_id,
                        &token,
                    );

                    (
                        ev,
                        WireResponse::PairingAccepted {
                            vault_id: storage.vault_id(),
                            current_epoch,
                            events: all_events,
                            sealed_past_epochs: sealed_past,
                            sas_code,
                        },
                    )
                };

                self.register_connection(joiner_device_id, conn.clone()).await;
                let self_bg = self.clone();
                tokio::spawn(async move {
                    self_bg
                        .broadcast_events_excluding(&[peer_added_event], Some(joiner_device_id))
                        .await;
                });
                response
            }
        }
    }

    async fn sync_events_with_conn(&self, conn: &Connection) -> Result<(), CoreError> {
        let known_ids = self.inner.storage.lock().unwrap().list_event_ids()?;
        let (mut send, mut recv) = conn
            .open_bi()
            .await
            .map_err(|e| CoreError::Transport(e.to_string()))?;
        write_frame(
            &mut send,
            &WireRequest::SyncEvents {
                known_event_ids: known_ids,
            },
        )
        .await?;
        let resp: WireResponse = read_frame(&mut recv).await?;

        if let WireResponse::Events { events } = resp
            && !events.is_empty()
        {
            let (applied, revoked, new_items) = {
                let storage = self.inner.storage.lock().unwrap();
                let before = storage.event_count().unwrap_or(0);
                let (revoked, new_items) = apply_event_batch(&storage, &events, unix_now())?;
                let applied = storage.event_count().unwrap_or(before).saturating_sub(before);
                refresh_auth_registry(&storage, &self.inner.auth_registry)?;
                (applied, revoked, new_items)
            };
            if applied > 0 {
                tracing::info!(
                    remote = %conn.remote_address(),
                    applied_events = applied,
                    new_items = new_items.len(),
                    "pulled new events from peer"
                );
            }
            for rev in revoked {
                self.disconnect_peer(&rev).await;
            }
        }

        // Also push any local events the remote might not have.
        let local_events = self.inner.storage.lock().unwrap().list_all_events()?;
        if !local_events.is_empty() {
            let (mut send2, mut recv2) = conn
                .open_bi()
                .await
                .map_err(|e| CoreError::Transport(e.to_string()))?;
            write_frame(
                &mut send2,
                &WireRequest::PushEvents {
                    events: local_events,
                },
            )
            .await?;
            let _: WireResponse = read_frame(&mut recv2).await?;
        }

        Ok(())
    }

    async fn sync_missing_blobs(&self) -> Result<(), CoreError> {
        let items_to_fetch: Vec<(Uuid, BlobManifest)> = {
            let storage = self.inner.storage.lock().unwrap();
            let policy = if storage.role() == PeerRole::BlindReplica {
                SyncPolicy::FullReplica
            } else {
                self.inner.sync_policy
            };

            let mut list = Vec::new();
            for item in storage.list_items()? {
                if item.burned || item.deleted {
                    continue;
                }
                if let Some(manifest) = item.manifest {
                    let eager = match policy {
                        SyncPolicy::FullReplica => true,
                        SyncPolicy::OnDemand {
                            eager_threshold_bytes,
                        } => manifest.total_plaintext_len <= eager_threshold_bytes,
                    };
                    if eager && !storage.missing_chunks(item.item_id, &manifest)?.is_empty() {
                        list.push((item.item_id, manifest));
                    }
                }
            }
            list
        };

        for (item_id, manifest) in items_to_fetch {
            let _ = self.fetch_missing_chunks_for_item(item_id, &manifest).await;
        }
        Ok(())
    }

    async fn fetch_missing_chunks_for_item(
        &self,
        item_id: Uuid,
        manifest: &BlobManifest,
    ) -> Result<(), CoreError> {
        let missing: Vec<(u32, ChunkHash)> = {
            let storage = self.inner.storage.lock().unwrap();
            let mut list = Vec::new();
            for c in &manifest.chunks {
                if !storage.has_chunk(&c.ciphertext_hash)? {
                    list.push((c.index, c.ciphertext_hash));
                }
            }
            list
        };

        if missing.is_empty() {
            return Ok(());
        }

        let peers = self.active_remote_peers()?;
        for (chunk_idx, chunk_hash) in missing {
            let mut fetched = false;
            for peer in &peers {
                let Ok(conn) = self.ensure_peer_connection(peer).await else {
                    continue;
                };
                let Ok((mut send, mut recv)) = conn.open_bi().await else {
                    continue;
                };
                if write_frame(
                    &mut send,
                    &WireRequest::RequestChunk {
                        item_id,
                        chunk_hash,
                    },
                )
                .await
                .is_err()
                {
                    continue;
                }
                if let Ok(WireResponse::ChunkData { data: Some(bytes) }) = read_frame(&mut recv).await
                    && ChunkHash::of_bytes(&bytes) == chunk_hash
                {
                    self.inner.storage.lock().unwrap().store_chunk(
                        item_id,
                        chunk_idx,
                        &chunk_hash,
                        &bytes,
                    )?;
                    tracing::info!(
                        item_id = %item_id,
                        chunk_index = chunk_idx,
                        bytes = bytes.len(),
                        peer = %peer.device_id.short_id(),
                        "mirrored encrypted chunk"
                    );
                    fetched = true;
                    break;
                }
            }
            if !fetched {
                return Err(CoreError::BlobUnavailable(item_id));
            }
        }
        Ok(())
    }

    async fn broadcast_events(&self, events: &[SignedEvent]) {
        self.broadcast_events_excluding(events, None).await;
    }

    async fn broadcast_events_excluding(
        &self,
        events: &[SignedEvent],
        exclude_peer: Option<DeviceId>,
    ) {
        if events.is_empty() {
            return;
        }
        let Ok(peers) = self.active_remote_peers() else {
            return;
        };
        for peer in peers {
            if exclude_peer == Some(peer.device_id) {
                continue;
            }
            if let Ok(conn) = self.ensure_peer_connection(&peer).await
                && let Ok((mut send, mut recv)) = conn.open_bi().await
                && write_frame(
                    &mut send,
                    &WireRequest::PushEvents {
                        events: events.to_vec(),
                    },
                )
                .await
                .is_ok()
            {
                let _: Result<WireResponse, _> = read_frame(&mut recv).await;
            }
        }
    }

    fn active_remote_peers(&self) -> Result<Vec<PeerRecord>, CoreError> {
        let storage = self.inner.storage.lock().unwrap();
        let self_id = storage.device_id();
        Ok(storage
            .list_peers()?
            .into_iter()
            .filter(|p| p.device_id != self_id && p.revoked_at_unix.is_none())
            .collect())
    }

    async fn register_connection(&self, peer_id: DeviceId, conn: Connection) {
        self.mark_peer_seen(peer_id);
        let mut conns = self.inner.connections.lock().await;
        let list = conns.entry(peer_id).or_default();
        list.retain(|c| c.close_reason().is_none());
        let stable = conn.stable_id();
        if !list.iter().any(|c| c.stable_id() == stable) {
            list.push(conn);
        }
    }

    fn mark_peer_seen(&self, peer_id: DeviceId) {
        self.inner
            .last_seen
            .lock()
            .unwrap()
            .insert(peer_id, unix_now());
    }

    fn is_active_peer(&self, peer_id: &DeviceId) -> bool {
        self.inner
            .storage
            .lock()
            .unwrap()
            .get_peer(peer_id)
            .ok()
            .flatten()
            .is_some_and(|p| p.revoked_at_unix.is_none())
    }

    async fn ensure_peer_connection(&self, peer: &PeerRecord) -> Result<Connection, CoreError> {
        {
            let mut conns = self.inner.connections.lock().await;
            if let Some(list) = conns.get_mut(&peer.device_id) {
                list.retain(|c| c.close_reason().is_none());
                if let Some(existing) = list.first() {
                    return Ok(existing.clone());
                }
            }
        }

        let mut last_err = None;
        for addr_str in &peer.addrs {
            if let Ok(addr) = addr_str.parse::<SocketAddr>() {
                match dial_addr(&self.inner.endpoint, addr).await {
                    Ok(conn) => {
                        let verified_id = extract_peer_device_id(&conn)?;
                        if verified_id != peer.device_id {
                            conn.close(1u32.into(), b"device_id mismatch");
                            continue;
                        }
                        self.register_connection(peer.device_id, conn.clone())
                            .await;
                        let self_bg = self.clone();
                        let conn_bg = conn.clone();
                        tokio::spawn(async move {
                            self_bg.handle_connection(conn_bg).await;
                        });
                        return Ok(conn);
                    }
                    Err(e) => last_err = Some(e),
                }
            }
        }

        Err(last_err.unwrap_or_else(|| {
            CoreError::Transport(format!("unable to reach peer {}", peer.device_id))
        }))
    }

    async fn disconnect_peer(&self, peer_id: &DeviceId) {
        if let Some(list) = self.inner.connections.lock().await.remove(peer_id) {
            for conn in list {
                conn.close(2u32.into(), b"peer revoked");
            }
        }
    }
}

async fn dial_addr(endpoint: &Endpoint, addr: SocketAddr) -> Result<Connection, CoreError> {
    let connecting = endpoint
        .connect(addr, "freeflow.local")
        .map_err(|e| CoreError::Transport(e.to_string()))?;
    tokio::time::timeout(Duration::from_secs(5), connecting)
        .await
        .map_err(|_| CoreError::Transport(format!("connect timeout to {addr}")))?
        .map_err(|e| CoreError::Transport(e.to_string()))
}

fn build_signed_event(storage: &Storage, payload: EventPayload) -> Result<SignedEvent, CoreError> {
    let vault_id = storage.vault_id();
    let event_id = Uuid::new_v4();
    let author = storage.device_id();
    let seq = storage.next_local_seq()?;
    let timestamp_unix = unix_now();
    let canonical = SignedEvent::canonical_signing_bytes(
        vault_id,
        event_id,
        author,
        seq,
        timestamp_unix,
        &payload,
    )?;
    let sig = storage
        .keypair()
        .sign_domain(EVENT_SIGNATURE_DOMAIN, &canonical);

    Ok(SignedEvent {
        vault_id,
        event_id,
        author,
        seq,
        timestamp_unix,
        payload,
        signature: EventSignature(sig),
    })
}

fn apply_event_batch(
    storage: &Storage,
    events: &[SignedEvent],
    now_unix: i64,
) -> Result<(Vec<DeviceId>, Vec<Uuid>), CoreError> {
    let mut pending: Vec<&SignedEvent> = events.iter().collect();
    let mut revoked = Vec::new();
    let mut new_items = Vec::new();

    // Retry passes handle arbitrary delivery order (e.g., PeerAdded before ItemCreated).
    while !pending.is_empty() {
        let mut next_pending = Vec::new();
        let mut made_progress = false;
        let mut last_err = None;

        for ev in pending {
            match apply_event(storage, ev, now_unix) {
                Ok(outcome) => {
                    made_progress = true;
                    if let Some(rev) = outcome.revoked_peer {
                        revoked.push(rev);
                    }
                    if let Some(item_id) = outcome.new_item_id {
                        new_items.push(item_id);
                    }
                }
                Err(CoreError::UnknownPeer(_)) => {
                    last_err = Some(CoreError::UnknownPeer(ev.author));
                    next_pending.push(ev);
                }
                Err(e) => return Err(e),
            }
        }

        if !made_progress {
            return Err(last_err.unwrap_or_else(|| {
                CoreError::InvalidEvent("unable to apply event batch".into())
            }));
        }
        pending = next_pending;
    }

    Ok((revoked, new_items))
}

fn refresh_auth_registry(
    storage: &Storage,
    registry: &Arc<RwLock<PeerAuthRegistry>>,
) -> Result<(), CoreError> {
    let peers = storage.list_peers()?;
    let mut active = HashSet::new();
    for p in peers {
        if p.revoked_at_unix.is_none() {
            active.insert(p.device_id);
        }
    }
    let mut guard = registry.write().unwrap();
    guard.active_peers = active;
    Ok(())
}

fn read_exact_or_eof(file: &mut File, buf: &mut [u8]) -> Result<usize, std::io::Error> {
    let mut total = 0;
    while total < buf.len() {
        let n = file.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

pub(crate) fn resolve_advertise_addrs(
    local_addr: SocketAddr,
    advertise_addrs: Option<Vec<String>>,
) -> Vec<String> {
    let filtered: Vec<String> = advertise_addrs
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    if filtered.is_empty() {
        vec![local_addr.to_string()]
    } else {
        filtered
    }
}

pub(crate) fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
