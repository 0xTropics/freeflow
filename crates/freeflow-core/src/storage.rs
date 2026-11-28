use std::fs;
use std::path::{Path, PathBuf};

use freeflow_crypto::{
    BlobManifest, ChunkHash, DeviceId, DeviceKeypair, EncryptedPayload, EpochKey, VaultId,
    WrappedDek,
};
use rusqlite::{Connection, OptionalExtension, params};
use uuid::Uuid;
use zeroize::Zeroize;

use crate::error::CoreError;
use crate::model::{BlobAvailability, PeerRecord, PeerRole, RetentionPolicy, SignedEvent, StorageStats};

#[derive(Debug, Clone)]
pub(crate) struct StoredItemRow {
    pub item_id: Uuid,
    pub author: DeviceId,
    pub created_at_unix: i64,
    pub epoch: u64,
    pub wrapped_dek: Option<WrappedDek>,
    pub enc_metadata: Option<EncryptedPayload>,
    pub manifest: Option<BlobManifest>,
    pub retention: RetentionPolicy,
    pub expires_at_unix: Option<i64>,
    pub max_copies: Option<u32>,
    pub burned: bool,
    pub deleted: bool,
}

pub(crate) struct Storage {
    conn: Connection,
    chunks_dir: PathBuf,
    vault_id: VaultId,
    role: PeerRole,
    keypair: DeviceKeypair,
}

impl Storage {
    pub fn init_new(
        data_dir: &Path,
        vault_id: VaultId,
        keypair: DeviceKeypair,
        role: PeerRole,
        display_name: String,
        current_epoch: u64,
    ) -> Result<Self, CoreError> {
        fs::create_dir_all(data_dir)?;
        let chunks_dir = data_dir.join("chunks");
        fs::create_dir_all(&chunks_dir)?;

        let db_path = data_dir.join("freeflow.db");
        let conn = Connection::open(&db_path)?;
        init_schema(&conn)?;

        let device_id = keypair.device_id();
        let (ed_sk, x_sk) = keypair.to_bytes();

        conn.execute(
            "INSERT INTO node_meta (
                id, vault_id, device_id, ed25519_sk, x25519_sk, role, current_epoch, local_seq, display_name
            ) VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, 0, ?7)",
            params![
                vault_id.as_bytes().as_slice(),
                device_id.as_bytes().as_slice(),
                ed_sk.as_slice(),
                x_sk.as_slice(),
                role.as_str(),
                current_epoch as i64,
                display_name,
            ],
        )?;

        Ok(Self {
            conn,
            chunks_dir,
            vault_id,
            role,
            keypair,
        })
    }

    pub fn open_existing(data_dir: &Path) -> Result<Self, CoreError> {
        let db_path = data_dir.join("freeflow.db");
        let chunks_dir = data_dir.join("chunks");
        fs::create_dir_all(&chunks_dir)?;

        let conn = Connection::open(&db_path)?;
        init_schema(&conn)?;

        let (vault_bytes, ed_bytes, x_bytes, role_str): (Vec<u8>, Vec<u8>, Vec<u8>, String) =
            conn.query_row(
                "SELECT vault_id, ed25519_sk, x25519_sk, role FROM node_meta WHERE id = 1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;

        let vault_arr: [u8; 16] = vault_bytes
            .try_into()
            .map_err(|_| CoreError::InvalidEvent("corrupt vault_id".into()))?;
        let mut ed_arr: [u8; 32] = ed_bytes
            .try_into()
            .map_err(|_| CoreError::InvalidEvent("corrupt ed25519_sk".into()))?;
        let mut x_arr: [u8; 32] = x_bytes
            .try_into()
            .map_err(|_| CoreError::InvalidEvent("corrupt x25519_sk".into()))?;

        let keypair = DeviceKeypair::from_bytes(ed_arr, x_arr);
        ed_arr.zeroize();
        x_arr.zeroize();

        let role = PeerRole::parse(&role_str)
            .ok_or_else(|| CoreError::InvalidEvent(format!("invalid role {role_str}")))?;

        Ok(Self {
            conn,
            chunks_dir,
            vault_id: VaultId::from_bytes(vault_arr),
            role,
            keypair,
        })
    }

    pub fn vault_id(&self) -> VaultId {
        self.vault_id
    }

    pub fn role(&self) -> PeerRole {
        self.role
    }

    pub fn keypair(&self) -> &DeviceKeypair {
        &self.keypair
    }

    pub fn device_id(&self) -> DeviceId {
        self.keypair.device_id()
    }

    pub fn current_epoch(&self) -> Result<u64, CoreError> {
        let epoch: i64 = self.conn.query_row(
            "SELECT current_epoch FROM node_meta WHERE id = 1",
            [],
            |r| r.get(0),
        )?;
        Ok(epoch as u64)
    }

    pub fn set_current_epoch(&self, epoch: u64) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE node_meta SET current_epoch = ?1 WHERE id = 1",
            params![epoch as i64],
        )?;
        Ok(())
    }

    pub fn next_local_seq(&self) -> Result<u64, CoreError> {
        let seq: i64 = self.conn.query_row(
            "UPDATE node_meta SET local_seq = local_seq + 1 WHERE id = 1 RETURNING local_seq",
            [],
            |r| r.get(0),
        )?;
        Ok(seq as u64)
    }

    /// Blind Replicas strictly refuse to store epoch decryption keys.
    pub fn store_epoch_key(&self, epoch: u64, key: &EpochKey) -> Result<(), CoreError> {
        if self.role == PeerRole::BlindReplica {
            return Err(CoreError::BlindReplicaReadOnly);
        }
        self.conn.execute(
            "INSERT OR IGNORE INTO epochs (epoch, epoch_key) VALUES (?1, ?2)",
            params![epoch as i64, key.as_bytes().as_slice()],
        )?;
        Ok(())
    }

    pub fn load_epoch_key(&self, epoch: u64) -> Result<EpochKey, CoreError> {
        if self.role == PeerRole::BlindReplica {
            return Err(CoreError::BlindReplicaReadOnly);
        }
        let raw: Option<Vec<u8>> = self
            .conn
            .query_row(
                "SELECT epoch_key FROM epochs WHERE epoch = ?1",
                params![epoch as i64],
                |r| r.get(0),
            )
            .optional()?;
        let bytes = raw.ok_or(CoreError::MissingEpochKey(epoch))?;
        let arr: [u8; 32] = bytes
            .try_into()
            .map_err(|_| CoreError::MissingEpochKey(epoch))?;
        Ok(EpochKey::from_bytes(arr))
    }

    pub fn load_all_epoch_keys(&self) -> Result<Vec<(u64, EpochKey)>, CoreError> {
        if self.role == PeerRole::BlindReplica {
            return Ok(Vec::new());
        }
        let mut stmt = self
            .conn
            .prepare("SELECT epoch, epoch_key FROM epochs ORDER BY epoch ASC")?;
        let rows = stmt.query_map([], |row| {
            let epoch: i64 = row.get(0)?;
            let bytes: Vec<u8> = row.get(1)?;
            Ok((epoch as u64, bytes))
        })?;

        let mut out = Vec::new();
        for row in rows {
            let (epoch, bytes) = row?;
            if let Ok(arr) = <[u8; 32]>::try_from(bytes) {
                out.push((epoch, EpochKey::from_bytes(arr)));
            }
        }
        Ok(out)
    }

    pub fn upsert_peer(&self, peer: &PeerRecord) -> Result<(), CoreError> {
        let addrs_json = serde_json::to_string(&peer.addrs)
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        self.conn.execute(
            "INSERT INTO peers (
                device_id, x25519_pk, display_name, role, addrs_json, added_at_unix, revoked_at_unix
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
            ON CONFLICT(device_id) DO UPDATE SET
                x25519_pk = excluded.x25519_pk,
                display_name = excluded.display_name,
                role = excluded.role,
                addrs_json = excluded.addrs_json,
                revoked_at_unix = COALESCE(peers.revoked_at_unix, excluded.revoked_at_unix)",
            params![
                peer.device_id.as_bytes().as_slice(),
                peer.x25519_pk.as_slice(),
                peer.display_name,
                peer.role.as_str(),
                addrs_json,
                peer.added_at_unix,
                peer.revoked_at_unix,
            ],
        )?;
        Ok(())
    }

    pub fn get_peer(&self, device_id: &DeviceId) -> Result<Option<PeerRecord>, CoreError> {
        self.conn
            .query_row(
                "SELECT device_id, x25519_pk, display_name, role, addrs_json, added_at_unix, revoked_at_unix
                 FROM peers WHERE device_id = ?1",
                params![device_id.as_bytes().as_slice()],
                parse_peer_row,
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn list_peers(&self) -> Result<Vec<PeerRecord>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT device_id, x25519_pk, display_name, role, addrs_json, added_at_unix, revoked_at_unix
             FROM peers ORDER BY added_at_unix ASC",
        )?;
        let rows = stmt.query_map([], parse_peer_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn update_peer_addrs(&self, device_id: &DeviceId, addrs: &[String]) -> Result<(), CoreError> {
        let addrs_json =
            serde_json::to_string(addrs).map_err(|e| CoreError::Serialization(e.to_string()))?;
        self.conn.execute(
            "UPDATE peers SET addrs_json = ?1 WHERE device_id = ?2",
            params![addrs_json, device_id.as_bytes().as_slice()],
        )?;
        Ok(())
    }

    pub fn mark_peer_revoked(&self, device_id: &DeviceId, revoked_at_unix: i64) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE peers SET revoked_at_unix = ?1 WHERE device_id = ?2 AND revoked_at_unix IS NULL",
            params![revoked_at_unix, device_id.as_bytes().as_slice()],
        )?;
        Ok(())
    }

    pub fn has_event(&self, event_id: Uuid) -> Result<bool, CoreError> {
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM events WHERE event_id = ?1",
                params![event_id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(exists.is_some())
    }

    pub fn event_count(&self) -> Result<u64, CoreError> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM events", [], |r| r.get(0))?;
        Ok(count as u64)
    }

    pub fn insert_event(&self, event: &SignedEvent) -> Result<(), CoreError> {
        let raw = postcard::to_allocvec(event)
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        self.conn.execute(
            "INSERT INTO events (event_id, author, author_seq, timestamp_unix, raw_event_blob)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                event.event_id.to_string(),
                event.author.as_bytes().as_slice(),
                event.seq as i64,
                event.timestamp_unix,
                raw,
            ],
        )?;
        Ok(())
    }

    pub fn list_event_ids(&self) -> Result<Vec<Uuid>, CoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT event_id FROM events ORDER BY seq_order ASC")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut ids = Vec::new();
        for row in rows {
            let s = row?;
            let id = Uuid::parse_str(&s).map_err(|e| CoreError::Serialization(e.to_string()))?;
            ids.push(id);
        }
        Ok(ids)
    }

    pub fn list_all_events(&self) -> Result<Vec<SignedEvent>, CoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT raw_event_blob FROM events ORDER BY seq_order ASC")?;
        let rows = stmt.query_map([], |row| row.get::<_, Vec<u8>>(0))?;
        let mut events = Vec::new();
        for row in rows {
            let raw = row?;
            let ev: SignedEvent = postcard::from_bytes(&raw)
                .map_err(|e| CoreError::Serialization(e.to_string()))?;
            events.push(ev);
        }
        Ok(events)
    }

    pub fn insert_item(&self, row: &StoredItemRow) -> Result<(), CoreError> {
        let wrapped_dek_blob = row
            .wrapped_dek
            .as_ref()
            .map(postcard::to_allocvec)
            .transpose()
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        let enc_metadata_blob = row
            .enc_metadata
            .as_ref()
            .map(postcard::to_allocvec)
            .transpose()
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        let manifest_json = row
            .manifest
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        let retention_json = serde_json::to_string(&row.retention)
            .map_err(|e| CoreError::Serialization(e.to_string()))?;

        self.conn.execute(
            "INSERT INTO items (
                item_id, author, created_at_unix, epoch, wrapped_dek_blob, enc_metadata_blob,
                manifest_json, retention_json, expires_at_unix, max_copies, burned, deleted
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                row.item_id.to_string(),
                row.author.as_bytes().as_slice(),
                row.created_at_unix,
                row.epoch as i64,
                wrapped_dek_blob,
                enc_metadata_blob,
                manifest_json,
                retention_json,
                row.expires_at_unix,
                row.max_copies.map(|v| v as i64),
                i64::from(row.burned),
                i64::from(row.deleted),
            ],
        )?;
        Ok(())
    }

    pub fn get_item(&self, item_id: Uuid) -> Result<Option<StoredItemRow>, CoreError> {
        self.conn
            .query_row(
                "SELECT item_id, author, created_at_unix, epoch, wrapped_dek_blob, enc_metadata_blob,
                        manifest_json, retention_json, expires_at_unix, max_copies, burned, deleted
                 FROM items WHERE item_id = ?1",
                params![item_id.to_string()],
                parse_item_row,
            )
            .optional()
            .map_err(CoreError::from)
    }

    pub fn list_items(&self) -> Result<Vec<StoredItemRow>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT item_id, author, created_at_unix, epoch, wrapped_dek_blob, enc_metadata_blob,
                    manifest_json, retention_json, expires_at_unix, max_copies, burned, deleted
             FROM items ORDER BY created_at_unix DESC, rowid DESC",
        )?;
        let rows = stmt.query_map([], parse_item_row)?;
        let mut out = Vec::new();
        for r in rows {
            out.push(r?);
        }
        Ok(out)
    }

    pub fn update_item_retention(
        &self,
        item_id: Uuid,
        retention: &RetentionPolicy,
    ) -> Result<(), CoreError> {
        let retention_json = serde_json::to_string(retention)
            .map_err(|e| CoreError::Serialization(e.to_string()))?;
        self.conn.execute(
            "UPDATE items SET retention_json = ?1, expires_at_unix = ?2, max_copies = ?3
             WHERE item_id = ?4 AND burned = 0 AND deleted = 0",
            params![
                retention_json,
                retention.expires_at_unix(),
                retention.max_copies().map(|v| v as i64),
                item_id.to_string(),
            ],
        )?;
        Ok(())
    }

    pub fn insert_copy_receipt(
        &self,
        item_id: Uuid,
        receipt_event_id: Uuid,
        copier_device_id: &DeviceId,
        copied_at_unix: i64,
    ) -> Result<(), CoreError> {
        self.conn.execute(
            "INSERT OR IGNORE INTO copy_receipts (item_id, receipt_event_id, copier_device_id, copied_at_unix)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                item_id.to_string(),
                receipt_event_id.to_string(),
                copier_device_id.as_bytes().as_slice(),
                copied_at_unix,
            ],
        )?;
        Ok(())
    }

    pub fn count_copy_receipts(&self, item_id: Uuid) -> Result<u32, CoreError> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM copy_receipts WHERE item_id = ?1",
            params![item_id.to_string()],
            |r| r.get(0),
        )?;
        Ok(count as u32)
    }

    /// Irreversibly shreds an item's encrypted key, metadata, manifest, and local chunks while
    /// keeping a tombstone row so late peers cannot resurrect it.
    pub fn shred_item(&self, item_id: Uuid, is_burn: bool, is_delete: bool) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE items SET
                wrapped_dek_blob = NULL,
                enc_metadata_blob = NULL,
                manifest_json = NULL,
                burned = CASE WHEN ?2 = 1 THEN 1 ELSE burned END,
                deleted = CASE WHEN ?3 = 1 THEN 1 ELSE deleted END
             WHERE item_id = ?1",
            params![
                item_id.to_string(),
                i64::from(is_burn),
                i64::from(is_delete)
            ],
        )?;
        self.evict_local_blobs(item_id)?;
        Ok(())
    }

    /// Sweeps and shreds all unburned items whose TTL has expired at `now_unix`.
    pub fn sweep_expired(&self, now_unix: i64) -> Result<usize, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT item_id FROM items
             WHERE burned = 0 AND deleted = 0 AND expires_at_unix IS NOT NULL AND expires_at_unix <= ?1",
        )?;
        let rows = stmt.query_map(params![now_unix], |r| r.get::<_, String>(0))?;
        let mut expired_ids = Vec::new();
        for row in rows {
            let s = row?;
            if let Ok(id) = Uuid::parse_str(&s) {
                expired_ids.push(id);
            }
        }
        drop(stmt);

        let count = expired_ids.len();
        for id in expired_ids {
            self.shred_item(id, true, false)?;
        }
        Ok(count)
    }

    pub fn store_chunk(
        &self,
        item_id: Uuid,
        chunk_index: u32,
        chunk_hash: &ChunkHash,
        ciphertext: &[u8],
    ) -> Result<(), CoreError> {
        let path = self.chunk_path(chunk_hash);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        if !path.exists() {
            let tmp_path = path.with_extension("tmp");
            fs::write(&tmp_path, ciphertext)?;
            fs::rename(&tmp_path, &path)?;
        }
        self.conn.execute(
            "INSERT OR IGNORE INTO local_chunks (chunk_hash, item_id, chunk_index, ciphertext_len)
             VALUES (?1, ?2, ?3, ?4)",
            params![
                chunk_hash.to_hex(),
                item_id.to_string(),
                i64::from(chunk_index),
                ciphertext.len() as i64,
            ],
        )?;
        Ok(())
    }

    pub fn has_chunk(&self, chunk_hash: &ChunkHash) -> Result<bool, CoreError> {
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM local_chunks WHERE chunk_hash = ?1 LIMIT 1",
                params![chunk_hash.to_hex()],
                |r| r.get(0),
            )
            .optional()?;
        Ok(exists.is_some() && self.chunk_path(chunk_hash).exists())
    }

    /// Reads an encrypted chunk for an active (non-burned, non-deleted) item.
    pub fn read_chunk(&self, item_id: Uuid, chunk_hash: &ChunkHash) -> Result<Option<Vec<u8>>, CoreError> {
        let item = self.get_item(item_id)?;
        match item {
            Some(row) if !row.burned && !row.deleted => {}
            _ => return Ok(None),
        }
        let exists: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM local_chunks WHERE chunk_hash = ?1 AND item_id = ?2",
                params![chunk_hash.to_hex(), item_id.to_string()],
                |r| r.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Ok(None);
        }
        let path = self.chunk_path(chunk_hash);
        if !path.exists() {
            return Ok(None);
        }
        Ok(Some(fs::read(path)?))
    }

    /// Removes local cached chunk files for `item_id` without deleting the item from the mesh.
    pub fn evict_local_blobs(&self, item_id: Uuid) -> Result<(), CoreError> {
        let mut stmt = self
            .conn
            .prepare("SELECT chunk_hash FROM local_chunks WHERE item_id = ?1")?;
        let rows = stmt.query_map(params![item_id.to_string()], |r| r.get::<_, String>(0))?;
        let mut hashes = Vec::new();
        for r in rows {
            hashes.push(r?);
        }
        drop(stmt);

        self.conn.execute(
            "DELETE FROM local_chunks WHERE item_id = ?1",
            params![item_id.to_string()],
        )?;

        for hex_hash in hashes {
            let still_referenced: Option<i64> = self
                .conn
                .query_row(
                    "SELECT 1 FROM local_chunks WHERE chunk_hash = ?1 LIMIT 1",
                    params![&hex_hash],
                    |r| r.get(0),
                )
                .optional()?;
            if still_referenced.is_none()
                && let Ok(hash) = ChunkHash::from_hex(&hex_hash)
            {
                let path = self.chunk_path(&hash);
                if path.exists() {
                    let _ = fs::remove_file(path);
                }
            }
        }
        Ok(())
    }

    pub fn item_blob_availability(&self, item: &StoredItemRow) -> Result<BlobAvailability, CoreError> {
        if item.deleted {
            return Ok(BlobAvailability::Deleted);
        }
        if item.burned {
            return Ok(BlobAvailability::Burned);
        }
        let Some(manifest) = &item.manifest else {
            return Ok(BlobAvailability::InlineOnly);
        };
        if manifest.chunks.is_empty() {
            return Ok(BlobAvailability::Complete);
        }

        let total = manifest.chunks.len();
        let present: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM local_chunks WHERE item_id = ?1",
            params![item.item_id.to_string()],
            |r| r.get(0),
        )?;
        let present = present as usize;
        if present == 0 {
            Ok(BlobAvailability::RemoteOnly)
        } else if present >= total {
            Ok(BlobAvailability::Complete)
        } else {
            Ok(BlobAvailability::Partial)
        }
    }

    pub fn missing_chunks(&self, item_id: Uuid, manifest: &BlobManifest) -> Result<Vec<ChunkHash>, CoreError> {
        let mut missing = Vec::new();
        for chunk in &manifest.chunks {
            if !self.has_chunk(&chunk.ciphertext_hash)? {
                missing.push(chunk.ciphertext_hash);
            }
        }
        // Suppress unused warning while keeping item_id check explicit if extended later.
        let _ = item_id;
        Ok(missing)
    }

    pub fn storage_stats(&self) -> Result<StorageStats, CoreError> {
        let total_items: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))?;
        let active_items: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM items WHERE burned = 0 AND deleted = 0",
            [],
            |r| r.get(0),
        )?;
        let local_chunks_count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM local_chunks", [], |r| r.get(0))?;
        let local_blob_bytes: i64 = self.conn.query_row(
            "SELECT COALESCE(SUM(ciphertext_len), 0) FROM local_chunks",
            [],
            |r| r.get(0),
        )?;
        let event_count = self.event_count()?;

        Ok(StorageStats {
            total_items: total_items as u64,
            active_items: active_items as u64,
            burned_or_deleted_items: (total_items - active_items) as u64,
            local_chunks_count: local_chunks_count as u64,
            local_blob_bytes: local_blob_bytes as u64,
            event_count,
        })
    }

    fn chunk_path(&self, hash: &ChunkHash) -> PathBuf {
        let hex = hash.to_hex();
        self.chunks_dir.join(&hex[..2]).join(format!("{hex}.chk"))
    }
}

fn init_schema(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;
         PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -8000;
         PRAGMA wal_autocheckpoint = 1000;

         CREATE TABLE IF NOT EXISTS node_meta (
             id INTEGER PRIMARY KEY CHECK (id = 1),
             vault_id BLOB NOT NULL,
             device_id BLOB NOT NULL,
             ed25519_sk BLOB NOT NULL,
             x25519_sk BLOB NOT NULL,
             role TEXT NOT NULL,
             current_epoch INTEGER NOT NULL,
             local_seq INTEGER NOT NULL,
             display_name TEXT NOT NULL
         );

         CREATE TABLE IF NOT EXISTS epochs (
             epoch INTEGER PRIMARY KEY,
             epoch_key BLOB NOT NULL
         );

         CREATE TABLE IF NOT EXISTS peers (
             device_id BLOB PRIMARY KEY,
             x25519_pk BLOB NOT NULL,
             display_name TEXT NOT NULL,
             role TEXT NOT NULL,
             addrs_json TEXT NOT NULL,
             added_at_unix INTEGER NOT NULL,
             revoked_at_unix INTEGER
         );

         CREATE TABLE IF NOT EXISTS events (
             seq_order INTEGER PRIMARY KEY AUTOINCREMENT,
             event_id TEXT NOT NULL UNIQUE,
             author BLOB NOT NULL,
             author_seq INTEGER NOT NULL,
             timestamp_unix INTEGER NOT NULL,
             raw_event_blob BLOB NOT NULL,
             UNIQUE(author, author_seq)
         );

         CREATE TABLE IF NOT EXISTS items (
             item_id TEXT PRIMARY KEY,
             author BLOB NOT NULL,
             created_at_unix INTEGER NOT NULL,
             epoch INTEGER NOT NULL,
             wrapped_dek_blob BLOB,
             enc_metadata_blob BLOB,
             manifest_json TEXT,
             retention_json TEXT NOT NULL,
             expires_at_unix INTEGER,
             max_copies INTEGER,
             burned INTEGER NOT NULL DEFAULT 0,
             deleted INTEGER NOT NULL DEFAULT 0
         );

         CREATE TABLE IF NOT EXISTS copy_receipts (
             item_id TEXT NOT NULL,
             receipt_event_id TEXT NOT NULL,
             copier_device_id BLOB NOT NULL,
             copied_at_unix INTEGER NOT NULL,
             PRIMARY KEY (item_id, receipt_event_id)
         );

         CREATE TABLE IF NOT EXISTS local_chunks (
             chunk_hash TEXT NOT NULL,
             item_id TEXT NOT NULL,
             chunk_index INTEGER NOT NULL,
             ciphertext_len INTEGER NOT NULL,
             PRIMARY KEY (chunk_hash, item_id)
         );",
    )?;
    Ok(())
}

fn parse_peer_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<PeerRecord> {
    let id_bytes: Vec<u8> = row.get(0)?;
    let x_bytes: Vec<u8> = row.get(1)?;
    let display_name: String = row.get(2)?;
    let role_str: String = row.get(3)?;
    let addrs_json: String = row.get(4)?;
    let added_at_unix: i64 = row.get(5)?;
    let revoked_at_unix: Option<i64> = row.get(6)?;

    let id_arr: [u8; 32] = id_bytes.try_into().map_err(|_| {
        rusqlite::Error::InvalidColumnType(0, "device_id".into(), rusqlite::types::Type::Blob)
    })?;
    let x_arr: [u8; 32] = x_bytes.try_into().map_err(|_| {
        rusqlite::Error::InvalidColumnType(1, "x25519_pk".into(), rusqlite::types::Type::Blob)
    })?;
    let role = PeerRole::parse(&role_str).ok_or_else(|| {
        rusqlite::Error::InvalidColumnType(3, "role".into(), rusqlite::types::Type::Text)
    })?;
    let addrs: Vec<String> = serde_json::from_str(&addrs_json).unwrap_or_default();

    Ok(PeerRecord {
        device_id: DeviceId(id_arr),
        x25519_pk: x_arr,
        display_name,
        role,
        addrs,
        added_at_unix,
        revoked_at_unix,
    })
}

fn parse_item_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<StoredItemRow> {
    let id_str: String = row.get(0)?;
    let author_bytes: Vec<u8> = row.get(1)?;
    let created_at_unix: i64 = row.get(2)?;
    let epoch: i64 = row.get(3)?;
    let wrapped_dek_blob: Option<Vec<u8>> = row.get(4)?;
    let enc_metadata_blob: Option<Vec<u8>> = row.get(5)?;
    let manifest_json: Option<String> = row.get(6)?;
    let retention_json: String = row.get(7)?;
    let expires_at_unix: Option<i64> = row.get(8)?;
    let max_copies: Option<i64> = row.get(9)?;
    let burned: i64 = row.get(10)?;
    let deleted: i64 = row.get(11)?;

    let item_id = Uuid::parse_str(&id_str).map_err(|_| {
        rusqlite::Error::InvalidColumnType(0, "item_id".into(), rusqlite::types::Type::Text)
    })?;
    let author_arr: [u8; 32] = author_bytes.try_into().map_err(|_| {
        rusqlite::Error::InvalidColumnType(1, "author".into(), rusqlite::types::Type::Blob)
    })?;

    let wrapped_dek = wrapped_dek_blob
        .map(|b| postcard::from_bytes(&b))
        .transpose()
        .map_err(|_| {
            rusqlite::Error::InvalidColumnType(
                4,
                "wrapped_dek_blob".into(),
                rusqlite::types::Type::Blob,
            )
        })?;
    let enc_metadata = enc_metadata_blob
        .map(|b| postcard::from_bytes(&b))
        .transpose()
        .map_err(|_| {
            rusqlite::Error::InvalidColumnType(
                5,
                "enc_metadata_blob".into(),
                rusqlite::types::Type::Blob,
            )
        })?;
    let manifest = manifest_json
        .map(|s| serde_json::from_str(&s))
        .transpose()
        .map_err(|_| {
            rusqlite::Error::InvalidColumnType(6, "manifest_json".into(), rusqlite::types::Type::Text)
        })?;
    let retention: RetentionPolicy = serde_json::from_str(&retention_json).map_err(|_| {
        rusqlite::Error::InvalidColumnType(7, "retention_json".into(), rusqlite::types::Type::Text)
    })?;

    Ok(StoredItemRow {
        item_id,
        author: DeviceId(author_arr),
        created_at_unix,
        epoch: epoch as u64,
        wrapped_dek,
        enc_metadata,
        manifest,
        retention,
        expires_at_unix,
        max_copies: max_copies.map(|v| v as u32),
        burned: burned != 0,
        deleted: deleted != 0,
    })
}
