use freeflow_crypto::{DeviceId, open_epoch_key, verify_domain};
use uuid::Uuid;

use crate::error::CoreError;
use crate::model::{EventPayload, PeerRecord, PeerRole, SignedEvent};
use crate::storage::{Storage, StoredItemRow};

pub(crate) const EVENT_SIGNATURE_DOMAIN: &[u8] = b"freeflow-v1:event:";

#[derive(Debug, Default)]
pub(crate) struct ApplyOutcome {
    pub revoked_peer: Option<DeviceId>,
    pub new_item_id: Option<Uuid>,
}

/// Verifies cryptographic signature, peer authorization, and Blind Replica boundaries,
/// then applies `event` deterministically into `storage`.
pub(crate) fn apply_event(
    storage: &Storage,
    event: &SignedEvent,
    now_unix: i64,
) -> Result<ApplyOutcome, CoreError> {
    if storage.has_event(event.event_id)? {
        return Ok(ApplyOutcome::default());
    }

    if event.vault_id != storage.vault_id() {
        return Err(CoreError::InvalidEvent(format!(
            "vault_id mismatch: expected {}, got {}",
            storage.vault_id(),
            event.vault_id
        )));
    }

    let canonical = SignedEvent::canonical_signing_bytes(
        event.vault_id,
        event.event_id,
        event.author,
        event.seq,
        event.timestamp_unix,
        &event.payload,
    )?;
    verify_domain(
        &event.author,
        EVENT_SIGNATURE_DOMAIN,
        &canonical,
        &event.signature.0,
    )?;

    // Authorization check.
    let mut outcome = ApplyOutcome {
        revoked_peer: None,
        new_item_id: None,
    };

    match &event.payload {
        EventPayload::VaultInitialized {
            admin_identity,
            admin_name,
            admin_addrs,
            ..
        } => {
            if storage.event_count()? != 0 {
                return Err(CoreError::InvalidEvent(
                    "VaultInitialized can only be the first event".into(),
                ));
            }
            if event.author != admin_identity.device_id {
                return Err(CoreError::InvalidEvent(
                    "VaultInitialized author must match admin_identity".into(),
                ));
            }
            storage.upsert_peer(&PeerRecord {
                device_id: admin_identity.device_id,
                x25519_pk: admin_identity.x25519_pk,
                display_name: admin_name.clone(),
                role: PeerRole::Trusted,
                addrs: admin_addrs.clone(),
                added_at_unix: event.timestamp_unix,
                revoked_at_unix: None,
            })?;
        }
        other => {
            let author_peer = storage
                .get_peer(&event.author)?
                .ok_or(CoreError::UnknownPeer(event.author))?;

            if author_peer.revoked_at_unix.is_some() {
                return Err(CoreError::PeerRevoked(event.author));
            }

            // CRITICAL SECURITY INVARIANT:
            // A Blind Replica holds no vault keys and may ONLY announce its own network addresses.
            if author_peer.role == PeerRole::BlindReplica
                && !matches!(other, EventPayload::PeerAddressAnnounced { .. })
            {
                return Err(CoreError::BlindReplicaReadOnly);
            }

            match other {
                EventPayload::VaultInitialized { .. } => unreachable!(),
                EventPayload::PeerAdded {
                    peer,
                    display_name,
                    role,
                    addrs,
                    epoch,
                    sealed_epoch_key,
                } => {
                    match role {
                        PeerRole::BlindReplica => {
                            if sealed_epoch_key.is_some() {
                                return Err(CoreError::InvalidEvent(
                                    "BlindReplica PeerAdded must never include an epoch key".into(),
                                ));
                            }
                        }
                        PeerRole::Trusted => {
                            if sealed_epoch_key.is_none() {
                                return Err(CoreError::InvalidEvent(
                                    "Trusted PeerAdded must include a sealed epoch key".into(),
                                ));
                            }
                        }
                    }

                    storage.upsert_peer(&PeerRecord {
                        device_id: peer.device_id,
                        x25519_pk: peer.x25519_pk,
                        display_name: display_name.clone(),
                        role: *role,
                        addrs: addrs.clone(),
                        added_at_unix: event.timestamp_unix,
                        revoked_at_unix: None,
                    })?;

                    if peer.device_id == storage.device_id()
                        && storage.role() == PeerRole::Trusted
                        && let Some(sealed) = sealed_epoch_key
                    {
                        let epoch_key = open_epoch_key(
                            storage.keypair().x25519_secret(),
                            sealed,
                            &storage.vault_id(),
                            *epoch,
                        )?;
                        storage.store_epoch_key(*epoch, &epoch_key)?;
                        if *epoch > storage.current_epoch()? {
                            storage.set_current_epoch(*epoch)?;
                        }
                    }
                }
                EventPayload::PeerRevoked {
                    target_device_id,
                    new_epoch,
                    sealed_new_epoch_keys,
                } => {
                    let target = storage
                        .get_peer(target_device_id)?
                        .ok_or(CoreError::UnknownPeer(*target_device_id))?;
                    if target.revoked_at_unix.is_some() {
                        return Err(CoreError::PeerRevoked(*target_device_id));
                    }
                    let cur_epoch = storage.current_epoch()?;
                    if *new_epoch <= cur_epoch {
                        return Err(CoreError::InvalidEvent(format!(
                            "revocation epoch {new_epoch} must exceed current epoch {cur_epoch}"
                        )));
                    }

                    storage.mark_peer_revoked(target_device_id, event.timestamp_unix)?;
                    storage.set_current_epoch(*new_epoch)?;

                    if storage.role() == PeerRole::Trusted
                        && storage.device_id() != *target_device_id
                        && let Some((_, sealed)) = sealed_new_epoch_keys
                            .iter()
                            .find(|(id, _)| *id == storage.device_id())
                    {
                        let new_key = open_epoch_key(
                            storage.keypair().x25519_secret(),
                            sealed,
                            &storage.vault_id(),
                            *new_epoch,
                        )?;
                        storage.store_epoch_key(*new_epoch, &new_key)?;
                    }

                    outcome.revoked_peer = Some(*target_device_id);
                }
                EventPayload::PeerAddressAnnounced { addrs } => {
                    storage.update_peer_addrs(&event.author, addrs)?;
                }
                EventPayload::ItemCreated {
                    item_id,
                    epoch,
                    wrapped_dek,
                    enc_metadata,
                    manifest,
                    retention,
                } => {
                    if storage.get_item(*item_id)?.is_none() {
                        let expires_at_unix = retention.expires_at_unix();
                        let max_copies = retention.max_copies();
                        let already_expired = expires_at_unix.is_some_and(|exp| exp <= now_unix);

                        storage.insert_item(&StoredItemRow {
                            item_id: *item_id,
                            author: event.author,
                            created_at_unix: event.timestamp_unix,
                            epoch: *epoch,
                            wrapped_dek: if already_expired {
                                None
                            } else {
                                Some(wrapped_dek.clone())
                            },
                            enc_metadata: if already_expired {
                                None
                            } else {
                                Some(enc_metadata.clone())
                            },
                            manifest: if already_expired {
                                None
                            } else {
                                manifest.clone()
                            },
                            retention: retention.clone(),
                            expires_at_unix,
                            max_copies,
                            burned: already_expired,
                            deleted: false,
                        })?;

                        if !already_expired {
                            outcome.new_item_id = Some(*item_id);
                        }
                    }
                }
                EventPayload::CopyRecorded { item_id } => {
                    storage.insert_copy_receipt(
                        *item_id,
                        event.event_id,
                        &event.author,
                        event.timestamp_unix,
                    )?;
                    if let Some(item) = storage.get_item(*item_id)?
                        && !item.burned
                        && !item.deleted
                        && let Some(max_copies) = item.max_copies
                    {
                        let count = storage.count_copy_receipts(*item_id)?;
                        if count >= max_copies {
                            storage.shred_item(*item_id, true, false)?;
                        }
                    }
                }
                EventPayload::ItemDeleted { item_id } => {
                    if storage.get_item(*item_id)?.is_some() {
                        storage.shred_item(*item_id, false, true)?;
                    }
                }
                EventPayload::ItemRetentionUpdated { item_id, retention } => {
                    if let Some(item) = storage.get_item(*item_id)?
                        && !item.burned
                        && !item.deleted
                    {
                        storage.update_item_retention(*item_id, retention)?;
                        let expired = retention
                            .expires_at_unix()
                            .is_some_and(|exp| exp <= now_unix);
                        let count = storage.count_copy_receipts(*item_id)?;
                        let copies_exceeded =
                            retention.max_copies().is_some_and(|max| count >= max);
                        if expired || copies_exceeded {
                            storage.shred_item(*item_id, true, false)?;
                        }
                    }
                }
            }
        }
    }

    storage.insert_event(event)?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{EventSignature, RetentionPolicy};
    use freeflow_crypto::{
        DataEncryptionKey, DeviceKeypair, EpochKey, VaultId, encrypt_payload,
        wrap_dek, wrap_vault_with_recovery_key_params, RecoveryKey,
    };
    use tempfile::tempdir;

    #[test]
    fn blind_replica_cannot_inject_forged_events_and_tampered_sigs_fail() {
        let dir = tempdir().unwrap();
        let vault_id = VaultId::generate();
        let admin_kp = DeviceKeypair::generate();
        let blind_kp = DeviceKeypair::generate();
        let epoch_key = EpochKey::generate();
        let rk = RecoveryKey::generate();
        let backup =
            wrap_vault_with_recovery_key_params(&rk, &vault_id, 1, &epoch_key, 1024, 1, 1)
                .unwrap();

        let storage = Storage::init_new(
            dir.path(),
            vault_id,
            admin_kp,
            PeerRole::Trusted,
            "Admin".into(),
            1,
        )
        .unwrap();
        storage.store_epoch_key(1, &epoch_key).unwrap();

        // Initialize vault
        let init_payload = EventPayload::VaultInitialized {
            admin_identity: storage.keypair().public_identity(),
            admin_name: "Admin".into(),
            admin_addrs: vec!["127.0.0.1:4000".into()],
            recovery_backup: backup,
        };
        let init_id = Uuid::new_v4();
        let init_bytes = SignedEvent::canonical_signing_bytes(
            vault_id,
            init_id,
            storage.device_id(),
            1,
            100,
            &init_payload,
        )
        .unwrap();
        let init_ev = SignedEvent {
            vault_id,
            event_id: init_id,
            author: storage.device_id(),
            seq: 1,
            timestamp_unix: 100,
            payload: init_payload,
            signature: EventSignature(
                storage
                    .keypair()
                    .sign_domain(EVENT_SIGNATURE_DOMAIN, &init_bytes),
            ),
        };
        apply_event(&storage, &init_ev, 100).unwrap();

        // Add Blind Replica (no sealed epoch key)
        let add_payload = EventPayload::PeerAdded {
            peer: blind_kp.public_identity(),
            display_name: "MacMini".into(),
            role: PeerRole::BlindReplica,
            addrs: vec!["127.0.0.1:4001".into()],
            epoch: 1,
            sealed_epoch_key: None,
        };
        let add_id = Uuid::new_v4();
        let add_bytes = SignedEvent::canonical_signing_bytes(
            vault_id,
            add_id,
            storage.device_id(),
            2,
            101,
            &add_payload,
        )
        .unwrap();
        let add_ev = SignedEvent {
            vault_id,
            event_id: add_id,
            author: storage.device_id(),
            seq: 2,
            timestamp_unix: 101,
            payload: add_payload,
            signature: EventSignature(
                storage
                    .keypair()
                    .sign_domain(EVENT_SIGNATURE_DOMAIN, &add_bytes),
            ),
        };
        apply_event(&storage, &add_ev, 101).unwrap();

        // 1. Blind Replica CAN announce its own address
        let addr_payload = EventPayload::PeerAddressAnnounced {
            addrs: vec!["127.0.0.1:4002".into()],
        };
        let addr_id = Uuid::new_v4();
        let addr_bytes = SignedEvent::canonical_signing_bytes(
            vault_id,
            addr_id,
            blind_kp.device_id(),
            1,
            102,
            &addr_payload,
        )
        .unwrap();
        let addr_ev = SignedEvent {
            vault_id,
            event_id: addr_id,
            author: blind_kp.device_id(),
            seq: 1,
            timestamp_unix: 102,
            payload: addr_payload,
            signature: EventSignature(blind_kp.sign_domain(EVENT_SIGNATURE_DOMAIN, &addr_bytes)),
        };
        apply_event(&storage, &addr_ev, 102).unwrap();

        // 2. Blind Replica CANNOT forge an ItemCreated event
        let item_id = Uuid::new_v4();
        let dek = DataEncryptionKey::generate();
        let forged_payload = EventPayload::ItemCreated {
            item_id,
            epoch: 1,
            wrapped_dek: wrap_dek(&epoch_key, &dek, &vault_id, 1, item_id).unwrap(),
            enc_metadata: encrypt_payload(&dek, b"fake", item_id, 1).unwrap(),
            manifest: None,
            retention: RetentionPolicy::keep_forever(),
        };
        let forged_id = Uuid::new_v4();
        let forged_bytes = SignedEvent::canonical_signing_bytes(
            vault_id,
            forged_id,
            blind_kp.device_id(),
            2,
            103,
            &forged_payload,
        )
        .unwrap();
        let forged_ev = SignedEvent {
            vault_id,
            event_id: forged_id,
            author: blind_kp.device_id(),
            seq: 2,
            timestamp_unix: 103,
            payload: forged_payload,
            signature: EventSignature(blind_kp.sign_domain(EVENT_SIGNATURE_DOMAIN, &forged_bytes)),
        };
        assert!(matches!(
            apply_event(&storage, &forged_ev, 103),
            Err(CoreError::BlindReplicaReadOnly)
        ));

        // 3. Blind Replica CANNOT forge PeerRevoked
        let revoke_payload = EventPayload::PeerRevoked {
            target_device_id: storage.device_id(),
            new_epoch: 2,
            sealed_new_epoch_keys: vec![],
        };
        let rev_id = Uuid::new_v4();
        let rev_bytes = SignedEvent::canonical_signing_bytes(
            vault_id,
            rev_id,
            blind_kp.device_id(),
            3,
            104,
            &revoke_payload,
        )
        .unwrap();
        let rev_ev = SignedEvent {
            vault_id,
            event_id: rev_id,
            author: blind_kp.device_id(),
            seq: 3,
            timestamp_unix: 104,
            payload: revoke_payload,
            signature: EventSignature(blind_kp.sign_domain(EVENT_SIGNATURE_DOMAIN, &rev_bytes)),
        };
        assert!(matches!(
            apply_event(&storage, &rev_ev, 104),
            Err(CoreError::BlindReplicaReadOnly)
        ));

        // 4. Tampered signature on trusted event is rejected
        let mut tampered = addr_ev.clone();
        tampered.event_id = Uuid::new_v4();
        tampered.signature.0[0] ^= 0xff;
        assert!(apply_event(&storage, &tampered, 105).is_err());
    }
}
