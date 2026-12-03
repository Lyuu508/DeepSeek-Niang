//! LAN-only, consent-gated pairing and TLS 1.3 incremental replication.
mod credentials;
pub mod discovery;
pub mod identity;
mod invitation;
pub mod transport;
use companion_core::{
    pairing::HostAuthority,
    replication::{Change, Peer},
    storage::Store,
};
use companion_secrets::{Secret, SecretStore};
use credentials::CredentialPacket;
pub use credentials::{PairProvider, PairProviderKind, ProviderHandoff};
use discovery::{Candidate, Discovery};
use identity::{Identity, PublicIdentity, fingerprint, hex, random, unhex, verify};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    net::{SocketAddr, TcpStream},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("INVALID_SYNC_INPUT")]
    Invalid,
    #[error("LAN_PRIVATE_IP_REQUIRED")]
    Address,
    #[error("SYNC_FRAME_LIMIT")]
    Limit,
    #[error("PEER_UNREACHABLE")]
    Offline,
    #[error("PEER_AUTHENTICATION_FAILED")]
    Authentication,
    #[error("SECURE_STORAGE_UNAVAILABLE")]
    Vault,
    #[error("CRYPTOGRAPHY_UNAVAILABLE")]
    Crypto,
    #[error("DISCOVERY_UNAVAILABLE")]
    Discovery,
    #[error("SYNC_DATA_SCHEMA_MISMATCH")]
    Schema,
    #[error("SYNC_DATA_CONFLICT")]
    Conflict,
    #[error("SYNC_DATA_REJECTED")]
    Rejected,
    #[error("SYNC_CHECKPOINT_GAP")]
    Gap,
    #[error("PAIR_KEY_TRANSFER_FAILED")]
    KeyTransfer,
    #[error("STORAGE_ERROR")]
    Storage,
    #[error("SYNC_VERSION_MISMATCH")]
    Version,
    #[error("PAIR_TOKEN_EXPIRED_OR_INVALID")]
    Pair,
    #[error("WAITING_FOR_BOTH_CONFIRMATIONS")]
    Confirmation,
    #[error("{0}")]
    Core(#[from] companion_core::Error),
}
pub type Result<T> = std::result::Result<T, Error>;
const QUICK_VERSION: u32 = 4;
const MAX_PAIR_FRAME: usize = 16 * 1024;
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invitation {
    pub version: u32,
    pub session: String,
    pub identity: PublicIdentity,
    pub token: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub addresses: Vec<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub quick: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub credentials: bool,
}
#[derive(Serialize)]
pub struct PairCode {
    pub text: String,
    pub svg: String,
    pub expires_in_seconds: u32,
    pub session: String,
    pub shares_credentials: bool,
}
struct PairWindow {
    api_key: Option<Secret>,
    api_key_unavailable: bool,
    key_handoff_used: bool,
    share_credentials: bool,
    providers: Option<Vec<PairProvider>>,
    authority: Option<HostAuthority>,
    session: String,
    token_hash: Vec<u8>,
    expires: Instant,
    attempts: u8,
    pending: Option<PublicIdentity>,
    approved: bool,
    committed: bool,
}
struct Outgoing {
    expires: Instant,
    invite: Invitation,
    address: String,
    approved: bool,
}
#[derive(Clone, Serialize)]
pub struct Pending {
    pub id: String,
    pub name: String,
    pub fingerprint: String,
    pub direction: String,
    pub approved: bool,
}
#[derive(Clone, Serialize, Default)]
pub struct Progress {
    pub state: String,
    pub error: Option<String>,
    pub transferred: usize,
    pub last_attempt_ms: Option<i64>,
}
#[derive(Serialize)]
pub struct PeerStatus {
    pub api_configuration: Option<String>,
    pub id: String,
    pub name: String,
    pub fingerprint: String,
    pub revoked: bool,
    pub address: Option<String>,
    pub last_success_ms: Option<i64>,
    pub pending: i64,
    pub progress: Progress,
}
#[derive(Serialize)]
pub struct Status {
    pub fingerprint: String,
    pub enabled: bool,
    pub device_id: String,
    pub name: String,
    pub port: u16,
    pub candidates: Vec<Candidate>,
    pub peers: Vec<PeerStatus>,
    pub pending: Vec<Pending>,
    pub conflicts: Vec<serde_json::Value>,
    pub discovery_error: Option<String>,
    pub pairing_code_active: bool,
    pub local_addresses: Vec<String>,
    pub pairing_session: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum PairRequest {
    Pair {
        session: String,
        token: String,
        identity: PublicIdentity,
        signature: String,
        tls_signature: String,
        confirm: bool,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum AuthenticatedRequest {
    ProvidersHandoff {
        session: String,
        token: String,
        id: String,
    },
    CredentialHandoff {
        session: String,
        token: String,
        id: String,
    },
    Exchange {
        #[serde(default = "legacy_schema")]
        schema: u32,
        id: String,
        cursor: i64,
        events: Vec<Change>,
    },
}
impl AuthenticatedRequest {
    fn device_id(&self) -> &str {
        match self {
            Self::ProvidersHandoff { id, .. }
            | Self::CredentialHandoff { id, .. }
            | Self::Exchange { id, .. } => id,
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum Reply {
    Providers {
        providers: Vec<PairProvider>,
    },
    Credentials {
        key: Option<CredentialPacket>,
    },
    Waiting,
    Paired {
        identity: PublicIdentity,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        authority: Option<HostAuthority>,
    },
    Batch {
        ack: i64,
        events: Vec<Change>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        authority: Option<HostAuthority>,
    },
    Failure {
        code: String,
    },
}
fn legacy_schema() -> u32 {
    4
}
fn pair_bytes(
    session: &str,
    token: &str,
    identity: &PublicIdentity,
    server: &str,
    confirm: bool,
) -> Result<Vec<u8>> {
    serde_json::to_vec(&(
        "DeepSeek-Niang/LAN/pair/v2",
        session,
        token,
        identity,
        server,
        confirm,
    ))
    .map_err(|_| Error::Invalid)
}
fn peer(identity: &PublicIdentity, address: Option<String>) -> Peer {
    Peer {
        id: identity.id.clone(),
        name: identity.name.clone(),
        certificate: identity.certificate.clone(),
        signing_key: identity.signing_key.clone(),
        revoked: false,
        address,
        last_success_ms: None,
        acknowledged_seq: 0,
    }
}
fn local_endpoints(port: u16) -> Vec<String> {
    let mut addresses = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|interface| interface.is_oper_up())
        .map(|interface| interface.ip())
        .filter(|ip| transport::private(*ip))
        .map(|ip| SocketAddr::new(ip, port).to_string())
        .collect::<Vec<_>>();
    addresses.sort();
    addresses.dedup();
    addresses.truncate(8);
    addresses
}
pub struct SyncService {
    api_vault: Mutex<Option<Arc<dyn SecretStore>>>,
    provider_handoff: Mutex<Option<Arc<dyn ProviderHandoff>>>,
    api_configuration: Mutex<BTreeMap<String, String>>,
    round: Mutex<()>,
    windows_host: AtomicBool,
    android_phone: AtomicBool,
    store: Arc<Mutex<Store>>,
    identity: Identity,
    discovery: Arc<dyn Discovery>,
    enabled: AtomicBool,
    port: u16,
    window: Mutex<Option<PairWindow>>,
    outgoing: Mutex<Option<Outgoing>>,
    progress: Mutex<BTreeMap<String, Progress>>,
    discovery_error: Mutex<Option<String>>,
    wake: AtomicBool,
}
impl SyncService {
    pub fn configure_platform(&self, windows_host: bool, android_phone: bool) {
        self.windows_host.store(windows_host, Ordering::Release);
        self.android_phone.store(android_phone, Ordering::Release);
    }
    pub fn start(
        store: Arc<Mutex<Store>>,
        vault: Arc<dyn SecretStore>,
        name: &str,
        discovery: Arc<dyn Discovery>,
    ) -> Result<Arc<Self>> {
        let id = store.lock().map_err(|_| Error::Storage)?.device_id.clone();
        if !store
            .lock()
            .map_err(|_| Error::Storage)?
            .lan_peers()?
            .is_empty()
            && !vault.has().map_err(|_| Error::Vault)?
        {
            return Err(Error::Vault);
        }
        let identity = Identity::load(&id, name, vault.as_ref())?;
        let listener = transport::bind()?;
        listener.set_nonblocking(true).map_err(|_| Error::Offline)?;
        let port = listener.local_addr().map_err(|_| Error::Offline)?.port();
        let service = Arc::new(Self {
            api_vault: Mutex::new(None),
            provider_handoff: Mutex::new(None),
            api_configuration: Mutex::new(BTreeMap::new()),
            round: Mutex::new(()),
            windows_host: AtomicBool::new(false),
            android_phone: AtomicBool::new(false),
            store,
            identity,
            discovery,
            enabled: AtomicBool::new(true),
            port,
            window: Mutex::new(None),
            outgoing: Mutex::new(None),
            progress: Mutex::new(BTreeMap::new()),
            discovery_error: Mutex::new(None),
            wake: AtomicBool::new(true),
        });
        let instance = uuid::Uuid::new_v4().to_string();
        if let Err(e) = service.discovery.start(port, &instance) {
            *service.discovery_error.lock().map_err(|_| Error::Storage)? = Some(e.to_string());
        }
        let weak = Arc::downgrade(&service);
        let active = Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            loop {
                let Some(service) = weak.upgrade() else {
                    break;
                };
                if !service.enabled.load(Ordering::Acquire) {
                    break;
                }
                match listener.accept() {
                    Ok((stream, address)) => {
                        if !transport::allowed(address.ip()) || active.load(Ordering::Acquire) >= 8
                        {
                            continue;
                        }
                        let active = active.clone();
                        active.fetch_add(1, Ordering::AcqRel);
                        std::thread::spawn(move || {
                            let _ = service.incoming(stream);
                            active.fetch_sub(1, Ordering::AcqRel);
                        });
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(100))
                    }
                    Err(_) => break,
                }
            }
        });
        let weak = Arc::downgrade(&service);
        std::thread::spawn(move || {
            let mut delay = 1u64;
            let mut next = Instant::now();
            loop {
                let Some(service) = weak.upgrade() else {
                    break;
                };
                if !service.enabled.load(Ordering::Acquire) {
                    break;
                }
                if service.wake.swap(false, Ordering::AcqRel) || Instant::now() >= next {
                    let outcome = service.tick();
                    delay = if outcome.is_ok() {
                        2
                    } else {
                        (delay * 2).min(30)
                    };
                    let jitter = ring::rand::SystemRandom::new();
                    let mut b = [0];
                    let _ = ring::rand::SecureRandom::fill(&jitter, &mut b);
                    next =
                        Instant::now() + Duration::from_millis(delay * 1000 + u64::from(b[0]) * 3);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        Ok(service)
    }
    pub fn stop(&self) {
        self.enabled.store(false, Ordering::Release);
        self.discovery.stop();
        if let Ok(mut w) = self.window.lock() {
            *w = None;
        }
        if let Ok(mut o) = self.outgoing.lock() {
            *o = None;
        }
    }
    pub fn wake(&self) {
        self.wake.store(true, Ordering::Release);
    }
    pub fn status(&self) -> Result<Status> {
        let window = self.window.lock().map_err(|_| Error::Storage)?;
        let outgoing = self.outgoing.lock().map_err(|_| Error::Storage)?;
        let store = self.store.lock().map_err(|_| Error::Storage)?;
        let progresses = self.progress.lock().map_err(|_| Error::Storage)?;
        let peers = store
            .lan_peers()?
            .into_iter()
            .map(|p| {
                Ok(PeerStatus {
                    api_configuration: self
                        .api_configuration
                        .lock()
                        .map_err(|_| Error::Storage)?
                        .get(&p.id)
                        .cloned(),
                    id: p.id.clone(),
                    name: p.name.clone(),
                    fingerprint: fingerprint(&p.certificate)?,
                    revoked: p.revoked,
                    address: p.address.clone(),
                    last_success_ms: p.last_success_ms,
                    pending: store.lan_pending(&p)?,
                    progress: progresses.get(&p.id).cloned().unwrap_or(Progress {
                        state: "waiting_reconnect".into(),
                        ..Default::default()
                    }),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let mut pending = Vec::new();
        if let Some(w) = window
            .as_ref()
            .filter(|w| Instant::now() < w.expires && !w.committed)
            && let Some(p) = &w.pending
        {
            pending.push(Pending {
                id: p.id.clone(),
                name: p.name.clone(),
                fingerprint: fingerprint(&p.certificate)?,
                direction: "incoming".into(),
                approved: w.approved,
            });
        }
        if let Some(o) = outgoing.as_ref() {
            let p = &o.invite.identity;
            pending.push(Pending {
                id: p.id.clone(),
                name: p.name.clone(),
                fingerprint: fingerprint(&p.certificate)?,
                direction: "outgoing".into(),
                approved: o.approved,
            });
        }
        Ok(Status {
            fingerprint: fingerprint(&self.identity.public.certificate)?,
            enabled: self.enabled.load(Ordering::Acquire),
            device_id: self.identity.public.id.clone(),
            name: self.identity.public.name.clone(),
            port: self.port,
            candidates: self.discovery.candidates(),
            peers,
            pending,
            conflicts: store.lan_conflicts()?,
            discovery_error: self.discovery.error().or(self
                .discovery_error
                .lock()
                .map_err(|_| Error::Storage)?
                .clone()),
            pairing_code_active: window
                .as_ref()
                .is_some_and(|w| w.expires > Instant::now() && !w.committed),
            local_addresses: local_endpoints(self.port),
            pairing_session: window.as_ref().map(|w| w.session.clone()),
        })
    }
    pub fn invite(&self) -> Result<PairCode> {
        self.make_invite(Vec::new(), false, false)
    }
    /// The desktop user explicitly authorizes one scanner for two minutes by
    /// opening this QR. The phone consents by scanning it. Both private-key
    /// proofs, token validation and TLS pinning remain mandatory.
    pub fn invite_quick(&self, share_credentials: bool) -> Result<PairCode> {
        self.make_invite(local_endpoints(self.port), true, share_credentials)
    }
    fn make_invite(
        &self,
        mut addresses: Vec<String>,
        quick: bool,
        share_credentials: bool,
    ) -> Result<PairCode> {
        addresses.sort();
        addresses.dedup();
        addresses.truncate(8);
        if quick && addresses.is_empty() {
            return Err(Error::Address);
        }
        let invite = Invitation {
            version: if quick { QUICK_VERSION } else { 2 },
            session: uuid::Uuid::new_v4().to_string(),
            identity: self.identity.public.clone(),
            token: random()?,
            addresses,
            quick,
            credentials: share_credentials,
        };
        let text = if quick {
            invitation::encode(&invite)?
        } else {
            serde_json::to_string(&invite).map_err(|_| Error::Invalid)?
        };
        let code = qrcode::QrCode::new(text.as_bytes()).map_err(|_| Error::Invalid)?;
        let width = code.width() + 8;
        let mut svg = format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" shape-rendering=\"crispEdges\" viewBox=\"0 0 {width} {width}\"><path fill=\"white\" d=\"M0 0h{width}v{width}H0z\"/><path fill=\"black\" d=\""
        );
        for y in 0..code.width() {
            for x in 0..code.width() {
                if code[(x, y)] == qrcode::Color::Dark {
                    svg.push_str(&format!("M{} {}h1v1h-1z", x + 4, y + 4));
                }
            }
        }
        svg.push_str("\"/></svg>");
        let snapshot = if share_credentials {
            self.api_key_snapshot()
        } else {
            Ok(None)
        };
        let api_key_unavailable = snapshot.is_err();
        let providers = if share_credentials {
            self.provider_snapshot().ok()
        } else {
            None
        };
        *self.window.lock().map_err(|_| Error::Storage)? = Some(PairWindow {
            api_key: snapshot.unwrap_or(None),
            api_key_unavailable,
            key_handoff_used: false,
            share_credentials,
            providers,
            authority: if quick {
                Some(
                    self.store
                        .lock()
                        .map_err(|_| Error::Storage)?
                        .local_host_authority()?,
                )
            } else {
                None
            },
            session: invite.session.clone(),
            token_hash: {
                use sha2::Digest;
                sha2::Sha256::digest(unhex(&invite.token)?).to_vec()
            },
            expires: Instant::now() + Duration::from_secs(120),
            attempts: 0,
            pending: None,
            approved: quick,
            committed: false,
        });
        Ok(PairCode {
            text,
            svg,
            expires_in_seconds: 120,
            session: invite.session,
            shares_credentials: share_credentials,
        })
    }
    pub fn cancel_pair(&self) {
        if let Ok(mut w) = self.window.lock() {
            *w = None;
        }
        if let Ok(mut o) = self.outgoing.lock() {
            *o = None;
        }
    }
    pub fn request_pair(&self, text: &str, endpoint: &str) -> Result<()> {
        if text.len() > 8192 {
            return Err(Error::Limit);
        }
        transport::address(endpoint)?;
        let invite: Invitation = serde_json::from_str(text).map_err(|_| Error::Invalid)?;
        invite.identity.validate()?;
        if invite.version != 2
            || invite.identity.id == self.identity.public.id
            || unhex(&invite.token)?.len() != 32
        {
            return Err(Error::Invalid);
        }
        let proof = pair_bytes(
            &invite.session,
            &invite.token,
            &self.identity.public,
            &invite.identity.certificate,
            false,
        )?;
        let signature = self.identity.sign(&proof);
        let tls_signature = self.identity.sign_tls(&proof)?;
        let reply: Reply = transport::request(
            &self.identity,
            endpoint,
            &invite.identity.certificate,
            false,
            &PairRequest::Pair {
                session: invite.session.clone(),
                token: invite.token.clone(),
                identity: self.identity.public.clone(),
                signature,
                tls_signature,
                confirm: false,
            },
        )?;
        if !matches!(reply, Reply::Waiting) {
            return Err(Error::Pair);
        }
        *self.outgoing.lock().map_err(|_| Error::Storage)? = Some(Outgoing {
            expires: Instant::now() + Duration::from_secs(120),
            invite,
            address: endpoint.into(),
            approved: false,
        });
        Ok(())
    }
    /// Address candidates come only from the locally scanned invitation, never
    /// from a subnet scan. No data is trusted before a pinned TLS handshake.
    pub fn pair_scanned(&self, text: &str) -> Result<()> {
        self.bind_scanned(text, true)
    }

    pub fn pair_scanned_and_schedule_sync(&self, text: &str) -> Result<()> {
        self.bind_scanned(text, false)
    }

    fn bind_scanned(&self, text: &str, sync_first_batch: bool) -> Result<()> {
        let _round = self.round.lock().map_err(|_| Error::Storage)?;
        let invite = invitation::decode(text)?;
        invite.identity.validate()?;
        if invite.version != QUICK_VERSION {
            return Err(Error::Version);
        }
        if !invite.quick
            || invite.identity.id == self.identity.public.id
            || unhex(&invite.token)?.len() != 32
            || invite.addresses.is_empty()
            || invite.addresses.len() > 8
        {
            return Err(Error::Invalid);
        }
        // Validate the complete list first: a malicious QR cannot mix private
        // endpoints with a public address or DNS destination.
        for endpoint in &invite.addresses {
            transport::address(endpoint)?;
        }
        let proof = pair_bytes(
            &invite.session,
            &invite.token,
            &self.identity.public,
            &invite.identity.certificate,
            true,
        )?;
        let request = PairRequest::Pair {
            session: invite.session.clone(),
            token: invite.token.clone(),
            identity: self.identity.public.clone(),
            signature: self.identity.sign(&proof),
            tls_signature: self.identity.sign_tls(&proof)?,
            confirm: true,
        };
        let networks = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter(|interface| interface.is_oper_up())
            .filter_map(|interface| match interface.addr {
                if_addrs::IfAddr::V4(address)
                    if transport::private(std::net::IpAddr::V4(address.ip)) =>
                {
                    Some((u32::from(address.ip), u32::from(address.netmask)))
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        let mut endpoints = invite.addresses.clone();
        endpoints.sort_by_key(|endpoint| {
            let target = transport::address(endpoint)
                .ok()
                .and_then(|address| match address.ip() {
                    std::net::IpAddr::V4(ip) => Some(u32::from(ip)),
                    _ => None,
                });
            std::cmp::Reverse(
                networks
                    .iter()
                    .filter(|(local, mask)| {
                        target.is_some_and(|target| target & mask == local & mask)
                    })
                    .map(|(_, mask)| mask.count_ones())
                    .max()
                    .unwrap_or(0),
            )
        });
        let mut last = Error::Offline;
        for endpoint in &endpoints {
            let reply: Result<Reply> = transport::request(
                &self.identity,
                endpoint,
                &invite.identity.certificate,
                false,
                &request,
            );
            match reply {
                Ok(Reply::Paired {
                    identity,
                    authority,
                }) => {
                    if identity != invite.identity {
                        return Err(Error::Authentication);
                    }
                    let authority = authority.ok_or(Error::Invalid)?;
                    if authority.device_id != identity.id {
                        return Err(Error::Authentication);
                    }
                    let mut store = self.store.lock().map_err(|_| Error::Storage)?;
                    store
                        .bind_scanned_host(&peer(&identity, Some(endpoint.clone())), &authority)?;
                    drop(store);
                    self.set_progress(&identity.id, "syncing", None, 0);
                    // Copy only during this explicit scan, over a second mTLS
                    // connection. Do not wait for a potentially long backfill.
                    let credential_result = if invite.credentials {
                        let result = self.receive_api_configuration(&invite, endpoint);
                        self.receive_pair_providers(&invite, endpoint);
                        result
                    } else {
                        Ok(())
                    };
                    let paired = peer(&identity, Some(endpoint.clone()));
                    if sync_first_batch && let Err(error) = self.exchange(&paired, endpoint) {
                        self.set_progress(
                            &identity.id,
                            "waiting_reconnect",
                            Some(error.code().into()),
                            0,
                        );
                        self.wake();
                        return Err(error);
                    }
                    self.wake();
                    credential_result?;
                    return Ok(());
                }
                Ok(Reply::Waiting) => return Err(Error::Confirmation),
                Ok(_) => return Err(Error::Pair),
                Err(error) => last = error,
            }
        }
        Err(last)
    }
    pub fn confirm(&self, id: &str) -> Result<()> {
        if let Some(w) = self.window.lock().map_err(|_| Error::Storage)?.as_mut()
            && w.expires > Instant::now()
            && w.pending.as_ref().is_some_and(|p| p.id == id)
        {
            w.approved = true;
        }
        if let Some(o) = self.outgoing.lock().map_err(|_| Error::Storage)?.as_mut()
            && o.invite.identity.id == id
        {
            o.approved = true;
        }
        self.wake();
        Ok(())
    }
    pub fn revoke(&self, id: &str) -> Result<()> {
        let mut window = self.window.lock().map_err(|_| Error::Storage)?;
        self.store
            .lock()
            .map_err(|_| Error::Storage)?
            .lan_revoke(id)?;
        if window
            .as_ref()
            .and_then(|w| w.pending.as_ref())
            .is_some_and(|p| p.id == id)
        {
            *window = None;
        }
        self.set_progress(id, "revoked", None, 0);
        Ok(())
    }
    pub fn reconnect(&self, id: &str, endpoint: &str) -> Result<()> {
        transport::address(endpoint)?;
        self.store
            .lock()
            .map_err(|_| Error::Storage)?
            .lan_address(id, endpoint)?;
        self.wake();
        Ok(())
    }
    fn set_progress(&self, id: &str, state: &str, error: Option<String>, transferred: usize) {
        if let Ok(mut p) = self.progress.lock() {
            p.insert(
                id.into(),
                Progress {
                    state: state.into(),
                    error,
                    transferred,
                    last_attempt_ms: Some(companion_core::chat::now_ms()),
                },
            );
        }
    }
    fn capture(&self) -> Result<()> {
        for _ in 0..64 {
            let mut store = self.store.lock().map_err(|_| Error::Storage)?;
            store.lan_capture(|bytes| Ok(self.identity.sign(bytes)))?;
            if store.lan_outbox_count()? == 0 {
                return Ok(());
            }
        }
        Err(Error::Limit)
    }
    fn import(store: &mut Store, p: &Peer, events: &[Change]) -> Result<usize> {
        for e in events {
            if e.origin != p.id {
                return Err(Error::Authentication);
            }
            verify(&p.signing_key, &e.signing_bytes()?, &e.signature)?;
        }
        Ok(store.lan_import(&p.id, events)?)
    }
    fn authorize(&self, store: &Store, id: &str, certificate: &str) -> Result<Peer> {
        if !self.enabled.load(Ordering::Acquire) {
            return Err(Error::Authentication);
        }
        store
            .lan_peer(id)?
            .filter(|p| !p.revoked && p.certificate == certificate)
            .ok_or(Error::Authentication)
    }
    fn incoming(&self, stream: TcpStream) -> Result<()> {
        let stream = transport::TimedStream::new(stream)?;
        let (mut tls, pairing) = transport::accept(
            stream,
            &self.identity,
            || {
                let window = self.window.lock().map_err(|_| Error::Storage)?;
                Ok(window
                    .as_ref()
                    .is_some_and(|w| !w.committed && w.expires > Instant::now() && w.attempts < 5))
            },
            || {
                Ok(self
                    .store
                    .lock()
                    .map_err(|_| Error::Storage)?
                    .lan_peers()?
                    .into_iter()
                    .filter(|p| !p.revoked)
                    .map(|p| p.certificate)
                    .collect())
            },
        )?;
        let reply = if pairing {
            let request = transport::read_bounded(&mut tls, MAX_PAIR_FRAME)?;
            self.handle_pair(request)
        } else {
            // Finish and authenticate the transport before reading a sync frame.
            tls.conn
                .complete_io(&mut tls.sock)
                .map_err(transport::io_error)?;
            let certificate = tls
                .conn
                .peer_certificates()
                .and_then(|chain| chain.first())
                .map(|leaf| hex(leaf.as_ref()))
                .ok_or(Error::Authentication)?;
            let request: AuthenticatedRequest = transport::read(&mut tls)?;
            let id = request.device_id().to_owned();
            {
                let store = self.store.lock().map_err(|_| Error::Storage)?;
                self.authorize(&store, &id, &certificate)?;
            }
            let reply = self.handle_authenticated(request, &certificate);
            // Blocking reads use one request per connection. A peer revoked
            // while work was in flight is checked again before data is written.
            {
                let store = self.store.lock().map_err(|_| Error::Storage)?;
                self.authorize(&store, &id, &certificate)?;
            }
            if let Err(error) = &reply {
                self.set_progress(&id, "failed", Some(error.code().into()), 0);
            }
            reply
        }
        .unwrap_or_else(|error| Reply::Failure {
            code: error.code().into(),
        });
        tls.sock.start_reply();
        transport::write(&mut tls, &reply)
    }
    fn handle_pair(&self, request: PairRequest) -> Result<Reply> {
        if !self.enabled.load(Ordering::Acquire) {
            return Err(Error::Authentication);
        }
        let PairRequest::Pair {
            session,
            token,
            identity,
            signature,
            tls_signature,
            confirm,
        } = request;
        let mut lock = self.window.lock().map_err(|_| Error::Storage)?;
        let w = lock.as_mut().ok_or(Error::Pair)?;
        if w.committed || Instant::now() >= w.expires || w.attempts >= 5 {
            return Err(Error::Pair);
        }
        let matched = unhex(&token).is_ok_and(|token| {
            use sha2::Digest;
            use subtle::ConstantTimeEq;
            token.len() == 32 && bool::from(sha2::Sha256::digest(&token).ct_eq(&w.token_hash))
        });
        let proof = pair_bytes(
            &session,
            &token,
            &identity,
            &self.identity.public.certificate,
            confirm,
        )?;
        if session != w.session
            || !matched
            || identity.validate().is_err()
            || identity::verify_tls(&identity.certificate, &proof, &tls_signature).is_err()
            || verify(&identity.signing_key, &proof, &signature).is_err()
            || w.pending.as_ref().is_some_and(|p| p != &identity)
        {
            w.attempts += 1;
            return Err(Error::Pair);
        }
        w.pending = Some(identity.clone());
        if !confirm || !w.approved {
            return Ok(Reply::Waiting);
        }
        self.store
            .lock()
            .map_err(|_| Error::Storage)?
            .lan_trust(&peer(&identity, None))?;
        w.committed = true;
        Ok(Reply::Paired {
            identity: self.identity.public.clone(),
            authority: w.authority.clone(),
        })
    }
    fn handle_authenticated(
        &self,
        request: AuthenticatedRequest,
        certificate: &str,
    ) -> Result<Reply> {
        match request {
            AuthenticatedRequest::CredentialHandoff { session, token, id } => {
                self.credential_handoff(&session, &token, &id, certificate, false)
            }
            AuthenticatedRequest::ProvidersHandoff { session, token, id } => {
                self.credential_handoff(&session, &token, &id, certificate, true)
            }
            AuthenticatedRequest::Exchange {
                id,
                cursor,
                events,
                schema,
            } => {
                self.capture()?;
                let mut store = self.store.lock().map_err(|_| Error::Storage)?;
                let peer = self.authorize(&store, &id, certificate)?;
                if schema != companion_core::storage::SCHEMA_VERSION {
                    return Err(Error::Version);
                }
                let latest = store.lan_cursor(&self.identity.public.id)?;
                if !(0..=latest).contains(&cursor) {
                    return Err(Error::Invalid);
                }
                self.set_progress(&id, "authenticating", None, 0);
                let outgoing = store.lan_export(cursor)?;
                let count = Self::import(&mut store, &peer, &events)?;
                let ack = store.lan_cursor(&id)?;
                if outgoing.is_empty() && events.is_empty() {
                    store.lan_success(&id, cursor)?;
                    self.set_progress(&id, "succeeded", None, count);
                } else {
                    self.set_progress(&id, "syncing", None, count + outgoing.len());
                }
                Ok(Reply::Batch {
                    ack,
                    events: outgoing,
                    authority: if self.windows_host.load(Ordering::Acquire) {
                        Some(store.local_host_authority()?)
                    } else {
                        None
                    },
                })
            }
        }
    }
    fn tick(&self) -> Result<()> {
        let _round = self.round.lock().map_err(|_| Error::Storage)?;
        {
            let mut w = self.window.lock().map_err(|_| Error::Storage)?;
            if w.as_ref().is_some_and(|w| w.expires <= Instant::now()) {
                *w = None;
            }
        }
        {
            let mut o = self.outgoing.lock().map_err(|_| Error::Storage)?;
            if o.as_ref().is_some_and(|o| o.expires <= Instant::now()) {
                *o = None;
            }
        }
        self.capture()?;
        // No store locks are held during network I/O or user confirmation.
        let outgoing = {
            let o = self.outgoing.lock().map_err(|_| Error::Storage)?;
            o.as_ref()
                .filter(|o| o.approved)
                .map(|o| (o.invite.clone(), o.address.clone()))
        };
        if let Some((invite, address)) = outgoing {
            let proof = pair_bytes(
                &invite.session,
                &invite.token,
                &self.identity.public,
                &invite.identity.certificate,
                true,
            )?;
            let signature = self.identity.sign(&proof);
            let tls_signature = self.identity.sign_tls(&proof)?;
            let result: Result<Reply> = transport::request(
                &self.identity,
                &address,
                &invite.identity.certificate,
                false,
                &PairRequest::Pair {
                    session: invite.session,
                    token: invite.token,
                    identity: self.identity.public.clone(),
                    signature,
                    tls_signature,
                    confirm: true,
                },
            );
            if let Ok(Reply::Paired { identity, .. }) = result {
                if identity != invite.identity {
                    return Err(Error::Authentication);
                }
                self.store
                    .lock()
                    .map_err(|_| Error::Storage)?
                    .lan_trust(&peer(&identity, Some(address)))?;
                *self.outgoing.lock().map_err(|_| Error::Storage)? = None;
            }
        }
        let peers = self.store.lock().map_err(|_| Error::Storage)?.lan_peers()?;
        let candidates = self.discovery.candidates();
        let mut failure = false;
        for p in peers.into_iter().filter(|p| !p.revoked) {
            // QR-paired phones initiate outbound mTLS. The response already
            // carries changes in both directions; a Windows host must not
            // replace a successful incoming sync with a failed discovery dial.
            if self.windows_host.load(Ordering::Acquire) && p.address.is_none() {
                continue;
            }
            let mut seen = std::collections::BTreeSet::new();
            let addresses = p
                .address
                .iter()
                .cloned()
                .chain(candidates.iter().map(|c| c.address.clone()))
                .filter(|address| seen.insert(address.clone()))
                .collect::<Vec<_>>();
            let mut result = Err(Error::Offline);
            for address in addresses {
                if transport::address(&address).is_err() {
                    continue;
                }
                match self.exchange(&p, &address) {
                    Ok(()) => {
                        result = Ok(());
                        break;
                    }
                    Err(error) => {
                        let terminal = matches!(
                            error,
                            Error::Version
                                | Error::Schema
                                | Error::Conflict
                                | Error::Rejected
                                | Error::Gap
                                | Error::Core(_)
                        );
                        if !matches!(error, Error::Offline) || matches!(result, Err(Error::Offline))
                        {
                            result = Err(error);
                        }
                        if terminal {
                            break;
                        }
                    }
                }
            }
            if let Err(error) = result {
                failure = true;
                self.set_progress(&p.id, "waiting_reconnect", Some(error.code().into()), 0);
            }
        }
        if failure { Err(Error::Offline) } else { Ok(()) }
    }
    fn exchange(&self, p: &Peer, address: &str) -> Result<()> {
        self.set_progress(&p.id, "connecting", None, 0);
        let mut sent = 0;
        for _ in 0..128 {
            if !self.enabled.load(Ordering::Acquire) {
                return Err(Error::Authentication);
            }
            self.capture()?;
            let (cursor, events) = {
                let s = self.store.lock().map_err(|_| Error::Storage)?;
                let p = self.authorize(&s, &p.id, &p.certificate)?;
                (s.lan_cursor(&p.id)?, s.lan_export(p.acknowledged_seq)?)
            };
            let empty = events.is_empty();
            let length = events.len();
            let reply: Reply = transport::request(
                &self.identity,
                address,
                &p.certificate,
                true,
                &AuthenticatedRequest::Exchange {
                    schema: companion_core::storage::SCHEMA_VERSION,
                    id: self.identity.public.id.clone(),
                    cursor,
                    events,
                },
            )?;
            match reply {
                Reply::Batch {
                    ack,
                    events,
                    authority,
                } => {
                    let received = events.len();
                    let mut s = self.store.lock().map_err(|_| Error::Storage)?;
                    let current = self.authorize(&s, &p.id, &p.certificate)?;
                    if ack > s.lan_cursor(&self.identity.public.id)?
                        || ack < current.acknowledged_seq
                    {
                        return Err(Error::Invalid);
                    }
                    if self.android_phone.load(Ordering::Acquire)
                        && let Some(authority) = authority
                    {
                        if authority.device_id != p.id {
                            return Err(Error::Authentication);
                        }
                        s.bind_paired_host(&authority)?;
                    }
                    Self::import(&mut s, &current, &events)?;
                    s.lan_address(&p.id, address)?;
                    // ACK only updates retention metadata. Success requires both directions empty and committed.
                    s.lan_ack(&p.id, ack)?;
                    sent += length + received;
                    if empty && received == 0 {
                        s.lan_success(&p.id, ack)?;
                        self.set_progress(&p.id, "succeeded", None, sent);
                        return Ok(());
                    }
                    self.set_progress(&p.id, "syncing", None, sent);
                }
                Reply::Failure { code } => return Err(Error::from_remote(&code)),
                _ => return Err(Error::Invalid),
            }
        }
        Err(Error::Limit)
    }
}
#[cfg(test)]
mod tests;
