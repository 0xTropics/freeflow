use freeflow_crypto::pairing::PairingRole;
use freeflow_crypto::{
    CHUNK_SIZE, ChunkHash, CryptoError, DataEncryptionKey, DeviceId, DeviceKeypair, EpochKey,
    PairingPayload, RecoveryKey, VaultId, compute_manifest_root_hash, decrypt_chunk,
    decrypt_payload, derive_sas_code, encrypt_chunk, encrypt_payload, open_epoch_key,
    recover_vault_key, seal_epoch_key, unwrap_dek, verify_domain, wrap_dek,
    wrap_vault_with_recovery_key_params,
};
use uuid::Uuid;

#[test]
fn device_identity_sign_verify_and_roundtrip() {
    let kp = DeviceKeypair::generate();
    let (ed_sk, x_sk) = kp.to_bytes();
    let kp2 = DeviceKeypair::from_bytes(ed_sk, x_sk);
    assert_eq!(kp.device_id(), kp2.device_id());
    assert_eq!(kp.x25519_public_bytes(), kp2.x25519_public_bytes());

    let hex_str = kp.device_id().to_hex();
    let parsed: DeviceId = hex_str.parse().unwrap();
    assert_eq!(parsed, kp.device_id());

    let pkcs8 = kp.ed25519_pkcs8_der().unwrap();
    assert!(!pkcs8.is_empty());

    let msg = b"hello-freeflow-event";
    let sig = kp.sign_domain(b"freeflow-v1:event:", msg);
    verify_domain(&kp.device_id(), b"freeflow-v1:event:", msg, &sig).unwrap();

    // Wrong domain fails
    assert!(matches!(
        verify_domain(&kp.device_id(), b"freeflow-v1:other:", msg, &sig),
        Err(CryptoError::InvalidSignature)
    ));

    // Tampered message fails
    assert!(matches!(
        verify_domain(&kp.device_id(), b"freeflow-v1:event:", b"tampered", &sig),
        Err(CryptoError::InvalidSignature)
    ));

    // Wrong key fails
    let other = DeviceKeypair::generate();
    assert!(matches!(
        verify_domain(&other.device_id(), b"freeflow-v1:event:", msg, &sig),
        Err(CryptoError::InvalidSignature)
    ));
}

#[test]
fn envelope_encryption_and_aad_binding() {
    let vault_id = VaultId::generate();
    let epoch = 1u64;
    let epoch_key = EpochKey::generate();
    let dek = DataEncryptionKey::generate();
    let item_id = Uuid::new_v4();

    let wrapped = wrap_dek(&epoch_key, &dek, &vault_id, epoch, item_id).unwrap();
    let unwrapped = unwrap_dek(&epoch_key, &wrapped, &vault_id, epoch, item_id).unwrap();
    assert_eq!(unwrapped.as_bytes(), dek.as_bytes());

    // Wrong epoch or item_id or vault_id rejected
    assert!(unwrap_dek(&epoch_key, &wrapped, &vault_id, epoch + 1, item_id).is_err());
    assert!(unwrap_dek(&epoch_key, &wrapped, &vault_id, epoch, Uuid::new_v4()).is_err());
    assert!(unwrap_dek(&epoch_key, &wrapped, &VaultId::generate(), epoch, item_id).is_err());

    let encrypted = encrypt_payload(&dek, b"super-secret-seed-phrase", item_id, epoch).unwrap();
    let decrypted = decrypt_payload(&dek, &encrypted, item_id, epoch).unwrap();
    assert_eq!(decrypted, b"super-secret-seed-phrase");

    // Wrong item_id or epoch fails
    assert!(decrypt_payload(&dek, &encrypted, Uuid::new_v4(), epoch).is_err());
    assert!(decrypt_payload(&dek, &encrypted, item_id, epoch + 1).is_err());

    // Tampered ciphertext fails
    let mut tampered = encrypted.clone();
    tampered.ciphertext[0] ^= 0xff;
    assert!(decrypt_payload(&dek, &tampered, item_id, epoch).is_err());
}

#[test]
fn epoch_key_seal_and_open_x25519() {
    let recipient = DeviceKeypair::generate();
    let wrong_recipient = DeviceKeypair::generate();
    let vault_id = VaultId::generate();
    let epoch = 42u64;
    let epoch_key = EpochKey::generate();

    let sealed =
        seal_epoch_key(&recipient.x25519_public_bytes(), &epoch_key, &vault_id, epoch).unwrap();
    let opened = open_epoch_key(recipient.x25519_secret(), &sealed, &vault_id, epoch).unwrap();
    assert_eq!(opened.as_bytes(), epoch_key.as_bytes());

    // Wrong recipient fails
    assert!(open_epoch_key(wrong_recipient.x25519_secret(), &sealed, &vault_id, epoch).is_err());
    // Wrong epoch fails
    assert!(open_epoch_key(recipient.x25519_secret(), &sealed, &vault_id, epoch + 1).is_err());
    // Wrong vault fails
    assert!(open_epoch_key(recipient.x25519_secret(), &sealed, &VaultId::generate(), epoch).is_err());
}

#[test]
fn chunk_encryption_integrity_and_reordering_protection() {
    let dek = DataEncryptionKey::generate();
    let item_id = Uuid::new_v4();

    let chunk0_pt = vec![0xAA; CHUNK_SIZE];
    let chunk1_pt = vec![0xBB; 12345];

    let (desc0, ct0) = encrypt_chunk(&dek, item_id, 0, false, &chunk0_pt).unwrap();
    let (desc1, ct1) = encrypt_chunk(&dek, item_id, 1, true, &chunk1_pt).unwrap();

    let root = compute_manifest_root_hash(&[desc0.clone(), desc1.clone()]);
    assert_ne!(root, [0u8; 32]);

    // Valid decryption
    assert_eq!(
        decrypt_chunk(&dek, item_id, 0, false, &desc0.ciphertext_hash, &ct0).unwrap(),
        chunk0_pt
    );
    assert_eq!(
        decrypt_chunk(&dek, item_id, 1, true, &desc1.ciphertext_hash, &ct1).unwrap(),
        chunk1_pt
    );

    // Reordering attack: decrypt ct1 at index 0 -> fails integrity/AEAD
    assert!(decrypt_chunk(&dek, item_id, 0, false, &desc1.ciphertext_hash, &ct1).is_err());
    // Truncation flag flip: decrypt ct0 as is_final=true -> fails AEAD
    assert!(decrypt_chunk(&dek, item_id, 0, true, &desc0.ciphertext_hash, &ct0).is_err());
    // Wrong BLAKE3 hash -> ChunkIntegrityMismatch
    let wrong_hash = ChunkHash([0u8; 32]);
    assert!(matches!(
        decrypt_chunk(&dek, item_id, 0, false, &wrong_hash, &ct0),
        Err(CryptoError::ChunkIntegrityMismatch)
    ));
}

#[test]
fn recovery_key_printable_checksum_and_backup_roundtrip() {
    let rk = RecoveryKey::generate();
    let printable = rk.to_printable_string();
    let parsed = RecoveryKey::parse(&printable.to_lowercase()).unwrap();
    assert_eq!(parsed.as_bytes(), rk.as_bytes());

    // Single character typo must fail checksum
    let mut chars: Vec<char> = printable.chars().collect();
    let idx = chars.iter().position(|c| *c != '-').unwrap();
    chars[idx] = if chars[idx] == 'A' { 'B' } else { 'A' };
    let bad: String = chars.into_iter().collect();
    assert!(matches!(
        RecoveryKey::parse(&bad),
        Err(CryptoError::InvalidRecoveryKey)
    ));

    let vault_id = VaultId::generate();
    let epoch_key = EpochKey::generate();
    let backup = wrap_vault_with_recovery_key_params(&rk, &vault_id, 7, &epoch_key, 1024, 1, 1)
        .unwrap();
    let recovered = recover_vault_key(&parsed, &backup).unwrap();
    assert_eq!(recovered.as_bytes(), epoch_key.as_bytes());

    let wrong_rk = RecoveryKey::generate();
    assert!(recover_vault_key(&wrong_rk, &backup).is_err());
}

#[test]
fn pairing_payload_and_sas_determinism() {
    let host = DeviceKeypair::generate();
    let joiner = DeviceKeypair::generate();
    let vault_id = VaultId::generate();
    let token = [0x42u8; 32];

    let payload = PairingPayload {
        version: 1,
        vault_id,
        host_device_id: host.device_id(),
        host_x25519_pk: host.x25519_public_bytes(),
        host_addrs: vec!["100.64.0.10:4433".into()],
        token,
        role: PairingRole::TrustedPeer,
        expires_at_unix: 1_900_000_000,
    };

    let qr = payload.to_qr_string().unwrap();
    let decoded = PairingPayload::from_qr_string(&qr).unwrap();
    assert_eq!(decoded, payload);

    let sas1 = derive_sas_code(&vault_id, &host.device_id(), &joiner.device_id(), &token);
    let sas2 = derive_sas_code(&vault_id, &host.device_id(), &joiner.device_id(), &token);
    assert_eq!(sas1, sas2);
    assert_eq!(sas1.len(), 6);
    assert!(sas1.chars().all(|c| c.is_ascii_digit()));
}
