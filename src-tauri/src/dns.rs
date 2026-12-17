//! DNS routing after the native layer has proved the calling application.
//! All query data is transient. No host lookup runs on the proxy controller.
use crate::forward::{BoundPassword, Channel, Flow, Tunnel};
use proxy_core::{
    failure::Failure, identity::Instance, model::Proxy, outcome::Category, upstream::Endpoint,
};
use std::{
    io::{Read, Write},
    net::TcpStream,
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Answer {
    packet: Vec<u8>,
    proof: Option<Provenance>,
}

/// Cache eligibility only. The native resolver validates the data and ages
/// the remaining TTL. Do not retain a second copy of the answer.
pub struct Provenance {
    expires: Instant,
    scope: Arc<()>,
    instance: Instance,
    rule: String,
    resolver: Endpoint,
    query: Box<[u8]>,
}

impl Answer {
    pub fn packet(&self) -> &[u8] {
        &self.packet
    }

    pub fn provenance(self, expires: Instant) -> Option<Provenance> {
        let mut proof = self.proof?;
        proof.expires = proof.expires.min(expires);
        Some(proof)
    }
}

impl Provenance {
    pub fn can_reuse(&self, flow: &Flow<'_>, query: &[u8], now: Instant) -> bool {
        now < self.expires
            && flow.category == Category::Dns
            && Arc::ptr_eq(&self.scope, &flow.scope)
            && flow.instance() == &self.instance
            && flow.source().is_some_and(|(id, _)| id == self.rule)
            && flow.target == self.resolver
            && query.get(2..) == Some(self.query.as_ref())
    }
}

fn question_end(query: &[u8]) -> Result<usize, Failure> {
    if query.len() > u16::MAX as usize || query.get(4..6) != Some(&[0, 1]) || query[2] & 0x80 != 0 {
        return Err(Failure::Target);
    }
    let mut offset = 12;
    loop {
        let n = *query.get(offset).ok_or(Failure::Target)? as usize;
        offset += 1;
        if n > 63 || offset + n > 267 {
            return Err(Failure::Target);
        }
        if n == 0 {
            break;
        }
        offset += n;
    }
    if offset + 4 > query.len() {
        return Err(Failure::Target);
    }
    Ok(offset + 4)
}

// Cache only simple positive IN A/AAAA replies. Other answers, including
// aliases, EDNS and negative responses, still pass through unchanged.
// The question and transaction ID were checked before this call.
fn address_lifetime(packet: &[u8], end: usize) -> Option<Duration> {
    if packet[2] & 0x7a != 0 || packet[3] & 0x0f != 0 || packet[8..12] != [0; 4] {
        return None;
    }
    let kind = &packet[end - 4..end];
    let size = match kind {
        [0, 1, 0, 1] => 4,
        [0, 28, 0, 1] => 16,
        _ => return None,
    };
    let count = u16::from_be_bytes([packet[6], packet[7]]);
    let mut records = &packet[end..];
    let mut shortest = i32::MAX as u32;
    for _ in 0..count {
        records = records
            .strip_prefix(&[0xc0, 12])
            .or_else(|| records.strip_prefix(&packet[12..end - 4]))?;
        if records.get(..4)? != kind || records.get(8..10)? != [0, size] {
            return None;
        }
        let ttl = u32::from_be_bytes(records[4..8].try_into().ok()?);
        if ttl == 0 || ttl > i32::MAX as u32 {
            return None;
        }
        shortest = shortest.min(ttl);
        records = records.get(10 + usize::from(size)..)?;
    }
    (count != 0 && records.is_empty()).then(|| Duration::from_secs(shortest.into()))
}

impl Flow<'_> {
    /// The CONNECT request contains the original hostname; the upstream resolves it.
    pub fn hostname<O>(
        self,
        dial: impl FnMut(&Proxy) -> Result<TcpStream, Failure>,
        secret: Option<BoundPassword<'_>>,
        original: impl FnOnce() -> Result<O, Failure>,
    ) -> Result<Channel<Tunnel, O>, Failure> {
        if self.category != Category::Dns || !matches!(self.target, Endpoint::Name(..)) {
            return Err(Failure::Target);
        }
        self.open(|| self.tunnel(dial, secret), original)
    }

    /// Forward one explicit DNS packet over a TCP resolver tunnel. The original
    /// request callback is consumed before the first application byte is written.
    pub fn query(
        &self,
        query: &[u8],
        dial: impl FnMut(&Proxy) -> Result<TcpStream, Failure>,
        secret: Option<BoundPassword<'_>>,
        original: impl FnOnce() -> Result<Vec<u8>, Failure>,
    ) -> Result<Channel<Answer, Vec<u8>>, Failure> {
        if self.category != Category::Dns || !matches!(self.target, Endpoint::Ip(_)) {
            return Err(Failure::Target);
        }
        let end = question_end(query)?;
        let mut stream = match self.open(|| self.tunnel(dial, secret), original)? {
            Channel::Blocked(reason) => return Ok(Channel::Blocked(reason)),
            Channel::Original(bytes) => return Ok(Channel::Original(bytes)),
            Channel::Restored(bytes, reason) => return Ok(Channel::Restored(bytes, reason)),
            Channel::Proxied(stream) => stream,
        };
        let (source, _) = self.source().ok_or(Failure::Lost)?;
        let mut frame = Vec::with_capacity(query.len() + 2);
        frame.extend((query.len() as u16).to_be_bytes());
        frame.extend(query);
        stream.write_all(&frame).map_err(|_| Failure::Sent)?;
        let mut len = [0; 2];
        stream.read_exact(&mut len).map_err(|_| Failure::NoReply)?;
        let mut packet = vec![0; usize::from(u16::from_be_bytes(len))];
        stream
            .read_exact(&mut packet)
            .map_err(|_| Failure::NoReply)?;
        if packet.len() < end
            || packet[..2] != query[..2]
            || packet[2] & 0x80 == 0
            || packet[2] & 0x78 != query[2] & 0x78
            || packet[4..6] != query[4..6]
            || packet[12..end] != query[12..end]
        {
            return Err(Failure::NoReply);
        }
        let proof = address_lifetime(&packet, end)
            .and_then(|ttl| Instant::now().checked_add(ttl))
            .map(|expires| Provenance {
                expires,
                scope: self.scope.clone(),
                instance: self.instance().clone(),
                rule: source.to_owned(),
                resolver: self.target.clone(),
                query: query[2..].into(),
            });
        Ok(Channel::Proxied(Answer { packet, proof }))
    }
}

#[test]
fn dns_cache_requires_complete_addresses_and_the_shortest_valid_ttl() {
    let mut packet = vec![
        0, 1, 0x81, 0x80, 0, 1, 0, 2, 0, 0, 0, 0, 1, b'a', 0, 0, 1, 0, 1,
    ];
    let end = packet.len();
    packet.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 9, 0, 4, 127, 0, 0, 1]);
    packet.extend([1, b'a', 0, 0, 1, 0, 1, 0, 0, 0, 3, 0, 4, 127, 0, 0, 2]);
    assert_eq!(address_lifetime(&packet, end), Some(Duration::from_secs(3)));
    for (index, value) in [
        (2, 0x83),
        (3, 0x83),
        (7, 1),
        (11, 1),
        (end + 1, 13),
        (end + 3, 5),
        (end + 6, 128),
        (end + 9, 0),
        (end + 11, 3),
        (end + 17, b'b'),
    ] {
        let mut bad = packet.clone();
        bad[index] = value;
        assert_eq!(address_lifetime(&bad, end), None);
    }
    for len in end..packet.len() {
        assert_eq!(address_lifetime(&packet[..len], end), None);
    }
    packet.truncate(end);
    packet[7] = 1;
    packet[end - 3] = 28;
    packet.extend([0xc0, 12, 0, 28, 0, 1, 0, 0, 0, 4, 0, 16]);
    packet.extend([0; 16]);
    assert_eq!(address_lifetime(&packet, end), Some(Duration::from_secs(4)));
}

#[test]
fn reject_ambiguous_or_truncated_questions() {
    for packet in [
        &[][..],
        &[0; 12],
        &[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0xc0, 12, 0, 1, 0, 1],
        &[0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 1],
    ] {
        assert_eq!(question_end(packet), Err(Failure::Target));
    }
}
