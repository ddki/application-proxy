//! Lifetime of the resources owned by one desktop session.
use crate::storage::Problem;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseReason {
    Confirmed(Instant),
    ComponentLost,
    ControllerLost,
}

/// Stop accepting requests on the first call. Report the number of existing
/// flows only after verifying removal of all rules and listeners. A forced
/// release must close those flows too. An unknown result is an error.
pub type ReleaseHandler =
    Box<dyn FnMut(ReleaseReason, Instant, bool) -> Result<usize, Problem> + Send>;

#[derive(Default)]
pub struct Resources {
    pub release: Option<ReleaseHandler>,
    deadline: Option<Instant>,
    fallback_armed: bool,
    release_verified: bool,
}

impl Resources {
    pub(crate) fn begin_exit(&mut self, start: Instant) -> Instant {
        *self.deadline.get_or_insert(start + Duration::from_secs(30))
    }

    // Keep one deadline wake-up even if the user retries repeatedly.
    pub(crate) fn arm_fallback(&mut self, now: Instant) -> Option<Instant> {
        let end = self
            .deadline
            .filter(|end| *end > now && !self.fallback_armed)?;
        self.fallback_armed = true;
        Some(end)
    }

    pub(crate) fn released(&self) -> bool {
        self.release_verified && self.release.is_none()
    }

    pub(crate) fn remaining(&self, now: Instant) -> Duration {
        self.deadline
            .map_or(Duration::ZERO, |end| end.saturating_duration_since(now))
    }

    pub fn stop(&mut self, reason: ReleaseReason, now: Instant) -> Result<Duration, Problem> {
        let deadline = match reason {
            ReleaseReason::Confirmed(start) => self.begin_exit(start),
            ReleaseReason::ComponentLost | ReleaseReason::ControllerLost => {
                self.deadline = Some(now);
                now
            }
        };
        let remaining = deadline.saturating_duration_since(now);
        let Some(release) = self.release.as_mut() else {
            return Ok(Duration::ZERO);
        };
        match release(reason, deadline, remaining.is_zero())? {
            0 => {
                self.release_verified = true;
                self.release = None;
                Ok(Duration::ZERO)
            }
            _ if remaining.is_zero() => Err(Problem::ReleaseFailed),
            _ => Ok(remaining),
        }
    }
}

// Native boundary. The authenticated controller supplies the OS identity.
// None of these inputs is deserializable from the webview.
use crate::forward::{Receipt, Routes};
use proxy_core::upstream::Endpoint;
use proxy_core::{
    failure::{Action, Failure, decide},
    identity::{Instance, Parent, Process},
    model::{Config, Policy, Proxy},
    outcome::{Category, Observation, Outcomes, ResultKind},
};
use serde::Serialize;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

/// Compare the first argument (the confirmed generation, initially zero)
/// with the authenticated session's generation before replacing its rules.
/// Rejected proposals consume a number, so generations need not be contiguous.
/// A mismatch must return the actual state without changing it.
pub type ApplyHandler = Box<dyn FnMut(u64, &Readback) -> Result<Readback, Problem> + Send>;

pub type InspectHandler = Box<dyn Fn() -> Result<Vec<Process>, Problem> + Send>;

pub struct Adapter {
    pub controller: Instance,
    /// An authenticated native status read. Verify the caller and authorization
    /// on the OS side. Never take the expected state as input or echo it back.
    pub readback: Box<dyn Fn() -> Result<Readback, LossReason> + Send>,
    /// Read-only native inventory. Never populated from an IPC request.
    pub inspect: InspectHandler,
    pub installer: RuleInstaller,
}

impl Adapter {
    pub(crate) fn processes(&self) -> Result<Vec<Process>, Problem> {
        let mut processes = (self.inspect)().map_err(|_| Problem::AttributionUnavailable)?;
        if processes.iter().any(|p| !p.id().is_identified()) {
            return Err(Problem::AttributionUnavailable);
        }
        processes.retain(|p| p.id().user == self.controller.user && p.id() != &self.controller);
        // Historical ancestors may share a recycled PID with a live process.
        // The same complete instance must always have one path and one parent.
        let mut lineage = HashMap::new();
        let mut seen = std::collections::HashSet::new();
        for process in &processes {
            let id = process.id();
            if id.boot != self.controller.boot
                || id.pid == self.controller.pid
                || !seen.insert(id.pid)
            {
                return Err(Problem::AttributionUnavailable);
            }
            let mut current = process;
            loop {
                let parent = match current.parent() {
                    Parent::Root => None,
                    Parent::Known(p) => Some(p),
                    Parent::Unknown => return Err(Problem::AttributionUnavailable),
                };
                let origin = (current.app_key(), parent.map(Process::id));
                if !current.is_identified()
                    || lineage
                        .insert(current.id(), origin)
                        .is_some_and(|prior| prior != origin)
                {
                    return Err(Problem::AttributionUnavailable);
                }
                let Some(next) = parent else { break };
                current = next;
            }
        }
        // Process enumeration order is unrelated to a change of ownership.
        processes.sort_unstable_by_key(|p| p.id().pid);
        Ok(processes)
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Readback {
    pub controller: Instance,
    pub session_id: String,
    pub generation: u64,
    pub applied: Config,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LossReason {
    ComponentLost,
    AttributionUnavailable,
    Unknown,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loss {
    pub rule_ids: Vec<String>,
    pub reason: LossReason,
    pub cleanup_pending: bool,
}

pub(crate) struct Live {
    pub confirmed: Readback,
    scope: Arc<()>,
    outcomes: Outcomes,
    instances: HashMap<Instance, InstanceInfo>,
    // Within this generation the user and boot are fixed. Keep only these
    // keys, never the executable, request or outcome of an exited instance.
    retired: HashSet<(u32, u64)>,
    last_event: u64,
}

struct InstanceInfo {
    id: String,
    rule: String,
    name: String,
    inherited: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Effective {
    rule_id: String,
    proxy: Proxy,
    on_failure: Policy,
    instances: Vec<InstanceView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct InstanceView {
    id: String,
    name: String,
    inherited: bool,
    tcp: Option<ResultKind>,
    udp: Option<ResultKind>,
    dns: Option<ResultKind>,
}

impl Live {
    pub fn new(confirmed: Readback) -> Self {
        Self {
            outcomes: Outcomes::new(confirmed.generation),
            confirmed,
            scope: Arc::new(()),
            instances: HashMap::new(),
            retired: HashSet::new(),
            last_event: 0,
        }
    }

    pub fn routes(&self) -> Result<Routes<'_>, Failure> {
        let r = &self.confirmed;
        let mut routes = Routes::confirmed(&r.applied, &r.controller, r.generation)?;
        routes.scope = self.scope.clone();
        routes.retired = Some(&self.retired);
        Ok(routes)
    }

    // The native event stream is ordered within a generation. Ignore any
    // delayed event after a process retires or its rule is replaced.
    pub fn observe(&mut self, receipt: Receipt, sequence: u64, result: ResultKind) -> bool {
        if sequence <= self.last_event
            || !Arc::ptr_eq(&self.scope, &receipt.scope)
            || self
                .retired
                .contains(&(receipt.instance.pid, receipt.instance.birth))
        {
            return false;
        }
        let Some(rule) = self
            .confirmed
            .applied
            .rules
            .iter()
            .find(|r| r.id == receipt.rule)
        else {
            return false;
        };
        match result {
            ResultKind::Proxied => {}
            ResultKind::Blocked(f) if decide(rule.on_failure, f) == Action::Block => {}
            ResultKind::Restored(f) if decide(rule.on_failure, f) == Action::RestoreOnce => {}
            _ => return false,
        }
        let info = self
            .instances
            .entry(receipt.instance.clone())
            .or_insert_with(|| InstanceInfo {
                id: uuid::Uuid::new_v4().to_string(),
                rule: receipt.rule.clone(),
                name: std::path::Path::new(&receipt.app_key)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.chars().any(char::is_control))
                    .unwrap_or("应用")
                    .to_owned(),
                inherited: receipt.inherited,
            });
        if info.rule != receipt.rule || info.inherited != receipt.inherited {
            return false;
        }
        self.last_event = sequence;
        self.outcomes.record(Observation {
            generation: self.confirmed.generation,
            sequence,
            instance: receipt.instance,
            rule_id: receipt.rule,
            category: receipt.category,
            result,
        })
    }

    pub fn retire(&mut self, generation: u64, sequence: u64, process: &Instance) -> bool {
        if self.confirmed.generation != generation
            || sequence <= self.last_event
            || !process.is_identified()
            || process.pid == self.confirmed.controller.pid
            || self.confirmed.controller.user != process.user
            || self.confirmed.controller.boot != process.boot
            || !self.retired.insert((process.pid, process.birth))
        {
            return false;
        }
        self.last_event = sequence;
        self.outcomes.retire(process);
        self.instances.remove(process).is_some()
    }

    pub fn effective(&self) -> Vec<Effective> {
        let mut by_rule = HashMap::<&str, Vec<InstanceView>>::new();
        for (process, info) in &self.instances {
            let get = |category| self.outcomes.get(process, &info.rule, category);
            by_rule.entry(&info.rule).or_default().push(InstanceView {
                id: info.id.clone(),
                name: info.name.clone(),
                inherited: info.inherited,
                tcp: get(Category::Tcp),
                udp: get(Category::Udp),
                dns: get(Category::Dns),
            });
        }
        let config = &self.confirmed.applied;
        let proxies: HashMap<_, _> = config.proxies.iter().map(|p| (&p.id, p)).collect();
        config
            .rules
            .iter()
            .map(|rule| {
                let mut instances = by_rule.remove(rule.id.as_str()).unwrap_or_default();
                instances.sort_by(|a, b| a.id.cmp(&b.id));
                Effective {
                    rule_id: rule.id.clone(),
                    proxy: proxies[&rule.proxy_id].clone(),
                    on_failure: rule.on_failure,
                    instances,
                }
            })
            .collect()
    }
}

/// Native flow providers do not need a listener. For platforms that do,
/// the session owns the sockets and the verifier for their entire lifetime.
pub enum RuleInstaller {
    Native(ApplyHandler),
    Loopback(TcpIntake),
}

impl RuleInstaller {
    pub(crate) fn apply(&mut self, expected: u64, request: &Readback) -> Result<Readback, Problem> {
        match self {
            Self::Native(apply) => apply(expected, request),
            Self::Loopback(receiver) => receiver.apply(expected, request),
        }
    }
}

pub type TcpInstallHandler =
    Box<dyn FnMut(u64, &Readback, Option<[SocketAddr; 2]>) -> Result<Readback, Problem> + Send>;
pub type RedirectHandler = Box<dyn Fn(&TcpStream) -> Result<Redirect, Failure> + Send>;

pub struct TcpIntake {
    listeners: Option<[TcpListener; 2]>,
    authorize: Box<dyn FnMut() -> Result<(), Problem> + Send>,
    install: TcpInstallHandler,
    identify: RedirectHandler,
}

/// Obtained from the native redirect context for this exact accepted socket.
/// Never derive these values from the local peer's address or payload.
pub struct Redirect {
    pub session_id: String,
    pub generation: u64,
    pub process: Process,
    pub target: Endpoint,
}

impl TcpIntake {
    fn bind(ports: [u16; 2]) -> Result<[TcpListener; 2], Problem> {
        let bind = |addr: SocketAddr| {
            let socket = TcpListener::bind(addr)?;
            socket.set_nonblocking(true)?;
            Ok::<_, std::io::Error>(socket)
        };
        // Dropping the first socket rolls back a failed second bind.
        let v4 = bind((Ipv4Addr::LOCALHOST, ports[0]).into())
            .map_err(|_| Problem::ListenerUnavailable)?;
        let v6 = bind((Ipv6Addr::LOCALHOST, ports[1]).into())
            .map_err(|_| Problem::ListenerUnavailable)?;
        Ok([v4, v6])
    }

    pub fn new(
        authorize: Box<dyn FnMut() -> Result<(), Problem> + Send>,
        install: TcpInstallHandler,
        identify: RedirectHandler,
    ) -> Self {
        Self {
            listeners: None,
            authorize,
            install,
            identify,
        }
    }

    fn apply(&mut self, expected: u64, request: &Readback) -> Result<Readback, Problem> {
        if request.applied.rules.is_empty() {
            let actual = (self.install)(expected, request, None)?;
            if &actual == request {
                self.stop();
            }
            return Ok(actual);
        }
        // Never publish a newly bound pair before native confirmation.
        let staged = if self.listeners.is_none() {
            (self.authorize)()?;
            Some(Self::bind([0, 0])?)
        } else {
            None
        };
        let pair = staged
            .as_ref()
            .or(self.listeners.as_ref())
            .ok_or(Problem::ListenerUnavailable)?;
        let [a, b] = pair.each_ref().map(TcpListener::local_addr);
        let addresses = [
            a.map_err(|_| Problem::ListenerUnavailable)?,
            b.map_err(|_| Problem::ListenerUnavailable)?,
        ];
        let actual = (self.install)(expected, request, Some(addresses))?;
        if &actual == request && staged.is_some() {
            self.listeners = staged;
        }
        Ok(actual)
    }

    pub(crate) fn stop(&mut self) {
        self.listeners = None;
    }

    pub(crate) fn try_accept(&self) -> Result<Option<(TcpStream, Redirect)>, Failure> {
        let Some(pair) = &self.listeners else {
            return Ok(None);
        };
        for listener in pair {
            let (stream, peer) = match listener.accept() {
                Ok(connection) => connection,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(_) => return Err(Failure::Lost),
            };
            if !peer.ip().is_loopback() {
                return Err(Failure::Unauthorized);
            }
            let proof = (self.identify)(&stream)?;
            stream.set_nonblocking(false).map_err(|_| Failure::Lost)?;
            return Ok(Some((stream, proof)));
        }
        Ok(None)
    }
}

#[test]
fn occupied_second_port_releases_first_listener() {
    let busy = TcpListener::bind((Ipv6Addr::LOCALHOST, 0)).unwrap();
    let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap();
    assert!(matches!(
        TcpIntake::bind([free.port(), busy.local_addr().unwrap().port()]),
        Err(Problem::ListenerUnavailable)
    ));
    TcpListener::bind(free).unwrap();
}

impl Drop for Resources {
    fn drop(&mut self) {
        if self.release.is_some() {
            let _ = self.stop(ReleaseReason::ControllerLost, Instant::now());
        }
    }
}
