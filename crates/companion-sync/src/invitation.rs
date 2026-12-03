//! Compact QR encoding. The TLS certificate and pairing proofs are unchanged.
use crate::{
    Error, Invitation, QUICK_VERSION, Result,
    identity::{PublicIdentity, hex, unhex},
    transport::address,
};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use uuid::Uuid;

const PREFIX: &str = "DSC4:";
const ALPHABET: &[u8; 45] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:";

pub(super) fn encode(invite: &Invitation) -> Result<String> {
    let identity = &invite.identity;
    identity.validate()?;
    let id = Uuid::parse_str(&identity.id).map_err(|_| Error::Invalid)?;
    let session = Uuid::parse_str(&invite.session).map_err(|_| Error::Invalid)?;
    let certificate = unhex(&identity.certificate)?;
    let mut bytes = vec![u8::from(invite.credentials), invite.addresses.len() as u8];
    bytes.extend(id.as_bytes());
    bytes.extend(session.as_bytes());
    bytes.extend(unhex(&invite.token)?);
    bytes.extend(unhex(&identity.signing_key)?);
    bytes.push(identity.name.len() as u8);
    bytes.extend_from_slice(identity.name.as_bytes());
    bytes.extend_from_slice(&(certificate.len() as u16).to_be_bytes());
    bytes.extend(certificate);
    for endpoint in &invite.addresses {
        let endpoint = address(endpoint)?;
        match endpoint.ip() {
            IpAddr::V4(ip) => {
                bytes.push(4);
                bytes.extend(ip.octets());
            }
            IpAddr::V6(ip) => {
                bytes.push(6);
                bytes.extend(ip.octets());
            }
        }
        bytes.extend(endpoint.port().to_be_bytes());
    }
    let mut output = String::from(PREFIX);
    for chunk in bytes.chunks(2) {
        let number = match chunk {
            [a, b] => usize::from(u16::from_be_bytes([*a, *b])),
            [a] => usize::from(*a),
            _ => unreachable!(),
        };
        output.push(char::from(ALPHABET[number % 45]));
        output.push(char::from(ALPHABET[(number / 45) % 45]));
        if chunk.len() == 2 {
            output.push(char::from(ALPHABET[number / (45 * 45)]));
        }
    }
    Ok(output)
}

fn take<'a>(source: &mut &'a [u8], count: usize) -> Result<&'a [u8]> {
    let (next, remaining) = source.split_at_checked(count).ok_or(Error::Invalid)?;
    *source = remaining;
    Ok(next)
}

fn fixed<const N: usize>(source: &mut &[u8]) -> Result<[u8; N]> {
    take(source, N)?.try_into().map_err(|_| Error::Invalid)
}

pub(super) fn decode(text: &str) -> Result<Invitation> {
    if text.len() > 8192 {
        return Err(Error::Limit);
    }
    let Some(encoded) = text.strip_prefix(PREFIX) else {
        return serde_json::from_str(text).map_err(|_| Error::Invalid);
    };
    let value = |byte| {
        ALPHABET
            .iter()
            .position(|&ch| ch == byte)
            .ok_or(Error::Invalid)
    };
    let mut decoded = Vec::with_capacity(encoded.len() * 2 / 3);
    for chunk in encoded.as_bytes().chunks(3) {
        match chunk {
            [a, b, c] => {
                let number = value(*a)? + 45 * value(*b)? + 2025 * value(*c)?;
                decoded.extend(
                    u16::try_from(number)
                        .map_err(|_| Error::Invalid)?
                        .to_be_bytes(),
                );
            }
            [a, b] => decoded
                .push(u8::try_from(value(*a)? + 45 * value(*b)?).map_err(|_| Error::Invalid)?),
            _ => return Err(Error::Invalid),
        }
    }
    let mut bytes = decoded.as_slice();
    let [flags, count] = fixed(&mut bytes)?;
    if flags > 1 || !(1..=8).contains(&count) {
        return Err(Error::Invalid);
    }
    let id = Uuid::from_bytes(fixed(&mut bytes)?).to_string();
    let session = Uuid::from_bytes(fixed(&mut bytes)?).to_string();
    let token = hex(take(&mut bytes, 32)?);
    let signing_key = hex(take(&mut bytes, 32)?);
    let [name_len] = fixed(&mut bytes)?;
    let name = std::str::from_utf8(take(&mut bytes, usize::from(name_len))?)
        .map_err(|_| Error::Invalid)?
        .to_owned();
    let cert_len = usize::from(u16::from_be_bytes(fixed(&mut bytes)?));
    if !(1..=2048).contains(&cert_len) {
        return Err(Error::Invalid);
    }
    let certificate = hex(take(&mut bytes, cert_len)?);
    let mut addresses = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let ip = match fixed(&mut bytes)? {
            [4] => IpAddr::V4(Ipv4Addr::from(fixed::<4>(&mut bytes)?)),
            [6] => IpAddr::V6(Ipv6Addr::from(fixed::<16>(&mut bytes)?)),
            _ => return Err(Error::Invalid),
        };
        let port = u16::from_be_bytes(fixed(&mut bytes)?);
        addresses.push(SocketAddr::new(ip, port).to_string());
    }
    if !bytes.is_empty() {
        return Err(Error::Invalid);
    }
    Ok(Invitation {
        version: QUICK_VERSION,
        session,
        identity: PublicIdentity {
            id,
            name,
            certificate,
            signing_key,
        },
        token,
        addresses,
        quick: true,
        credentials: flags == 1,
    })
}
