//! Prepare the transport before accepting any application payload.
//! Only native callers supply identities, approved endpoints and the original path.
use crate::transfers::Transfers;
pub use crate::transfers::{TcpRelay, Tunnel};
use proxy_core::{
    failure::{Action, Failure, decide},
    identity::{Instance, Process},
    matching::{Active, Route},
    model::{Auth, Config, Kind, Proxy, Rule},
    outcome::{Category, ResultKind},
    upstream::{
        Credentials, Endpoint, http_tunnel, socks_connect_with_auth, socks_udp_with_auth,
        udp_frame, udp_reply,
    },
};
use std::{
    collections::{HashMap, HashSet},
    net::{SocketAddr, TcpStream, UdpSocket},
    sync::Arc,
    time::{Duration, Instant},
};

pub struct Routes<'a> {
    pub(crate) transfers: Transfers,
    pub(crate) retired: Option<&'a HashSet<(u32, u64)>>,
    active: Active<'a>,
    proxies: HashMap<&'a str, &'a Proxy>,
    forwarder: Instance,
    pub(crate) scope: Arc<()>,
    generation: u64,
}

impl<'a> Routes<'a> {
    /// The input is the active subset read back from the platform, never a saved draft.
    pub(crate) fn confirmed(
        active: &'a Config,
        forwarder: &Instance,
        generation: u64,
    ) -> Result<Self, Failure> {
        if !forwarder.is_identified() {
            return Err(Failure::Lost);
        }
        active.validate().map_err(|_| Failure::Lost)?;
        let mut index = Active::default();
        for rule in &active.rules {
            index.insert(rule);
        }
        Ok(Self {
            transfers: Transfers::default(),
            retired: None,
            active: index,
            proxies: active.proxies.iter().map(|p| (p.id.as_str(), p)).collect(),
            forwarder: forwarder.clone(),
            scope: Arc::new(()),
            generation,
        })
    }

    fn retired(&self, id: &Instance) -> bool {
        id.user == self.forwarder.user
            && id.boot == self.forwarder.boot
            && self
                .retired
                .is_some_and(|ids| ids.contains(&(id.pid, id.birth)))
    }

    pub(crate) fn matches(&self, process: &Process) -> bool {
        !self.retired(process.id())
            && matches!(
                self.active.resolve(process),
                Route::Own(_) | Route::Inherited(_)
            )
    }

    pub fn select(
        &self,
        process: &Process,
        category: Category,
        target: &Endpoint,
    ) -> Result<Flow<'a>, Failure> {
        let id = process.id();
        // An exited ancestor may still supply the rule for a live helper.
        if !id.is_identified() || id.boot != self.forwarder.boot || self.retired(id) {
            return Err(Failure::Lost);
        }
        let excluded = id.user != self.forwarder.user
            || id == &self.forwarder
            || (category != Category::Dns
                && matches!(target,Endpoint::Ip(addr) if addr.ip().is_loopback()));
        let route = if excluded {
            Route::Original
        } else {
            self.active.resolve(process)
        };
        let selected = match route {
            Route::Unknown => return Err(Failure::Lost),
            Route::Original => None,
            Route::Own(rule) | Route::Inherited(rule) => {
                let proxy = *self
                    .proxies
                    .get(rule.proxy_id.as_str())
                    .ok_or(Failure::Lost)?;
                Some(Selected {
                    rule,
                    proxy,
                    inherited: matches!(route, Route::Inherited(_)),
                })
            }
        };
        Ok(Flow {
            transfers: self.transfers.clone(),
            selected,
            category,
            target: target.clone(),
            scope: self.scope.clone(),
            generation: self.generation,
            instance: id.clone(),
            app_key: process.app_key().to_owned(),
        })
    }
}

struct Selected<'a> {
    rule: &'a Rule,
    proxy: &'a Proxy,
    inherited: bool,
}

pub struct BoundPassword<'a> {
    binding: &'a Proxy,
    value: &'a str,
}
impl<'a> BoundPassword<'a> {
    pub fn new(binding: &'a Proxy, value: &'a str) -> Self {
        Self { binding, value }
    }
}

fn login<'a>(
    proxy: &'a Proxy,
    secret: Option<BoundPassword<'a>>,
) -> Result<Option<Credentials<'a>>, Failure> {
    match (&proxy.auth, secret) {
        (Auth::None, None) => Ok(None),
        (Auth::Password { username }, Some(s))
            if proxy.same_binding(s.binding) && !s.value.is_empty() =>
        {
            Ok(Some(Credentials::new(username, s.value)))
        }
        _ => Err(Failure::Login),
    }
}

pub enum Channel<P, O> {
    Original(O),
    Proxied(P),
    Restored(O, Failure),
    Blocked(Failure),
}

impl<P, O> Channel<P, O> {
    pub fn outcome(&self) -> Option<ResultKind> {
        match self {
            Self::Original(_) => None,
            Self::Proxied(_) => Some(ResultKind::Proxied),
            Self::Restored(_, reason) => Some(ResultKind::Restored(*reason)),
            Self::Blocked(reason) => Some(ResultKind::Blocked(*reason)),
        }
    }
}

/// Created only for a matched flow. Contains no destination or payload.
pub struct Receipt {
    pub(crate) scope: Arc<()>,
    pub(crate) instance: Instance,
    pub(crate) app_key: String,
    pub(crate) rule: String,
    pub(crate) inherited: bool,
    pub(crate) category: Category,
}

/// The native proof and its accepted socket are inseparable. No client bytes
/// are read until the proxy has accepted the destination or restoration wins.
pub struct IncomingTcp<'a> {
    pub(crate) client: Tunnel,
    pub(crate) flow: Flow<'a>,
}

impl IncomingTcp<'_> {
    pub fn flow(&self) -> &Flow<'_> {
        &self.flow
    }

    pub fn open<O>(
        self,
        dial: impl FnMut(&Proxy) -> Result<TcpStream, Failure>,
        secret: Option<BoundPassword<'_>>,
        original: impl FnOnce(Tunnel) -> Result<O, Failure>,
    ) -> Result<Channel<TcpRelay, O>, Failure> {
        let client = self.client;
        match self.flow.tcp(dial, secret, || Ok(()))? {
            Channel::Proxied(upstream) => Ok(Channel::Proxied(TcpRelay { client, upstream })),
            Channel::Blocked(reason) => Ok(Channel::Blocked(reason)),
            Channel::Restored((), reason) => {
                original(client).map(|path| Channel::Restored(path, reason))
            }
            // An unselected process must never reach this listener.
            Channel::Original(()) => Err(Failure::Unauthorized),
        }
    }
}

pub struct Flow<'a> {
    transfers: Transfers,
    selected: Option<Selected<'a>>,
    pub(crate) category: Category,
    pub(crate) target: Endpoint,
    pub(crate) scope: Arc<()>,
    generation: u64,
    instance: Instance,
    app_key: String,
}

impl Flow<'_> {
    pub fn receipt(&self) -> Option<Receipt> {
        let (rule, inherited) = self.source()?;
        Some(Receipt {
            scope: self.scope.clone(),
            instance: self.instance.clone(),
            app_key: self.app_key.clone(),
            rule: rule.to_owned(),
            inherited,
            category: self.category,
        })
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }
    pub fn instance(&self) -> &Instance {
        &self.instance
    }
    pub fn source(&self) -> Option<(&str, bool)> {
        self.selected
            .as_ref()
            .map(|s| (s.rule.id.as_str(), s.inherited))
    }

    // FnOnce consumes the original-path capability. No retry callback escapes
    // with an established channel, including after partial writes or timeouts.
    pub(crate) fn open<P, O>(
        &self,
        proxy: impl FnOnce() -> Result<P, Failure>,
        original: impl FnOnce() -> Result<O, Failure>,
    ) -> Result<Channel<P, O>, Failure> {
        let Some(selected) = &self.selected else {
            return original().map(Channel::Original);
        };
        match proxy() {
            Ok(ready) => Ok(Channel::Proxied(ready)),
            Err(reason) => match decide(selected.rule.on_failure, reason) {
                Action::Block => Ok(Channel::Blocked(reason)),
                Action::RestoreOnce => original().map(|stream| Channel::Restored(stream, reason)),
                Action::KeepResult | Action::Unavailable => Err(reason),
            },
        }
    }

    pub(crate) fn tunnel(
        &self,
        mut dial: impl FnMut(&Proxy) -> Result<TcpStream, Failure>,
        secret: Option<BoundPassword<'_>>,
    ) -> Result<Tunnel, Failure> {
        let proxy = self.selected.as_ref().ok_or(Failure::Lost)?.proxy;
        let auth = login(proxy, secret)?;
        let stream = match proxy.kind {
            Kind::Http => http_tunnel(|| dial(proxy), &self.target, auth),
            Kind::Socks5 => {
                let mut stream = dial(proxy)?;
                socks_connect_with_auth(&mut stream, &self.target, auth)?;
                Ok(stream)
            }
        }?;
        Ok(self.transfers.register(&self.app_key, stream, None))
    }

    pub fn tcp<O>(
        self,
        dial: impl FnMut(&Proxy) -> Result<TcpStream, Failure>,
        secret: Option<BoundPassword<'_>>,
        original: impl FnOnce() -> Result<O, Failure>,
    ) -> Result<Channel<Tunnel, O>, Failure> {
        if self.category != Category::Tcp {
            return Err(Failure::Lost);
        }
        self.open(|| self.tunnel(dial, secret), original)
    }

    pub fn udp<O>(
        self,
        dial: impl FnOnce(&Proxy) -> Result<TcpStream, Failure>,
        secret: Option<BoundPassword<'_>>,
        original: impl FnOnce() -> Result<O, Failure>,
    ) -> Result<Channel<Association, O>, Failure> {
        if self.category != Category::Udp {
            return Err(Failure::Lost);
        }
        self.open(
            || {
                let proxy = self.selected.as_ref().ok_or(Failure::Lost)?.proxy;
                if proxy.kind == Kind::Http {
                    return Err(Failure::Unsupported);
                }
                let auth = login(proxy, secret)?;
                let mut control = dial(proxy)?;
                let peer = control.peer_addr().map_err(|_| Failure::Connect)?;
                let Endpoint::Ip(relay) = socks_udp_with_auth(&mut control, peer.is_ipv6(), auth)?
                else {
                    return Err(Failure::Unsupported);
                };
                let local = if relay.is_ipv4() {
                    "0.0.0.0:0"
                } else {
                    "[::]:0"
                };
                let socket = UdpSocket::bind(local).map_err(|_| Failure::Connect)?;
                socket.connect(relay).map_err(|_| Failure::Connect)?;
                Ok(Association {
                    tunnel: self
                        .transfers
                        .register(&self.app_key, control, Some(socket)),
                    relay,
                    target: self.target.clone(),
                })
            },
            original,
        )
    }
}

/// Each association belongs to one original socket and destination.
pub struct Association {
    tunnel: Tunnel,
    relay: SocketAddr,
    target: Endpoint,
}

impl Association {
    pub fn send(&self, payload: &[u8]) -> Result<(), Failure> {
        let data = udp_frame(&self.target, payload)?;
        let sent = self
            .tunnel
            .datagram(|socket| socket.send(&data))
            .map_err(|_| Failure::Sent)?;
        if sent != data.len() {
            return Err(Failure::Sent);
        }
        Ok(())
    }
    pub fn receive(&self, timeout: Duration) -> Result<Vec<u8>, Failure> {
        let mut data = vec![0; 65535];
        // Winsock may leave a pending UDP receive asleep after shutdown.
        // Recheck ownership without extending the caller's original deadline.
        let started = Instant::now();
        loop {
            let left = timeout.saturating_sub(started.elapsed());
            if left.is_zero() {
                return Err(Failure::NoReply);
            }
            match self.tunnel.datagram(|socket| {
                socket.set_read_timeout(Some(left.min(Duration::from_millis(100))))?;
                socket.recv_from(&mut data)
            }) {
                Ok((n, peer)) => {
                    return Ok(udp_reply(&data[..n], peer, self.relay, &self.target)?.to_vec());
                }
                Err(e)
                    if matches!(
                        e.kind(),
                        std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue;
                }
                Err(_) => return Err(Failure::NoReply),
            }
        }
    }
}
