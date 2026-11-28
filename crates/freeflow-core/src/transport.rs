use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Once, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

use freeflow_crypto::{ChunkHash, DeviceId, DeviceKeypair, PairingRole, SealedEpochKey, VaultId};
use quinn::crypto::rustls::{QuicClientConfig, QuicServerConfig};
use quinn::{ClientConfig, Connection, Endpoint, RecvStream, SendStream, ServerConfig};
use rcgen::{CertificateParams, KeyPair, PKCS_ED25519};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
use rustls::server::danger::{ClientCertVerified, ClientCertVerifier};
use rustls::{DigitallySignedStruct, DistinguishedName, Error as TlsError, SignatureScheme};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use x509_parser::prelude::*;

use crate::error::CoreError;
use crate::model::SignedEvent;

const ALPN_FREEFLOW_V1: &[u8] = b"freeflow/1";
const MAX_WIRE_FRAME_BYTES: usize = 2 * 1024 * 1024; // 2 MiB (covers 1 MiB chunk + framing)

static INSTALL_RING: Once = Once::new();

pub(crate) fn ensure_crypto_provider() {
    INSTALL_RING.call_once(|| {
        let _ = rustls::crypto::ring::default_provider().install_default();
    });
}

#[derive(Debug, Clone)]
pub(crate) struct PendingPairingSession {
    pub role: PairingRole,
    pub expires_at_unix: i64,
}

#[derive(Debug, Default)]
pub(crate) struct PeerAuthRegistry {
    pub active_peers: HashSet<DeviceId>,
    pub expected_pairing_host: Option<DeviceId>,
    pub pending_pairings: HashMap<[u8; 32], PendingPairingSession>,
}

impl PeerAuthRegistry {
    pub fn is_server_allowed(&self, device_id: &DeviceId) -> bool {
        self.active_peers.contains(device_id) || self.expected_pairing_host == Some(*device_id)
    }

    pub fn is_client_allowed(&self, device_id: &DeviceId, now_unix: i64) -> bool {
        if self.active_peers.contains(device_id) {
            return true;
        }
        self.pending_pairings
            .values()
            .any(|p| p.expires_at_unix > now_unix)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum WireRequest {
    SyncEvents {
        known_event_ids: Vec<Uuid>,
    },
    PushEvents {
        events: Vec<SignedEvent>,
    },
    RequestChunk {
        item_id: Uuid,
        chunk_hash: ChunkHash,
    },
    PairingHandshake {
        token: [u8; 32],
        joiner_device_id: DeviceId,
        joiner_x25519_pk: [u8; 32],
        display_name: String,
        listen_addr: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) enum WireResponse {
    Events {
        events: Vec<SignedEvent>,
    },
    Ack,
    ChunkData {
        data: Option<Vec<u8>>,
    },
    PairingAccepted {
        vault_id: VaultId,
        current_epoch: u64,
        events: Vec<SignedEvent>,
        sealed_past_epochs: Vec<(u64, SealedEpochKey)>,
        sas_code: String,
    },
    Error(String),
}

pub(crate) async fn write_frame<T: Serialize>(
    send: &mut SendStream,
    msg: &T,
) -> Result<(), CoreError> {
    let bytes = postcard::to_allocvec(msg).map_err(|e| CoreError::Serialization(e.to_string()))?;
    if bytes.len() > MAX_WIRE_FRAME_BYTES {
        return Err(CoreError::Transport(format!(
            "wire frame too large: {} bytes",
            bytes.len()
        )));
    }
    let len_bytes = (bytes.len() as u32).to_be_bytes();
    send.write_all(&len_bytes)
        .await
        .map_err(|e| CoreError::Transport(e.to_string()))?;
    send.write_all(&bytes)
        .await
        .map_err(|e| CoreError::Transport(e.to_string()))?;
    send.finish()
        .map_err(|e| CoreError::Transport(e.to_string()))?;
    Ok(())
}

pub(crate) async fn read_frame<T: for<'de> Deserialize<'de>>(
    recv: &mut RecvStream,
) -> Result<T, CoreError> {
    let mut len_buf = [0u8; 4];
    recv.read_exact(&mut len_buf)
        .await
        .map_err(|e| CoreError::Transport(e.to_string()))?;
    let len = u32::from_be_bytes(len_buf) as usize;
    if len > MAX_WIRE_FRAME_BYTES {
        return Err(CoreError::Transport(format!(
            "incoming wire frame exceeds limit: {len} bytes"
        )));
    }
    let mut buf = vec![0u8; len];
    recv.read_exact(&mut buf)
        .await
        .map_err(|e| CoreError::Transport(e.to_string()))?;
    postcard::from_bytes(&buf).map_err(|e| CoreError::Serialization(e.to_string()))
}

pub(crate) fn build_quic_endpoint(
    bind_addr: SocketAddr,
    keypair: &DeviceKeypair,
    registry: Arc<RwLock<PeerAuthRegistry>>,
) -> Result<Endpoint, CoreError> {
    ensure_crypto_provider();

    let pkcs8_der = keypair.ed25519_pkcs8_der()?;
    let rcgen_key = KeyPair::from_pkcs8_der_and_sign_algo(
        &PrivatePkcs8KeyDer::from(pkcs8_der.as_slice()),
        &PKCS_ED25519,
    )
    .map_err(|e| CoreError::Transport(format!("rcgen keypair failed: {e}")))?;

    let mut params = CertificateParams::new(vec!["freeflow.local".to_string()])
        .map_err(|e| CoreError::Transport(format!("cert params failed: {e}")))?;
    params.distinguished_name = rcgen::DistinguishedName::new();
    let cert = params
        .self_signed(&rcgen_key)
        .map_err(|e| CoreError::Transport(format!("self-signed cert failed: {e}")))?;

    let cert_der = CertificateDer::from(cert.der().to_vec());
    let key_der = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(pkcs8_der));

    let client_verifier = Arc::new(FreeFlowPeerVerifier {
        registry: Arc::clone(&registry),
    });
    let server_verifier = Arc::new(FreeFlowPeerVerifier { registry });

    let mut rustls_server =
        rustls::ServerConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
            .with_client_cert_verifier(client_verifier)
            .with_single_cert(vec![cert_der.clone()], key_der.clone_key())
            .map_err(|e| CoreError::Transport(format!("rustls server config failed: {e}")))?;
    rustls_server.alpn_protocols = vec![ALPN_FREEFLOW_V1.to_vec()];

    let mut rustls_client =
        rustls::ClientConfig::builder_with_protocol_versions(&[&rustls::version::TLS13])
            .dangerous()
            .with_custom_certificate_verifier(server_verifier)
            .with_client_auth_cert(vec![cert_der], key_der)
            .map_err(|e| CoreError::Transport(format!("rustls client config failed: {e}")))?;
    rustls_client.alpn_protocols = vec![ALPN_FREEFLOW_V1.to_vec()];

    let quic_server = QuicServerConfig::try_from(rustls_server)
        .map_err(|e| CoreError::Transport(format!("quic server config failed: {e}")))?;
    let quic_client = QuicClientConfig::try_from(rustls_client)
        .map_err(|e| CoreError::Transport(format!("quic client config failed: {e}")))?;

    let server_config = ServerConfig::with_crypto(Arc::new(quic_server));
    let client_config = ClientConfig::new(Arc::new(quic_client));

    let mut endpoint = Endpoint::server(server_config, bind_addr)
        .map_err(|e| CoreError::Transport(format!("bind {bind_addr} failed: {e}")))?;
    endpoint.set_default_client_config(client_config);
    Ok(endpoint)
}

pub(crate) fn extract_peer_device_id(conn: &Connection) -> Result<DeviceId, CoreError> {
    let identity = conn
        .peer_identity()
        .ok_or_else(|| CoreError::Transport("missing peer TLS identity".into()))?;
    let certs = identity
        .downcast::<Vec<CertificateDer<'static>>>()
        .map_err(|_| CoreError::Transport("unexpected peer TLS identity type".into()))?;
    let end_entity = certs
        .first()
        .ok_or_else(|| CoreError::Transport("empty peer certificate chain".into()))?;
    parse_ed25519_device_id(end_entity)
        .map_err(|e| CoreError::Transport(format!("invalid peer certificate: {e:?}")))
}

fn parse_ed25519_device_id(cert_der: &CertificateDer<'_>) -> Result<DeviceId, TlsError> {
    let (_, cert) = X509Certificate::from_der(cert_der.as_ref())
        .map_err(|_| TlsError::InvalidCertificate(rustls::CertificateError::BadEncoding))?;

    let spki = cert.public_key();
    if spki.algorithm.algorithm != x509_parser::oid_registry::OID_SIG_ED25519 {
        return Err(TlsError::InvalidCertificate(
            rustls::CertificateError::BadEncoding,
        ));
    }

    let raw_pk = spki.subject_public_key.data.as_ref();
    let arr: [u8; 32] = raw_pk
        .try_into()
        .map_err(|_| TlsError::InvalidCertificate(rustls::CertificateError::BadEncoding))?;
    Ok(DeviceId(arr))
}

#[derive(Debug)]
struct FreeFlowPeerVerifier {
    registry: Arc<RwLock<PeerAuthRegistry>>,
}

impl ServerCertVerifier for FreeFlowPeerVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        let peer_id = parse_ed25519_device_id(end_entity)?;
        let guard = self
            .registry
            .read()
            .map_err(|_| TlsError::General("registry lock poisoned".into()))?;
        if guard.is_server_allowed(&peer_id) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(TlsError::InvalidCertificate(
                rustls::CertificateError::UnknownIssuer,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Err(TlsError::PeerIncompatible(
            rustls::PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}

impl ClientCertVerifier for FreeFlowPeerVerifier {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, TlsError> {
        let peer_id = parse_ed25519_device_id(end_entity)?;
        let now_unix = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let guard = self
            .registry
            .read()
            .map_err(|_| TlsError::General("registry lock poisoned".into()))?;
        if guard.is_client_allowed(&peer_id, now_unix) {
            Ok(ClientCertVerified::assertion())
        } else {
            Err(TlsError::InvalidCertificate(
                rustls::CertificateError::UnknownIssuer,
            ))
        }
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Err(TlsError::PeerIncompatible(
            rustls::PeerIncompatible::Tls12NotOffered,
        ))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ED25519]
    }
}
