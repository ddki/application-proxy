use crate::{
    forward::{BoundPassword, Receipt, Routes},
    platform::{
        Adapter, Effective, Live, Loss, LossReason, Readback, ReleaseReason, Resources,
        RuleInstaller,
    },
    selection::Selection,
    storage::{Problem, Store},
    transfers::Transfers,
    vault::{self, Intent, Password, Vault},
};
use proxy_core::{
    changes::Impact,
    failure::Failure,
    identity::{Instance, Process},
    model::{Auth, Config, Error, Kind, Policy, Proxy, Rule},
    outcome::ResultKind,
};
use std::{
    path::Path,
    sync::Mutex,
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Proxy {
        id: Option<String>,
        name: String,
        kind: Kind,
        host: String,
        port: u16,
        auth: Auth,
    },
    Rule {
        id: Option<String>,
        selection_ids: Vec<String>,
        proxy_id: String,
        on_failure: Policy,
    },
    AddEntry {
        app_key: String,
        proxy_id: String,
        on_failure: Policy,
    },
    SelectRule {
        id: String,
    },
    Enable {
        id: String,
        enabled: bool,
    },
    DeleteRule {
        id: String,
    },
    DeleteProxy {
        id: String,
    },
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(flatten)]
    config: Config,
    shortcuts: Vec<crate::launcher::Shortcut>,
    session_id: String,
    sequence: u64,
    generation: Option<u64>,
    can_enable: bool,
    vault_available: bool,
    credential_cleanup_pending: bool,
    credentials: std::collections::BTreeMap<String, vault::Status>,
    failed_rules: Vec<String>,
    effective: Vec<Effective>,
    protection_lost: Option<Loss>,
}

struct Pending {
    token: String,
    change: Change,
    intent: Intent,
    impact: Impact,
}

pub struct Session {
    adapter: Option<Adapter>,
    failed_rules: std::collections::BTreeSet<String>,
    live: Option<Live>,
    loss: Option<Loss>,
    next_generation: u64,
    session_id: String,
    sequence: u64,
    store: Store,
    selections: std::collections::HashMap<String, Selection>,
    pending: Option<Pending>,
    vault: Vault,
    transfers: Transfers,
    draining: bool,
}

#[derive(Default)]
pub struct Desktop(pub Mutex<Owner>);

#[derive(Default, PartialEq, Debug)]
pub(crate) enum Exit {
    #[default]
    Idle,
    Requested(String),
    Shown(String),
    Native,
    Exiting,
    Retry(Instant),
}

#[derive(Default)]
pub struct Owner {
    pub session: Option<Session>,
    pub resources: Resources,
    pub(crate) exit: Exit,
}

impl Owner {
    pub fn attach(
        &mut self,
        adapter: Adapter,
        release: crate::platform::ReleaseHandler,
    ) -> Result<(), Problem> {
        self.writable()?
            .as_mut()
            .ok_or(Problem::StorageFailed)?
            .attach(adapter)?;
        self.resources.release = Some(release);
        Ok(())
    }

    fn closing(&self) -> bool {
        matches!(self.exit, Exit::Exiting | Exit::Retry(_))
    }

    pub fn writable(&mut self) -> Result<&mut Option<Session>, Problem> {
        if !matches!(self.exit, Exit::Idle) {
            return Err(if self.closing() {
                Problem::ReleaseFailed
            } else {
                Problem::Busy
            });
        }
        Ok(&mut self.session)
    }

    pub fn readable(&mut self) -> Result<Option<&Session>, Problem> {
        if self.closing() {
            return Err(Problem::ReleaseFailed);
        }
        if let Some(session) = self.session.as_mut()
            && session.reconcile().is_err()
        {
            // A failed release stays visible in the snapshot. Further reads
            // must not replay it in place of an explicit cleanup retry.
            let _ = self.retry_cleanup();
        }
        Ok(self.session.as_ref())
    }

    pub fn lost(
        &mut self,
        session_id: &str,
        generation: u64,
        reason: LossReason,
    ) -> Result<(), Problem> {
        let closing = self.closing();
        let session = self.session.as_mut().ok_or(Problem::StaleRevision)?;
        if session.session_id != session_id || session.generation() != Some(generation) {
            return Err(Problem::StaleRevision);
        }
        session.invalidate(reason, None);
        if closing {
            let local = session.transfers.close_all();
            if self.resources.release.is_none() {
                return Err(Problem::ReleaseFailed);
            }
            self.resources
                .stop(ReleaseReason::ComponentLost, Instant::now())?;
            local?;
            self.session.take();
            return Ok(());
        }
        self.retry_cleanup()
    }

    pub fn retry_cleanup(&mut self) -> Result<(), Problem> {
        let closing = self.closing();
        let session = self.session.as_mut().ok_or(Problem::StaleRevision)?;
        let Some(loss) = session.loss.as_mut().filter(|l| l.cleanup_pending) else {
            return Ok(());
        };
        let local = session.transfers.close_all();
        if closing || (self.resources.release.is_none() && !self.resources.released()) {
            return Err(Problem::ReleaseFailed);
        }
        self.resources
            .stop(ReleaseReason::ComponentLost, Instant::now())?;
        local?;
        self.resources = Resources::default();
        loss.cleanup_pending = false;
        session.sequence += 1;
        Ok(())
    }

    pub(crate) fn wait_for_retry(&mut self, start: Instant, now: Instant) -> Option<Instant> {
        self.exit = Exit::Retry(start);
        self.resources.arm_fallback(now)
    }

    pub(crate) fn expire_retry(&mut self, start: Instant, now: Instant) {
        if self.exit == Exit::Retry(start) && self.resources.remaining(now).is_zero() {
            // Enforce the cutoff. The window stays open until the user retries.
            let _ = self.shutdown(start, now);
            self.exit = Exit::Retry(start);
        }
    }

    pub fn shutdown(&mut self, confirmed: Instant, now: Instant) -> Result<Duration, Problem> {
        self.exit = Exit::Exiting;
        if let Some(session) = self.session.as_mut() {
            session.draining = true;
            if let Some(Adapter {
                installer: RuleInstaller::Loopback(receiver),
                ..
            }) = &mut session.adapter
            {
                receiver.stop();
            }
        }
        let missing = self.resources.release.is_none()
            && !self.resources.released()
            && self.session.as_ref().is_some_and(|s| {
                s.loss.as_ref().is_some_and(|loss| loss.cleanup_pending)
                    || s.live
                        .as_ref()
                        .is_some_and(|l| !l.confirmed.applied.rules.is_empty())
            });
        let native = if missing {
            self.resources.begin_exit(confirmed);
            Err(Problem::ReleaseFailed)
        } else {
            self.resources
                .stop(ReleaseReason::Confirmed(confirmed), now)
        };
        let left = self.resources.remaining(now);
        if let Some(session) = self.session.as_mut() {
            if matches!(native, Ok(Duration::ZERO)) {
                // Native intake and listeners are gone. A previously disabled
                // rule may still own live tunnels on the desktop side.
                session.live = None;
                session.adapter = None;
                session.loss = None;
            }
            if left.is_zero() {
                session.transfers.close_all()?;
            }
            if !session.transfers.is_empty() {
                return native.map(|_| left);
            }
        }
        let remaining = native?;
        if remaining.is_zero() {
            self.session.take();
        }
        Ok(remaining)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.transfers.close_all();
    }
}

impl Problem {
    fn is_preparation_failure(&self) -> bool {
        matches!(
            self,
            Self::PermissionDenied | Self::ListenerUnavailable | Self::Unsupported
        )
    }
}

impl Session {
    pub fn open(dir: &Path) -> Result<Self, Problem> {
        Ok(Self {
            store: Store::open(dir)?,
            adapter: None,
            failed_rules: Default::default(),
            live: None,
            loss: None,
            next_generation: 0,
            session_id: uuid::Uuid::new_v4().to_string(),
            sequence: 0,
            selections: Default::default(),
            pending: None,
            vault: Vault::default(),
            transfers: Transfers::default(),
            draining: false,
        })
    }

    /// The OS credential store is scoped to the signed-in desktop account.
    /// No network adapter is required to edit credentials for launch-only rules.
    pub(crate) fn open_desktop(dir: &Path) -> Result<Self, Problem> {
        let mut session = Self::open(dir)?;
        let root = dunce::canonicalize(dir).map_err(|_| Problem::StorageFailed)?;
        session
            .vault
            .bind(root.to_str().ok_or(Problem::StorageFailed)?)?;
        // Keep session-only login available if the native store is locked.
        let _ = session.connect_native_vault();
        Ok(session)
    }

    fn attach(&mut self, adapter: Adapter) -> Result<(), Problem> {
        if self.adapter.is_some()
            || self.live.is_some()
            || self.loss.as_ref().is_some_and(|l| l.cleanup_pending)
        {
            return Err(Problem::StaleRevision);
        }
        if !adapter.controller.is_identified() {
            return Err(Problem::AttributionUnavailable);
        }
        let initial = (adapter.readback)().map_err(|_| Problem::AttributionUnavailable)?;
        if !self.matches_confirmed(&initial, &adapter.controller) {
            return Err(Problem::ReleaseFailed);
        }
        self.vault.bind(&adapter.controller.user)?;
        self.adapter = Some(adapter);
        self.sequence += 1;
        Ok(())
    }

    fn matches_confirmed(&self, actual: &Readback, controller: &Instance) -> bool {
        actual.session_id == self.session_id
            && &actual.controller == controller
            && self.live.as_ref().map_or_else(
                || actual.generation == 0 && actual.applied == Config::default(),
                |live| actual == &live.confirmed,
            )
    }

    fn reconcile(&mut self) -> Result<(), Problem> {
        let Some(adapter) = &self.adapter else {
            return Ok(());
        };
        let reason = match (adapter.readback)() {
            Ok(current) if self.matches_confirmed(&current, &adapter.controller) => return Ok(()),
            Ok(_) => LossReason::Unknown,
            Err(reason) => reason,
        };
        self.invalidate(reason, None);
        Err(Problem::ApplyFailed)
    }

    /// Called by the trusted controller only after its identity has been verified.
    pub fn connect_native_vault(&mut self) -> Result<(), Problem> {
        if !self.vault.is_bound() || self.draining {
            return Err(Problem::AttributionUnavailable);
        }
        let native = crate::native_vault::NativeVault::open(self.store.credential_journal())?;
        self.connect_vault(Box::new(native))
    }

    pub fn connect_vault(&mut self, backend: Box<dyn vault::LocalStore>) -> Result<(), Problem> {
        if !self.vault.is_bound() || self.draining {
            return Err(Problem::AttributionUnavailable);
        }
        self.vault
            .connect(backend, &self.store.config, &self.store.references)?;
        self.sequence += 1;
        Ok(())
    }

    pub fn retry_credentials(&mut self) -> Result<(), Problem> {
        self.vault.retry();
        self.sequence += 1;
        if self.vault.cleanup_pending() {
            Err(Problem::VaultUnavailable)
        } else {
            Ok(())
        }
    }

    pub fn password_for(&self, generation: u64, proxy: &Proxy) -> Option<BoundPassword<'_>> {
        let current = &self.live.as_ref()?.confirmed;
        if current.generation != generation || !current.applied.proxies.contains(proxy) {
            return None;
        }
        self.vault.get(proxy)
    }

    pub fn config(&self) -> &Config {
        &self.store.config
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            config: self.config().clone(),
            shortcuts: self.store.shortcuts.clone(),
            session_id: self.session_id.clone(),
            sequence: self.sequence,
            generation: self.generation(),
            can_enable: self.adapter.is_some(),
            vault_available: self.vault.available(),
            credential_cleanup_pending: self.vault.cleanup_pending(),
            credentials: self.vault.status(self.config(), &self.store.references),
            failed_rules: self.failed_rules.iter().cloned().collect(),
            effective: self.live.as_ref().map(Live::effective).unwrap_or_default(),
            protection_lost: self.loss.clone(),
        }
    }

    /// Only the native adapter may call this after authenticating the
    /// controller and obtaining consent. The callback must return actual
    /// readback, including the old set if an update was rolled back.
    pub(crate) fn switch(
        &mut self,
        controller: &Instance,
        revision: u64,
        expected: Option<u64>,
        id: &str,
        enabled: bool,
        apply: impl FnOnce(u64, &Readback) -> Result<Readback, Problem>,
    ) -> Result<(), Problem> {
        if revision != self.config().revision
            || expected != self.generation()
            || self
                .live
                .as_ref()
                .is_some_and(|l| &l.confirmed.controller != controller)
        {
            return Err(Problem::StaleRevision);
        }
        if !controller.is_identified() {
            return Err(Problem::AttributionUnavailable);
        }
        if self.loss.as_ref().is_some_and(|l| l.cleanup_pending) {
            return Err(Problem::ReleaseFailed);
        }
        let rule = self
            .config()
            .rules
            .iter()
            .find(|r| r.id == id)
            .ok_or(Error::MissingRule)?;
        if enabled && !rule.selected {
            return Err(Error::NotCurrent.into());
        }
        let mut ids: std::collections::HashSet<&str> = self
            .live
            .iter()
            .flat_map(|l| &l.confirmed.applied.rules)
            .map(|r| r.id.as_str())
            .collect();
        if ids.contains(id) == enabled {
            return Ok(());
        }
        if enabled {
            self.check_rule(revision, id)?;
            if self.config().proxies.iter().any(|p| {
                p.id == rule.proxy_id && p.auth != Auth::None && self.vault.get(p).is_none()
            }) {
                return Err(Problem::CredentialRequired);
            }
            let app_key = rule.app.app_key.clone();
            let same_app: Vec<String> = self
                .config()
                .rules
                .iter()
                .filter(|r| r.app.app_key == app_key && r.id != id)
                .map(|r| r.id.clone())
                .collect();
            for other in same_app {
                ids.remove(other.as_str());
            }
            ids.insert(id);
        } else {
            ids.remove(id);
        }
        let mut applied = self.config().clone();
        applied.rules.retain(|r| ids.contains(r.id.as_str()));
        let proxies: std::collections::HashSet<_> =
            applied.rules.iter().map(|r| &r.proxy_id).collect();
        applied.proxies.retain(|p| proxies.contains(&p.id));
        self.next_generation += 1;
        let request = Readback {
            session_id: self.session_id.clone(),
            controller: controller.clone(),
            generation: self.next_generation,
            applied,
        };
        self.pending = None;
        let actual = apply(expected.unwrap_or(0), &request);
        match actual {
            Ok(actual) if actual == request => {
                self.live = Some(Live::new(actual));
                self.failed_rules.remove(id);
                if let Some(loss) = &mut self.loss {
                    loss.rule_ids.retain(|lost| lost != id);
                    if loss.rule_ids.is_empty() {
                        self.loss = None;
                    }
                }
                self.sequence += 1;
                Ok(())
            }
            // set_enabled restores the adapter before independently checking
            // that a preparation error left the previous state unchanged.
            Err(problem) if problem.is_preparation_failure() => Err(problem),
            Ok(actual) if self.matches_confirmed(&actual, controller) => {
                if enabled && self.failed_rules.insert(id.to_owned()) {
                    self.sequence += 1;
                }
                Err(Problem::ApplyFailed)
            }
            _ => {
                self.invalidate(LossReason::Unknown, Some(id));
                Err(Problem::ApplyFailed)
            }
        }
    }

    fn generation(&self) -> Option<u64> {
        self.live.as_ref().map(|l| l.confirmed.generation)
    }

    /// Nonblocking native intake. The verifier is fixed at attachment and
    /// cannot be selected or replaced by a client connecting to the port.
    pub fn try_accept_tcp(&self) -> Result<Option<crate::forward::IncomingTcp<'_>>, Failure> {
        let Some(Adapter {
            installer: RuleInstaller::Loopback(receiver),
            ..
        }) = &self.adapter
        else {
            return Ok(None);
        };
        let Some((stream, proof)) = receiver.try_accept()? else {
            return Ok(None);
        };
        if self.session_id != proof.session_id || self.generation() != Some(proof.generation) {
            return Err(Failure::Unauthorized);
        }
        let routes = self.routes()?;
        let flow = routes.select(
            &proof.process,
            proxy_core::outcome::Category::Tcp,
            &proof.target,
        )?;
        if flow.source().is_none() {
            return Err(Failure::Unauthorized);
        }
        // Track both ends of the relay so an idle local read cannot outlive
        // controller loss or the confirmed exit deadline.
        let inbound = self
            .transfers
            .register(proof.process.app_key(), stream, None);
        Ok(Some(crate::forward::IncomingTcp {
            client: inbound,
            flow,
        }))
    }

    pub fn routes(&self) -> Result<Routes<'_>, Failure> {
        if self.draining {
            return Err(Failure::Lost);
        }
        let mut routes = self.live.as_ref().ok_or(Failure::Lost)?.routes()?;
        routes.transfers = self.transfers.clone();
        Ok(routes)
    }

    pub fn observe(&mut self, receipt: Receipt, sequence: u64, result: ResultKind) -> bool {
        let updated = self
            .live
            .as_mut()
            .is_some_and(|l| l.observe(receipt, sequence, result));
        self.sequence += u64::from(updated);
        updated
    }

    pub fn retire(
        &mut self,
        session_id: &str,
        generation: u64,
        sequence: u64,
        process: &Instance,
    ) -> bool {
        let updated = self.session_id == session_id
            && self
                .live
                .as_mut()
                .is_some_and(|l| l.retire(generation, sequence, process));
        self.sequence += u64::from(updated);
        updated
    }

    fn invalidate(&mut self, reason: LossReason, additional: Option<&str>) {
        self.adapter = None;
        let mut rule_ids = self.loss.take().map(|l| l.rule_ids).unwrap_or_default();
        if let Some(live) = self.live.take() {
            rule_ids.extend(live.confirmed.applied.rules.into_iter().map(|r| r.id));
        }
        if let Some(id) = additional {
            rule_ids.push(id.to_owned());
        }
        rule_ids.sort();
        rule_ids.dedup();
        self.pending = None;
        self.loss = Some(Loss {
            rule_ids,
            reason,
            cleanup_pending: true,
        });
        self.sequence += 1;
    }

    fn ensure_activatable(config: &Config, vault: &Vault, rule: &Rule) -> Result<(), Problem> {
        Selection::program(&rule.app)?;
        let proxy = config
            .proxies
            .iter()
            .find(|p| p.id == rule.proxy_id)
            .ok_or(Error::MissingProxy)?;
        proxy.validate()?;
        if proxy.auth != Auth::None && vault.get(proxy).is_none() {
            return Err(Problem::CredentialRequired);
        }
        Ok(())
    }

    pub fn check_rule(&self, revision: u64, id: &str) -> Result<(), Problem> {
        if self.config().revision != revision {
            return Err(Problem::StaleRevision);
        }
        let rule = self
            .config()
            .rules
            .iter()
            .find(|r| r.id == id)
            .ok_or(Error::MissingRule)?;
        Selection::program(&rule.app)?;
        self.config()
            .proxies
            .iter()
            .find(|p| p.id == rule.proxy_id)
            .ok_or(Error::MissingProxy)?
            .validate()?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn launch_plan(
        &self,
        revision: u64,
        key: &str,
    ) -> Result<crate::launcher::Plan, Problem> {
        self.launch_plan_for(revision, key, None)
    }

    pub(crate) fn launch_plan_for(
        &self,
        revision: u64,
        key: &str,
        rule_id: Option<&str>,
    ) -> Result<crate::launcher::Plan, Problem> {
        if revision != self.config().revision {
            return Err(Problem::StaleRevision);
        }
        let rule = match rule_id {
            Some(id) => {
                let rule = self
                    .config()
                    .rules
                    .iter()
                    .find(|r| r.id == id && r.app.app_key == key)
                    .ok_or(Error::MissingRule)?;
                Some(rule)
            }
            None => self
                .config()
                .rules
                .iter()
                .find(|r| r.app.app_key == key && r.selected),
        };
        let app = rule
            .map(|r| &r.app)
            .or_else(|| {
                self.store
                    .shortcuts
                    .iter()
                    .find(|p| p.app.app_key == key)
                    .map(|p| &p.app)
            })
            .ok_or(Problem::MissingShortcut)?;
        let proxy = rule
            .map(|r| {
                self.config()
                    .proxies
                    .iter()
                    .find(|p| p.id == r.proxy_id)
                    .ok_or(Error::MissingProxy)
            })
            .transpose()?;
        crate::launcher::Plan::new(
            app,
            proxy,
            rule.is_some_and(|r| r.on_failure == Policy::Restore),
            &self.vault,
        )
    }

    pub(crate) fn update_shortcuts(
        &mut self,
        revision: u64,
        change: crate::launcher::ShortcutEdit,
    ) -> Result<(), Problem> {
        use crate::launcher::{Shortcut, ShortcutEdit};
        if revision != self.config().revision {
            return Err(Problem::StaleRevision);
        }
        let mut pins = self.store.shortcuts.clone();
        match change {
            ShortcutEdit::Add { selection_ids } => {
                if selection_ids.is_empty() {
                    return Err(Problem::InvalidSelection);
                }
                let selected: std::collections::HashMap<_, _> = self
                    .selections
                    .values()
                    .map(|item| (item.selection_id.as_str(), item))
                    .collect();
                for token in selection_ids {
                    let item = selected
                        .get(token.as_str())
                        .ok_or(Problem::InvalidSelection)?;
                    let app = item.recheck().map_err(|_| Problem::MissingSelection {
                        selection_id: token,
                    })?;
                    let rule_id = self
                        .config()
                        .selected_rule(&app.app_key)
                        .map(|rule| rule.id.clone());
                    pins.push(Shortcut {
                        app,
                        label: item.label.clone(),
                        rule_id,
                    });
                }
            }
            ShortcutEdit::Pin { rule_id } => {
                let rule = self
                    .config()
                    .rules
                    .iter()
                    .find(|r| r.id == rule_id)
                    .ok_or(Error::MissingRule)?;
                let app = Selection::verify(&rule.app).map_err(|_| Problem::MissingApp)?;
                let label = self
                    .selections
                    .get(&app.app_key)
                    .and_then(|s| s.label.clone());
                pins.push(Shortcut {
                    app,
                    label,
                    rule_id: Some(rule.id.clone()),
                });
            }
            ShortcutEdit::Remove { key } => {
                let index = pins
                    .iter()
                    .position(|p| p.key() == key)
                    .ok_or(Problem::MissingShortcut)?;
                pins.remove(index);
            }
        }
        let mut seen = std::collections::HashSet::new();
        pins.retain(|p| seen.insert(p.key()));
        let mut next = self.config().clone();
        next.revision += 1;
        let staged = self
            .store
            .stage_with_shortcuts(next, self.store.references.clone(), pins)?;
        self.store.publish(staged)?;
        self.sequence += 1;
        Ok(())
    }

    pub fn select(&mut self, paths: &[std::path::PathBuf]) -> Result<Vec<Selection>, Problem> {
        let items = paths
            .iter()
            .map(|path| Selection::new(path))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(self.remember(items))
    }

    pub fn remember(&mut self, items: Vec<Selection>) -> Vec<Selection> {
        let mut seen = std::collections::HashSet::new();
        let mut selected = Vec::new();
        for mut item in items {
            let key = item.app.app_key.clone();
            if !seen.insert(key.clone()) {
                continue;
            }
            if let Some(prior) = self.selections.get(&key) {
                item.selection_id = prior.selection_id.clone();
                if item.label.is_none() {
                    item.label.clone_from(&prior.label);
                }
            }
            self.selections.insert(key, item.clone());
            selected.push(item);
        }
        selected
    }

    // Publish a single generation for all affected rules. The old generation
    // remains authoritative unless every applied field was read back exactly.
    fn commit_active(
        &mut self,
        staged: crate::storage::Staged,
        update: Option<&vault::Update>,
        active_ids: &[String],
    ) -> Result<(), Problem> {
        let previous = self
            .live
            .as_ref()
            .ok_or(Problem::ApplyFailed)?
            .confirmed
            .clone();
        let enabled: std::collections::HashSet<&str> =
            active_ids.iter().map(String::as_str).collect();
        let mut applied = staged.config.clone();
        applied.rules.retain(|r| enabled.contains(r.id.as_str()));
        let referenced: std::collections::HashSet<_> =
            applied.rules.iter().map(|r| &r.proxy_id).collect();
        applied.proxies.retain(|p| referenced.contains(&p.id));
        if applied.proxies.iter().any(|p| {
            p.auth != Auth::None
                && !update
                    .and_then(|u| u.supplies(p))
                    .unwrap_or_else(|| self.vault.get(p).is_some())
        }) {
            return Err(Problem::CredentialRequired);
        }
        for rule in &applied.rules {
            if !previous.applied.rules.contains(rule) {
                Selection::verify(&rule.app).map_err(|_| Problem::MissingApp)?;
            }
        }
        let adapter = self.adapter.as_mut().ok_or(Problem::ApplyFailed)?;
        if adapter.controller != previous.controller {
            return Err(Problem::StaleRevision);
        }
        self.next_generation += 1;
        let proposal = Readback {
            generation: self.next_generation,
            applied,
            ..previous.clone()
        };
        match adapter.installer.apply(previous.generation, &proposal) {
            Ok(actual) if actual == proposal => {}
            Ok(actual) if actual == previous => return Err(Problem::ApplyFailed),
            Err(problem) if problem.is_preparation_failure() => {
                self.reconcile()?;
                return Err(problem);
            }
            _ => {
                self.invalidate(LossReason::Unknown, None);
                return Err(Problem::ApplyFailed);
            }
        }
        if self.store.publish(staged).is_err() {
            self.next_generation += 1;
            let revert = Readback {
                generation: self.next_generation,
                ..previous
            };
            match adapter.installer.apply(proposal.generation, &revert) {
                Ok(r) if r == revert => {
                    self.live = Some(Live::new(r));
                    self.sequence += 1;
                    return Err(Problem::RolledBack);
                }
                _ => {
                    self.invalidate(LossReason::Unknown, None);
                    return Err(Problem::ApplyFailed);
                }
            }
        }
        self.live = Some(Live::new(proposal));
        Ok(())
    }

    fn processes(&mut self) -> Result<Vec<Process>, Problem> {
        let result = self
            .adapter
            .as_ref()
            .ok_or(Problem::AttributionUnavailable)?
            .processes();
        if result.is_err()
            && self
                .live
                .as_ref()
                .is_some_and(|l| !l.confirmed.applied.rules.is_empty())
        {
            self.invalidate(LossReason::AttributionUnavailable, None);
        }
        result
    }

    fn review(
        &mut self,
        change: &Change,
        intent: Intent,
        mut impact: Impact,
        processes: &[Process],
        approved: Option<Impact>,
        may_restore: bool,
    ) -> Result<(), Problem> {
        let affected: std::collections::HashSet<_> = impact.instances.iter().collect();
        impact.locations.extend(
            processes
                .iter()
                .filter(|p| affected.contains(p.id()))
                .map(|p| p.app_key().to_owned()),
        );
        impact.locations.sort();
        impact.locations.dedup();
        if approved.as_ref() == Some(&impact) {
            return Ok(());
        }
        let confirmation = uuid::Uuid::new_v4().to_string();
        let affected = impact.locations.clone();
        self.pending = Some(Pending {
            token: confirmation.clone(),
            change: change.clone(),
            intent,
            impact,
        });
        Err(Problem::ConfirmationRequired {
            confirmation,
            affected,
            may_restore,
        })
    }

    fn set_enabled(
        &mut self,
        id: &str,
        enabled: bool,
        approved: Option<Impact>,
    ) -> Result<Config, Problem> {
        let rule = self
            .config()
            .rules
            .iter()
            .find(|r| r.id == id)
            .ok_or(Error::MissingRule)?;
        if enabled && !rule.selected {
            return Err(Error::NotCurrent.into());
        }
        if self.loss.as_ref().is_some_and(|l| l.cleanup_pending) {
            return Err(Problem::ReleaseFailed);
        }
        let active = self
            .live
            .as_ref()
            .is_some_and(|l| l.confirmed.applied.rules.iter().any(|r| r.id == id));
        if active == enabled {
            return Ok(self.config().clone());
        }
        if enabled {
            self.check_rule(self.config().revision, id)?;
        }
        let may_restore = !enabled || rule.on_failure == Policy::Restore;
        let processes = self.processes()?;
        let before: Vec<_> = self
            .live
            .iter()
            .flat_map(|l| &l.confirmed.applied.rules)
            .map(|r| r.id.as_str())
            .collect();
        let mut after = before.clone();
        if enabled {
            after.push(id);
        } else {
            after.retain(|r| *r != id);
        }
        let impact = Impact::between(self.config(), self.config(), &before, &after, &processes);
        self.review(
            &Change::Enable {
                id: id.to_owned(),
                enabled,
            },
            Intent::default(),
            impact,
            &processes,
            approved,
            may_restore,
        )?;
        let mut adapter = self.adapter.take().ok_or(Problem::AttributionUnavailable)?;
        let result = self.switch(
            &adapter.controller,
            self.config().revision,
            self.generation(),
            id,
            enabled,
            |expected, request| adapter.installer.apply(expected, request),
        );
        if !self.loss.as_ref().is_some_and(|l| l.cleanup_pending) {
            self.adapter = Some(adapter);
        }
        if result.as_ref().is_err_and(|e| e.is_preparation_failure()) {
            self.reconcile()?;
            if enabled && self.failed_rules.insert(id.to_owned()) {
                self.sequence += 1;
            }
        }
        result?;
        Ok(self.config().clone())
    }

    pub fn affected(&self) -> Vec<String> {
        let mut affected = std::collections::BTreeSet::new();
        affected.extend(self.transfers.affected());
        if let Some(live) = &self.live {
            if let Some(adapter) = &self.adapter
                && let Ok(processes) = adapter.processes()
                && let Ok(routes) = live.routes()
            {
                affected.extend(
                    processes
                        .iter()
                        .filter(|p| routes.matches(p))
                        .map(|p| p.app_key().to_owned()),
                );
            }
            affected.extend(
                live.confirmed
                    .applied
                    .rules
                    .iter()
                    .map(|r| r.app.location.clone()),
            );
        }
        if let Some(loss) = self.loss.as_ref().filter(|l| l.cleanup_pending) {
            affected.extend(
                self.config()
                    .rules
                    .iter()
                    .filter(|r| loss.rule_ids.contains(&r.id))
                    .map(|r| r.app.location.clone()),
            );
        }
        affected.into_iter().collect()
    }

    pub fn apply(
        &mut self,
        revision: u64,
        change: Change,
        confirmation: Option<String>,
    ) -> Result<Config, Problem> {
        self.apply_edit(revision, change, confirmation, Intent::default(), None)
    }

    pub fn apply_edit(
        &mut self,
        revision: u64,
        change: Change,
        confirmation: Option<String>,
        intent: Intent,
        password: Option<Password>,
    ) -> Result<Config, Problem> {
        self.reconcile()?;
        let previous = self.pending.take();
        if (password.is_some() || intent != Intent::default())
            && (!matches!(change, Change::Proxy { .. }) || !self.vault.is_bound())
        {
            return Err(Problem::AttributionUnavailable);
        }
        if password.is_some() != (intent.action == vault::Action::Replace) {
            return Err(Problem::InvalidPassword);
        }
        if self.config().revision != revision {
            return Err(Problem::StaleRevision);
        }
        let approved = if let Some(token) = confirmation {
            let pending = previous.ok_or(Problem::StaleRevision)?;
            if pending.token != token || pending.change != change || pending.intent != intent {
                return Err(Problem::StaleRevision);
            }
            Some(pending.impact)
        } else {
            None
        };
        let mut next = self.config().clone();
        next.revision += 1;
        let mut may_restore = false;
        let mut edited_proxy = None;
        let mut promoted: Option<Rule> = None;
        let mut removed_rule: Option<Rule> = None;
        match &change {
            Change::Enable { id, enabled } => return self.set_enabled(id, *enabled, approved),
            Change::Proxy {
                id,
                name,
                kind,
                host,
                port,
                auth,
            } => {
                if id
                    .as_ref()
                    .is_some_and(|key| !next.proxies.iter().any(|p| &p.id == key))
                {
                    return Err(Error::MissingProxy.into());
                }
                let proxy = Proxy {
                    id: id
                        .clone()
                        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                    name: name.clone(),
                    kind: *kind,
                    host: host.clone(),
                    port: *port,
                    auth: auth.clone(),
                };
                edited_proxy = Some(proxy.id.clone());
                next.put_proxy(proxy)?;
            }
            Change::Rule {
                id,
                selection_ids,
                proxy_id,
                on_failure,
            } => {
                may_restore = *on_failure == Policy::Restore;
                if id.is_some() && selection_ids.len() > 1 {
                    return Err(Problem::InvalidSelection);
                }
                if selection_ids.is_empty() {
                    let rule_id = id.as_ref().ok_or(Problem::InvalidSelection)?;
                    let existing = next
                        .rules
                        .iter()
                        .find(|r| &r.id == rule_id)
                        .cloned()
                        .ok_or(Error::MissingRule)?;
                    if let Some(other) = next.rules.iter().find(|r| {
                        r.id != *rule_id
                            && r.app.app_key == existing.app.app_key
                            && r.proxy_id == *proxy_id
                    }) {
                        return Err(Error::DuplicateProxy(other.id.clone()).into());
                    }
                    let rule = next
                        .rules
                        .iter_mut()
                        .find(|r| &r.id == rule_id)
                        .ok_or(Error::MissingRule)?;
                    rule.proxy_id = proxy_id.clone();
                    rule.on_failure = *on_failure;
                } else if let Some(id) = id {
                    let token = &selection_ids[0];
                    let selected = self
                        .selections
                        .values()
                        .find(|s| &s.selection_id == token)
                        .ok_or(Problem::InvalidSelection)?;
                    match Selection::program(&selected.app) {
                        Ok(_) => {}
                        #[cfg(windows)]
                        Err(Problem::StoreProxyUnsupported) => {
                            return Err(Problem::StoreProxyUnsupported);
                        }
                        Err(_) => {
                            return Err(Problem::MissingSelection {
                                selection_id: token.clone(),
                            });
                        }
                    }
                    let existing = next
                        .rules
                        .iter()
                        .find(|r| &r.id == id)
                        .cloned()
                        .ok_or(Error::MissingRule)?;
                    if let Some(other) = next.rules.iter().find(|r| {
                        &r.id != id
                            && r.app.app_key == existing.app.app_key
                            && r.proxy_id == *proxy_id
                    }) {
                        return Err(Error::DuplicateProxy(other.id.clone()).into());
                    }
                    next.relocate_app(&existing.app.app_key, selected.app.clone())?;
                    let target = next
                        .rules
                        .iter_mut()
                        .find(|r| &r.id == id)
                        .ok_or(Error::MissingRule)?;
                    target.proxy_id = proxy_id.clone();
                    target.on_failure = *on_failure;
                } else {
                    let mut seen = std::collections::HashSet::new();
                    for token in selection_ids {
                        if !seen.insert(token) {
                            return Err(Problem::InvalidSelection);
                        }
                        let selected = self
                            .selections
                            .values()
                            .find(|s| &s.selection_id == token)
                            .ok_or(Problem::InvalidSelection)?;
                        match Selection::program(&selected.app) {
                            Ok(_) => {}
                            #[cfg(windows)]
                            Err(Problem::StoreProxyUnsupported) => {
                                return Err(Problem::StoreProxyUnsupported);
                            }
                            Err(_) => {
                                return Err(Problem::MissingSelection {
                                    selection_id: token.clone(),
                                });
                            }
                        }
                        let app = selected.app.clone();
                        next.put_rule(Rule {
                            id: uuid::Uuid::new_v4().to_string(),
                            app,
                            proxy_id: proxy_id.clone(),
                            on_failure: *on_failure,
                            selected: false,
                        })?;
                    }
                }
            }
            Change::AddEntry {
                app_key,
                proxy_id,
                on_failure,
            } => {
                let app = next
                    .rules
                    .iter()
                    .find(|r| &r.app.app_key == app_key)
                    .map(|r| r.app.clone())
                    .ok_or(Problem::MissingApp)?;
                match Selection::program(&app) {
                    Ok(_) => {}
                    #[cfg(windows)]
                    Err(Problem::StoreProxyUnsupported) => {
                        return Err(Problem::StoreProxyUnsupported);
                    }
                    Err(_) => return Err(Problem::MissingApp),
                }
                next.put_rule(Rule {
                    id: uuid::Uuid::new_v4().to_string(),
                    app,
                    proxy_id: proxy_id.clone(),
                    on_failure: *on_failure,
                    selected: false,
                })?;
            }
            Change::SelectRule { id } => {
                let current = next
                    .rules
                    .iter()
                    .find(|r| &r.id == id)
                    .ok_or(Error::MissingRule)?;
                if current.selected {
                    return Ok(self.config().clone());
                }
                next.select_rule(id)?;
            }
            Change::DeleteProxy { id } => {
                let mut affected: Vec<_> = next
                    .rules
                    .iter()
                    .filter(|r| r.proxy_id == *id)
                    .map(|r| r.app.location.clone())
                    .collect();
                affected.sort();
                affected.dedup();
                if !affected.is_empty() {
                    return Err(Problem::InUse { affected });
                }
                next.remove_proxy(id)?;
                edited_proxy = Some(id.clone());
            }
            Change::DeleteRule { id } => {
                let removed = next
                    .rules
                    .iter()
                    .find(|r| &r.id == id)
                    .cloned()
                    .ok_or(Error::MissingRule)?;
                let app_key = removed.app.app_key.clone();
                next.remove_rule(id)?;
                if removed.selected {
                    promoted = next.selected_rule(&app_key).cloned();
                }
                removed_rule = Some(removed);
            }
        }
        if self.loss.as_ref().is_some_and(|l| l.cleanup_pending) {
            return Err(Problem::ReleaseFailed);
        }
        let active = self.live.as_ref().map(|l| &l.confirmed.applied);
        let refresh = edited_proxy.as_ref().filter(|id| {
            intent.action != vault::Action::Keep
                || intent.remember != self.store.references.contains_key(*id)
        });
        let previous_active: Vec<String> = self
            .live
            .iter()
            .flat_map(|l| &l.confirmed.applied.rules)
            .map(|r| r.id.clone())
            .collect();
        let mut active_after = previous_active.clone();
        match &change {
            Change::SelectRule { id } => {
                let target = next
                    .rules
                    .iter()
                    .find(|r| &r.id == id)
                    .ok_or(Error::MissingRule)?;
                let same_app: Vec<String> = self
                    .config()
                    .rules
                    .iter()
                    .filter(|r| {
                        r.app.app_key == target.app.app_key && previous_active.contains(&r.id)
                    })
                    .map(|r| r.id.clone())
                    .collect();
                if same_app.iter().any(|active| active != id) {
                    active_after.retain(|active| !same_app.contains(active));
                    active_after.push(id.clone());
                    Self::ensure_activatable(&next, &self.vault, target)?;
                    may_restore |= target.on_failure == Policy::Restore;
                }
            }
            Change::DeleteRule { id } => {
                if let Some(removed) = &removed_rule
                    && previous_active.contains(&removed.id)
                {
                    active_after.retain(|active| active != id);
                    if removed.selected
                        && let Some(next_rule) = &promoted
                    {
                        active_after.retain(|active| active != &next_rule.id);
                        active_after.push(next_rule.id.clone());
                        Self::ensure_activatable(&next, &self.vault, next_rule)?;
                        may_restore |= next_rule.on_failure == Policy::Restore;
                    }
                }
            }
            _ => {}
        }
        if let Some(id) = &edited_proxy {
            for r in self.config().rules.iter().filter(|r| &r.proxy_id == id) {
                may_restore |= r.on_failure == Policy::Restore;
            }
        }
        let active_changed = active_after.len() != previous_active.len()
            || previous_active.iter().any(|id| !active_after.contains(id));
        let switch_active = active.is_some_and(|current| {
            current.rules.iter().any(|r| !next.rules.contains(r))
                || current
                    .proxies
                    .iter()
                    .any(|p| !next.proxies.contains(p) || refresh == Some(&p.id))
                || active_changed
        });
        let creating_blocked = matches!(
            change,
            Change::Rule {
                id: None,
                on_failure: Policy::Block,
                ..
            }
        );
        if !creating_blocked {
            let processes = if switch_active {
                self.processes()?
            } else {
                Vec::new()
            };
            let enabled: Vec<_> = previous_active.iter().map(String::as_str).collect();
            let now: Vec<_> = active_after.iter().map(String::as_str).collect();
            let impact = Impact::with_refresh(
                self.config(),
                &next,
                &enabled,
                &now,
                &processes,
                refresh.map(String::as_str),
            );
            if !impact.locations.is_empty() {
                self.review(&change, intent, impact, &processes, approved, may_restore)?;
            }
        }
        let mut refs = self.store.references.clone();
        let update = if let Some(id) = edited_proxy {
            let old = self.store.config.proxies.iter().find(|p| p.id == id);
            let new = next.proxies.iter().find(|p| p.id == id);
            self.vault
                .prepare(old, new, &refs, intent, password)
                .inspect_err(|_| {
                    if self.vault.cleanup_pending() {
                        self.sequence += 1;
                    }
                })?
        } else {
            None
        };
        if let Some(change) = &update {
            change.update_refs(&mut refs);
        }
        let mut shortcuts = self.store.shortcuts.clone();
        shortcuts.retain(|pin| match &pin.rule_id {
            Some(id) => next.rules.iter().any(|rule| &rule.id == id),
            None => true,
        });
        for pin in &mut shortcuts {
            if pin.rule_id.is_none()
                && let Some(rule) = next.selected_rule(&pin.app.app_key)
            {
                pin.rule_id = Some(rule.id.clone());
            }
            if let Some(rule) = pin
                .rule_id
                .as_deref()
                .and_then(|id| next.rules.iter().find(|rule| rule.id == id))
            {
                pin.app = rule.app.clone();
            }
        }
        let result = self
            .store
            .stage_with_shortcuts(next, refs, shortcuts)
            .and_then(|staged| {
                if switch_active {
                    self.commit_active(staged, update.as_ref(), &active_after)
                } else {
                    self.store.publish(staged)
                }
            });
        if let Some(update) = update {
            self.vault.finish(update, result.is_ok());
        }
        if result.is_err() && self.vault.cleanup_pending() {
            self.sequence += 1;
        }
        result?;
        self.sequence += 1;
        match &change {
            Change::DeleteRule { id } => {
                self.failed_rules.remove(id);
                if let Some(loss) = &mut self.loss {
                    loss.rule_ids.retain(|r| r != id);
                    if loss.rule_ids.is_empty() {
                        self.loss = None;
                    }
                }
            }
            Change::SelectRule { id } => {
                self.failed_rules.remove(id);
            }
            _ => {}
        }
        // The in-memory application catalog reuses these tokens for later edits
        // and shortcut picks. Each use still revalidates the native file.
        Ok(self.config().clone())
    }
}

#[cfg(test)]
mod shutdown_tests {
    use super::*;
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    #[test]
    fn empty_session_closes_once_and_does_not_reopen_for_late_commands() {
        let mut owner = Owner::default();
        let now = Instant::now();
        assert!(owner.writable().is_ok());
        assert_eq!(owner.shutdown(now, now).unwrap(), Duration::ZERO);
        assert!(owner.writable().is_err());
        assert_eq!(owner.shutdown(now, now).unwrap(), Duration::ZERO);
    }

    #[test]
    fn early_finish_skips_the_rest_of_the_wait_and_cleanup_is_idempotent() {
        let mut owner = Owner::default();
        let start = Instant::now();
        let mut calls = 0;
        owner.resources.release = Some(Box::new(move |reason, deadline, force| {
            assert_eq!(reason, ReleaseReason::Confirmed(start));
            assert_eq!(deadline, start + Duration::from_secs(30));
            assert!(!force);
            calls += 1;
            assert!(calls <= 2);
            Ok(2 - calls)
        }));
        assert_eq!(
            owner.shutdown(start, start).unwrap(),
            Duration::from_secs(30)
        );
        assert!(owner.writable().is_err());
        let later = start + Duration::from_millis(25);
        assert!(owner.shutdown(start, later).unwrap().is_zero());
        assert!(owner.shutdown(start, later).unwrap().is_zero());
    }

    #[test]
    fn deadline_never_moves_and_unknown_or_residual_results_require_retry() {
        use std::{
            io::Read,
            net::{Shutdown, TcpListener, TcpStream},
        };
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let socket = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let mut peer = listener.accept().unwrap().0;
        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        let mut owner = Owner::default();
        let start = Instant::now();
        let end = start + Duration::from_secs(30);
        let mut attempts = 0;
        owner.resources.release = Some(Box::new(move |_, deadline, force| {
            assert_eq!(deadline, end);
            if !force {
                return Ok(1);
            }
            attempts += 1;
            match attempts {
                1 => {
                    socket.shutdown(Shutdown::Both).unwrap();
                    Err(Problem::ReleaseFailed)
                }
                2 => Ok(1),
                _ => Ok(0),
            }
        }));
        assert_eq!(
            owner.shutdown(start, start).unwrap(),
            Duration::from_secs(30)
        );
        let tick = Duration::from_millis(1);
        assert_eq!(owner.shutdown(end - tick, end - tick).unwrap(), tick);
        assert!(matches!(
            owner.shutdown(start, end),
            Err(Problem::ReleaseFailed)
        ));
        assert_eq!(peer.read(&mut [0]).unwrap(), 0);
        assert!(owner.writable().is_err());
        assert!(matches!(
            owner.shutdown(end, end + tick),
            Err(Problem::ReleaseFailed)
        ));
        assert!(owner.shutdown(end, end + tick).unwrap().is_zero());
    }

    #[test]
    fn controller_or_component_loss_forces_immediate_release_during_drain() {
        for loss in [ReleaseReason::ComponentLost, ReleaseReason::ControllerLost] {
            let mut owner = Owner::default();
            let forced = Arc::new(AtomicUsize::new(0));
            let count = forced.clone();
            owner.resources.release = Some(Box::new(move |reason, _, force| {
                if !force {
                    return Ok(1);
                }
                assert_eq!(reason, loss);
                count.fetch_add(1, Ordering::SeqCst);
                Ok(0)
            }));
            let start = Instant::now();
            assert!(!owner.shutdown(start, start).unwrap().is_zero());
            if loss == ReleaseReason::ComponentLost {
                assert_eq!(owner.resources.stop(loss, start).unwrap(), Duration::ZERO);
            }
            drop(owner);
            assert_eq!(forced.load(Ordering::SeqCst), 1);
        }
    }
}
