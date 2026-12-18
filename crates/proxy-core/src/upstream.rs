//! Proxy handshakes on caller-provided, deadline-limited streams.
//! This module neither changes system routing nor opens sockets.
use crate::{failure::Failure, model::valid_host};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, Ipv6Addr, SocketAddr},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Endpoint {
    Ip(SocketAddr),
    Name(String, u16),
}

impl Endpoint {
    pub fn host(host: &str, port: u16) -> Result<Self, Failure> {
        if !valid_host(host) || port == 0 {
            return Err(Failure::Target);
        }
        Ok(match host.parse() {
            Ok(ip) => Self::Ip(SocketAddr::new(ip, port)),
            Err(_) => Self::Name(host.to_owned(), port),
        })
    }

    fn validate(&self) -> Result<(), Failure> {
        match self {
            Self::Ip(addr) if addr.port() != 0 && !addr.ip().is_unspecified() => Ok(()),
            Self::Name(name, port) if Self::host(name, *port).as_ref() == Ok(self) => Ok(()),
            _ => Err(Failure::Target),
        }
    }

    fn encode(&self, packet: &mut Vec<u8>) {
        let port = match self {
            Self::Ip(addr) => {
                match addr.ip() {
                    std::net::IpAddr::V4(ip) => {
                        packet.push(1);
                        packet.extend(ip.octets());
                    }
                    std::net::IpAddr::V6(ip) => {
                        packet.push(4);
                        packet.extend(ip.octets());
                    }
                }
                addr.port()
            }
            Self::Name(host, port) => {
                packet.extend([3, host.len() as u8]);
                packet.extend(host.as_bytes());
                *port
            }
        };
        packet.extend(port.to_be_bytes());
    }

    fn decode(reader: &mut impl Read) -> Result<Self, Failure> {
        let [kind] = read(reader)?;
        match kind {
            1 => Ok(Self::Ip(SocketAddr::new(
                Ipv4Addr::from(read::<4>(reader)?).into(),
                u16::from_be_bytes(read(reader)?),
            ))),
            4 => Ok(Self::Ip(SocketAddr::new(
                Ipv6Addr::from(read::<16>(reader)?).into(),
                u16::from_be_bytes(read(reader)?),
            ))),
            3 => {
                let [size] = read(reader)?;
                let mut bytes = vec![0; size.into()];
                reader
                    .read_exact(&mut bytes)
                    .map_err(|_| Failure::Connect)?;
                let name = std::str::from_utf8(&bytes).map_err(|_| Failure::Connect)?;
                Self::host(name, u16::from_be_bytes(read(reader)?))
            }
            _ => Err(Failure::Connect),
        }
    }
}

fn read<const N: usize>(stream: &mut impl Read) -> Result<[u8; N], Failure> {
    let mut bytes = [0; N];
    stream
        .read_exact(&mut bytes)
        .map_err(|_| Failure::Connect)?;
    Ok(bytes)
}

/// Borrowed for a single handshake. Not serializable, printable, or part of a rule.
pub struct Credentials<'a> {
    user: &'a str,
    password: &'a str,
}

impl<'a> Credentials<'a> {
    pub fn new(user: &'a str, password: &'a str) -> Self {
        Self { user, password }
    }
}

fn offers_basic(header: &[u8]) -> bool {
    header.split(|byte| *byte == b'\n').skip(1).any(|line| {
        let Some(separator) = line.iter().position(|byte| *byte == b':') else {
            return false;
        };
        line[..separator].eq_ignore_ascii_case(b"Proxy-Authenticate")
            && line[separator + 1..]
                .trim_ascii()
                .split(u8::is_ascii_whitespace)
                .next()
                .is_some_and(|scheme| scheme.eq_ignore_ascii_case(b"Basic"))
    })
}

pub fn http_connect(stream: &mut (impl Read + Write), target: &Endpoint) -> Result<(), Failure> {
    if http_exchange(stream, target, None)? {
        return Err(Failure::Login);
    }
    Ok(())
}

/// A 407 may have a response body or close the socket. Reconnect only to the
/// same configured proxy, once, before sending any application bytes.
pub fn http_tunnel<S: Read + Write>(
    mut dial: impl FnMut() -> Result<S, Failure>,
    target: &Endpoint,
    login: Option<Credentials<'_>>,
) -> Result<S, Failure> {
    target.validate()?;
    let mut stream = dial()?;
    if !http_exchange(&mut stream, target, None)? {
        return Ok(stream);
    }
    drop(stream);
    let login = login.ok_or(Failure::Login)?;
    if login.user.is_empty()
        || login.user.contains(':')
        || login.password.is_empty()
        || login
            .user
            .chars()
            .chain(login.password.chars())
            .any(char::is_control)
        || login.user.len() + login.password.len() > 8192
    {
        return Err(Failure::Login);
    }
    let mut stream = dial()?;
    if http_exchange(&mut stream, target, Some(login))? {
        return Err(Failure::Login);
    }
    Ok(stream)
}

// true denotes a supported challenge, false denotes an established tunnel.
fn http_exchange(
    stream: &mut (impl Read + Write),
    target: &Endpoint,
    login: Option<Credentials<'_>>,
) -> Result<bool, Failure> {
    target.validate()?;
    let authority = match target {
        Endpoint::Ip(ip) => ip.to_string(),
        Endpoint::Name(name, port) => format!("{name}:{port}"),
    };
    write!(
        stream,
        "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n"
    )
    .map_err(|_| Failure::Connect)?;
    if let Some(login) = login {
        use base64::{Engine as _, engine::general_purpose::STANDARD};
        let mut plain = Vec::with_capacity(login.user.len() + login.password.len() + 1);
        plain.extend_from_slice(login.user.as_bytes());
        plain.push(b':');
        plain.extend_from_slice(login.password.as_bytes());
        let mut encoded = STANDARD.encode(&plain).into_bytes();
        plain.fill(0);
        let result = stream
            .write_all(b"Proxy-Authorization: Basic ")
            .and_then(|_| stream.write_all(&encoded))
            .and_then(|_| stream.write_all(b"\r\n"));
        encoded.fill(0);
        result.map_err(|_| Failure::Connect)?;
    }
    stream
        .write_all(b"\r\n")
        .and_then(|_| stream.flush())
        .map_err(|_| Failure::Connect)?;
    let mut header = Vec::new();
    // Never consume bytes from the tunnel after the header terminator.
    while header.len() < 16 * 1024 {
        header.push(read::<1>(stream)?[0]);
        if header.ends_with(b"\r\n\r\n") {
            let mut status = header
                .split(|b| *b == b'\r')
                .next()
                .unwrap_or_default()
                .split(|b| *b == b' ');
            if !matches!(status.next(), Some(b"HTTP/1.1" | b"HTTP/1.0")) {
                return Err(Failure::Connect);
            }
            return match status.next() {
                Some([b'2', b'0'..=b'9', b'0'..=b'9']) => Ok(false),
                Some(b"407") if offers_basic(&header) => Ok(true),
                Some(b"407") => Err(Failure::Login),
                Some(b"405" | b"501") => Err(Failure::Unsupported),
                _ => Err(Failure::Target),
            };
        }
    }
    Err(Failure::Connect)
}

/// Read the destination of a SOCKS5 client after method negotiation.
pub fn read_socks_connect(stream: &mut impl Read) -> Result<Endpoint, Failure> {
    if read::<3>(stream)? != [5, 1, 0] {
        return Err(Failure::Unsupported);
    }
    let target = Endpoint::decode(stream)?;
    target.validate()?;
    Ok(target)
}

fn socks(
    stream: &mut (impl Read + Write),
    command: u8,
    target: &Endpoint,
    login: Option<Credentials<'_>>,
) -> Result<Endpoint, Failure> {
    socks_login(stream, login)?;
    let mut request = vec![5, command, 0];
    target.encode(&mut request);
    stream
        .write_all(&request)
        .and_then(|_| stream.flush())
        .map_err(|_| Failure::Connect)?;
    match read(stream)? {
        [5, 0, 0] => Endpoint::decode(stream),
        [5, 7 | 8, 0] => Err(Failure::Unsupported),
        [5, 1, 0] => Err(Failure::Connect),
        [5, _, 0] => Err(Failure::Target),
        _ => Err(Failure::Connect),
    }
}

pub fn socks_login(
    stream: &mut (impl Read + Write),
    login: Option<Credentials<'_>>,
) -> Result<(), Failure> {
    if let Some(auth) = &login
        && (!(1..=255).contains(&auth.user.len()) || !(1..=255).contains(&auth.password.len()))
    {
        return Err(Failure::Login);
    }
    let method = if login.is_some() { 2 } else { 0 };
    stream
        .write_all(&[5, 1, method])
        .and_then(|_| stream.flush())
        .map_err(|_| Failure::Connect)?;
    let [version, chosen] = read(stream)?;
    if version != 5 {
        return Err(Failure::Connect);
    }
    if chosen != method {
        return Err(Failure::Login);
    }
    if let Some(auth) = login {
        stream
            .write_all(&[1, auth.user.len() as u8])
            .and_then(|_| stream.write_all(auth.user.as_bytes()))
            .and_then(|_| stream.write_all(&[auth.password.len() as u8]))
            .and_then(|_| stream.write_all(auth.password.as_bytes()))
            .and_then(|_| stream.flush())
            .map_err(|_| Failure::Connect)?;
        if read::<2>(stream)? != [1, 0] {
            return Err(Failure::Login);
        }
    }
    Ok(())
}

pub fn socks_connect(stream: &mut (impl Read + Write), target: &Endpoint) -> Result<(), Failure> {
    socks_connect_with_auth(stream, target, None)
}

pub fn socks_connect_with_auth(
    stream: &mut (impl Read + Write),
    target: &Endpoint,
    login: Option<Credentials<'_>>,
) -> Result<(), Failure> {
    target.validate()?;
    socks(stream, 1, target, login).map(|_| ())
}

/// Keep the control stream open for the lifetime of the UDP association.
pub fn socks_udp_associate(
    stream: &mut (impl Read + Write),
    ipv6: bool,
) -> Result<Endpoint, Failure> {
    socks_udp_with_auth(stream, ipv6, None)
}

pub fn socks_udp_with_auth(
    stream: &mut (impl Read + Write),
    ipv6: bool,
    login: Option<Credentials<'_>>,
) -> Result<Endpoint, Failure> {
    let local = if ipv6 {
        Ipv6Addr::UNSPECIFIED.into()
    } else {
        Ipv4Addr::UNSPECIFIED.into()
    };
    let relay = socks(stream, 3, &Endpoint::Ip(SocketAddr::new(local, 0)), login)?;
    relay.validate().map_err(|_| Failure::Connect)?;
    Ok(relay)
}

pub fn udp_frame(target: &Endpoint, data: &[u8]) -> Result<Vec<u8>, Failure> {
    target.validate()?;
    let mut packet = vec![0, 0, 0];
    target.encode(&mut packet);
    if data.len() > 65507 - packet.len() {
        return Err(Failure::Unsupported);
    }
    packet.extend(data);
    Ok(packet)
}

pub fn udp_reply<'a>(
    mut packet: &'a [u8],
    from: SocketAddr,
    relay: SocketAddr,
    target: &Endpoint,
) -> Result<&'a [u8], Failure> {
    if from != relay
        || read::<3>(&mut packet) != Ok([0, 0, 0])
        || Endpoint::decode(&mut packet).as_ref() != Ok(target)
    {
        return Err(Failure::NoReply);
    }
    Ok(packet)
}
