use crate::{
    Error, Result,
    identity::{Identity, unhex},
};
use rustls::{
    ClientConfig, RootCertStore, ServerConfig,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName},
};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io::{Read, Write},
    net::{IpAddr, Ipv6Addr, SocketAddr, SocketAddrV6, TcpListener, TcpStream},
    sync::Arc,
    time::{Duration, Instant},
};
use zeroize::Zeroizing;
pub const MAX_FRAME: usize = 4 * 1024 * 1024;
pub(super) fn io_error(error: std::io::Error) -> Error {
    if error.kind() == std::io::ErrorKind::InvalidData {
        Error::Authentication
    } else {
        Error::Offline
    }
}
const PAIR_ALPN: &[u8] = b"deepseek-pair/1";
const IO_TIMEOUT: Duration = Duration::from_secs(8);

pub fn private(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => ip.is_private() || ip.is_link_local(),
        IpAddr::V6(ip) => ip.is_unique_local() || ip.is_unicast_link_local(),
    }
}

pub(super) fn allowed(ip: IpAddr) -> bool {
    private(ip) || cfg!(test) && ip.to_canonical().is_loopback()
}

pub fn address(value: &str) -> Result<SocketAddr> {
    let addr: SocketAddr = value.parse().map_err(|_| Error::Address)?;
    if addr.port() == 0 || !allowed(addr.ip()) {
        return Err(Error::Address);
    }
    if let SocketAddr::V6(v6) = addr
        && v6.scope_id() != 0
        && !v6.ip().is_unicast_link_local()
    {
        return Err(Error::Address);
    }
    Ok(addr)
}

pub(super) fn bind() -> Result<TcpListener> {
    let dual_stack = (|| -> std::io::Result<TcpListener> {
        use socket2::{Domain, Protocol, Socket, Type};
        let socket = Socket::new(Domain::IPV6, Type::STREAM, Some(Protocol::TCP))?;
        socket.set_only_v6(false)?;
        socket.bind(&SocketAddr::from((Ipv6Addr::UNSPECIFIED, 0)).into())?;
        socket.listen(32)?;
        Ok(socket.into())
    })();
    dual_stack
        .or_else(|_| TcpListener::bind(("0.0.0.0", 0)))
        .map_err(|_| Error::Offline)
}

fn connect(endpoint: SocketAddr) -> Result<TcpStream> {
    let timeout = Duration::from_secs(4);
    if let SocketAddr::V6(remote) = endpoint
        && remote.ip().is_unicast_link_local()
        && remote.scope_id() == 0
    {
        // Link-local interface indices refer to the receiving device. A QR
        // supplies an unscoped address and each client uses its own interfaces.
        let mut interfaces = if_addrs::get_if_addrs()
            .map_err(|_| Error::Offline)?
            .into_iter()
            .filter(|iface| iface.is_oper_up())
            .filter_map(|iface| match iface.ip() {
                IpAddr::V6(ip) if ip.is_unicast_link_local() => iface.index,
                _ => None,
            })
            .collect::<Vec<_>>();
        interfaces.sort_unstable();
        interfaces.dedup();
        let deadline = Instant::now() + timeout;
        for index in interfaces {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let candidate = SocketAddrV6::new(*remote.ip(), remote.port(), 0, index).into();
            if let Ok(stream) =
                TcpStream::connect_timeout(&candidate, remaining.min(Duration::from_millis(900)))
            {
                return Ok(stream);
            }
        }
        return Err(Error::Offline);
    }
    TcpStream::connect_timeout(&endpoint, timeout).map_err(|_| Error::Offline)
}

// A deadline for the whole handshake and frame prevents a slow connection
// from extending the wait each time another fragment arrives.
pub(super) struct TimedStream(TcpStream, Instant);
impl TimedStream {
    pub(super) fn new(socket: TcpStream) -> Result<Self> {
        socket.set_nonblocking(false).map_err(|_| Error::Offline)?;
        Ok(Self(socket, Instant::now() + IO_TIMEOUT))
    }
    fn remaining(&self) -> std::io::Result<Duration> {
        let remaining = self.1.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            Err(std::io::ErrorKind::TimedOut.into())
        } else {
            Ok(remaining)
        }
    }
    pub(super) fn start_reply(&mut self) {
        self.1 = Instant::now() + IO_TIMEOUT;
    }
}
impl Read for TimedStream {
    fn read(&mut self, bytes: &mut [u8]) -> std::io::Result<usize> {
        self.0.set_read_timeout(Some(self.remaining()?))?;
        self.0.read(bytes)
    }
}
impl Write for TimedStream {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.set_write_timeout(Some(self.remaining()?))?;
        self.0.write(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

fn cert(identity: &Identity) -> Result<Vec<CertificateDer<'static>>> {
    Ok(vec![CertificateDer::from(unhex(
        &identity.public.certificate,
    )?)])
}
fn key(identity: &Identity) -> PrivateKeyDer<'static> {
    PrivatePkcs8KeyDer::from(identity.key.to_vec()).into()
}
fn roots(certs: &[String]) -> Result<RootCertStore> {
    let mut roots = RootCertStore::empty();
    for cert in certs {
        roots
            .add(CertificateDer::from(unhex(cert)?))
            .map_err(|_| Error::Authentication)?;
    }
    Ok(roots)
}
fn server_config(identity: &Identity, trusted: Option<&[String]>) -> Result<Arc<ServerConfig>> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let builder = ServerConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS13])
        .map_err(|_| Error::Crypto)?;
    let mut config = match trusted {
        Some(certs) => {
            if certs.is_empty() {
                return Err(Error::Authentication);
            }
            let verify = rustls::server::WebPkiClientVerifier::builder_with_provider(
                Arc::new(roots(certs)?),
                provider,
            )
            .build()
            .map_err(|_| Error::Crypto)?;
            builder.with_client_cert_verifier(verify)
        }
        None => builder.with_no_client_auth(),
    }
    .with_single_cert(cert(identity)?, key(identity))
    .map_err(|_| Error::Crypto)?;
    if trusted.is_none() {
        config.alpn_protocols = vec![PAIR_ALPN.to_vec()];
    }
    Ok(Arc::new(config))
}

pub(super) fn accept(
    mut stream: TimedStream,
    identity: &Identity,
    pairing_open: impl FnOnce() -> Result<bool>,
    trusted: impl FnOnce() -> Result<Vec<String>>,
) -> Result<(
    rustls::StreamOwned<rustls::ServerConnection, TimedStream>,
    bool,
)> {
    let mut acceptor = rustls::server::Acceptor::default();
    let hello = loop {
        if acceptor.read_tls(&mut stream).map_err(io_error)? == 0 {
            return Err(Error::Offline);
        }
        match acceptor.accept() {
            Ok(Some(hello)) => break hello,
            Ok(None) => {}
            Err((_, mut alert)) => {
                let _ = alert.write_all(&mut stream);
                return Err(Error::Authentication);
            }
        }
    };
    let pairing = hello
        .client_hello()
        .alpn()
        .is_some_and(|protocols| protocols.into_iter().eq([PAIR_ALPN]));
    let config = if pairing {
        if !pairing_open()? {
            return Err(Error::Pair);
        }
        server_config(identity, None)?
    } else {
        // A legacy ClientHello with no ALPN can still use mTLS and the old
        // device certificates. The bootstrap config is never a fallback.
        server_config(identity, Some(&trusted()?))?
    };
    let connection = hello.into_connection(config).map_err(|(_, mut alert)| {
        let _ = alert.write_all(&mut stream);
        Error::Authentication
    })?;
    Ok((rustls::StreamOwned::new(connection, stream), pairing))
}

pub fn request<T: Serialize, R: DeserializeOwned>(
    identity: &Identity,
    endpoint: &str,
    certificate: &str,
    paired: bool,
    message: &T,
) -> Result<R> {
    client_request(
        paired.then_some(identity),
        endpoint,
        certificate,
        !paired,
        message,
    )
}

pub(super) fn client_request<T: Serialize, R: DeserializeOwned>(
    identity: Option<&Identity>,
    endpoint: &str,
    certificate: &str,
    pairing: bool,
    message: &T,
) -> Result<R> {
    let builder =
        ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_protocol_versions(&[&rustls::version::TLS13])
            .map_err(|_| Error::Crypto)?
            .with_root_certificates(roots(&[certificate.into()])?);
    let mut config = if let Some(identity) = identity {
        builder
            .with_client_auth_cert(cert(identity)?, key(identity))
            .map_err(|_| Error::Crypto)?
    } else {
        builder.with_no_client_auth()
    };
    if pairing {
        config.alpn_protocols = vec![PAIR_ALPN.to_vec()];
    }
    let connection = rustls::ClientConnection::new(
        Arc::new(config),
        ServerName::try_from("deepseek.local").map_err(|_| Error::Crypto)?,
    )
    .map_err(|_| Error::Crypto)?;
    let stream = TimedStream::new(connect(address(endpoint)?)?)?;
    let mut tls = rustls::StreamOwned::new(connection, stream);
    tls.conn.complete_io(&mut tls.sock).map_err(io_error)?;
    let expected = unhex(certificate)?;
    if tls
        .conn
        .peer_certificates()
        .and_then(|chain| chain.first())
        .map(|leaf| leaf.as_ref())
        != Some(expected.as_slice())
    {
        return Err(Error::Authentication);
    }
    if pairing && tls.conn.alpn_protocol() != Some(PAIR_ALPN) {
        return Err(Error::Version);
    }
    write(&mut tls, message)?;
    // Leave the remote end a full frame window for the response.
    tls.sock.start_reply();
    read(&mut tls)
}
pub fn write<T: Serialize>(stream: &mut impl Write, value: &T) -> Result<()> {
    let data = Zeroizing::new(serde_json::to_vec(value).map_err(|_| Error::Invalid)?);
    if data.len() > MAX_FRAME {
        return Err(Error::Limit);
    }
    stream
        .write_all(&(data.len() as u32).to_be_bytes())
        .and_then(|_| stream.write_all(&data))
        .and_then(|_| stream.flush())
        .map_err(io_error)
}
pub fn read<T: DeserializeOwned>(stream: &mut impl Read) -> Result<T> {
    read_bounded(stream, MAX_FRAME)
}
pub(super) fn read_bounded<T: DeserializeOwned>(stream: &mut impl Read, limit: usize) -> Result<T> {
    let mut len = [0; 4];
    stream.read_exact(&mut len).map_err(io_error)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > limit {
        return Err(Error::Limit);
    }
    let mut bytes = Zeroizing::new(vec![0; len]);
    stream.read_exact(&mut bytes).map_err(io_error)?;
    serde_json::from_slice(&bytes).map_err(|_| Error::Invalid)
}
