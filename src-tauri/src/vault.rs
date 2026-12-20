//! Passwords are not part of Config, Change, UI responses or diagnostics.
use crate::{forward::BoundPassword, storage::Problem};
use proxy_core::model::{Auth, Config, Kind, Proxy};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use zeroize::Zeroizing;

pub type References = BTreeMap<String, String>;

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    #[default]
    Keep,
    Replace,
    Clear,
}

#[derive(Default, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Intent {
    pub action: Action,
    pub remember: bool,
}

pub struct Password(Zeroizing<String>);

impl<'de> Deserialize<'de> for Password {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(Self::new)
    }
}

impl Password {
    pub fn new(value: String) -> Self {
        Self(Zeroizing::new(value))
    }
    pub fn expose(&self) -> &str {
        &self.0
    }

    fn validate(&self, proxy: &Proxy) -> Result<(), Problem> {
        let Auth::Password { username } = &proxy.auth else {
            return Err(Problem::InvalidPassword);
        };
        if self.0.is_empty()
            || self.0.chars().any(char::is_control)
            || match proxy.kind {
                Kind::Socks5 => self.0.len() > 255 || username.len() > 255,
                Kind::Http => username.contains(':') || self.0.len() + username.len() > 8192,
            }
        {
            return Err(Problem::InvalidPassword);
        }
        Ok(())
    }
}

pub struct Entry {
    pub user: String,
    pub proxy: Proxy,
    pub password: Password,
}

impl Entry {
    fn matches(&self, user: &str, proxy: &Proxy) -> bool {
        self.user == user && self.proxy.same_binding(proxy)
    }
}

/// A backend is bound to one native user and the application's own namespace.
/// Store the binding and password together. Removal of an absent item succeeds.
pub trait LocalStore: Send {
    fn write(&mut self, reference: &str, item: &Entry) -> Result<(), Problem>;
    fn read(&mut self, reference: &str) -> Result<Entry, Problem>;
    fn remove(&mut self, reference: &str) -> Result<(), Problem>;
    fn owned(&mut self) -> Result<Vec<String>, Problem>;
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    remember: bool,
    needs_password: bool,
}

#[derive(Default)]
pub struct Vault {
    user: Option<String>,
    entries: HashMap<String, Entry>,
    backend: Option<Box<dyn LocalStore>>,
    cleanup: Vec<String>,
}

pub struct Update {
    id: String,
    replacement: Option<Entry>,
    new_ref: Option<String>,
    old_ref: Option<String>,
}

impl Update {
    pub fn supplies(&self, proxy: &Proxy) -> Option<bool> {
        (self.id == proxy.id).then(|| {
            self.replacement
                .as_ref()
                .is_some_and(|v| v.proxy.same_binding(proxy))
        })
    }

    pub fn update_refs(&self, refs: &mut References) {
        refs.remove(&self.id);
        if let Some(key) = &self.new_ref {
            refs.insert(self.id.clone(), key.clone());
        }
    }
}

impl Vault {
    pub fn bind(&mut self, user: &str) -> Result<(), Problem> {
        if user.is_empty() || self.user.as_deref().is_some_and(|prior| prior != user) {
            return Err(Problem::AttributionUnavailable);
        }
        self.user = Some(user.to_owned());
        Ok(())
    }

    pub fn connect(
        &mut self,
        mut backend: Box<dyn LocalStore>,
        config: &Config,
        refs: &References,
    ) -> Result<(), Problem> {
        let user = self
            .user
            .as_deref()
            .ok_or(Problem::AttributionUnavailable)?;
        let owned = backend.owned()?;
        for proxy in &config.proxies {
            if let Some(reference) = refs.get(&proxy.id)
                && owned.contains(reference)
                && let Ok(entry) = backend.read(reference)
                && entry.matches(user, proxy)
                && entry.password.validate(proxy).is_ok()
            {
                self.entries.insert(proxy.id.clone(), entry);
            }
        }
        // A crash between a keychain update and the config rename leaves an
        // unreferenced key. Never enumerate or delete another app's items.
        self.cleanup = owned
            .into_iter()
            .filter(|key| !refs.values().any(|v| v == key))
            .collect();
        self.backend = Some(backend);
        self.retry();
        Ok(())
    }

    pub(crate) fn is_bound(&self) -> bool {
        self.user.is_some()
    }

    pub fn available(&self) -> bool {
        self.backend.is_some()
    }
    pub fn cleanup_pending(&self) -> bool {
        !self.cleanup.is_empty()
    }

    #[cfg(any(windows, target_os = "linux"))]
    pub(crate) fn launch_password(&self, proxy: &Proxy) -> Option<Password> {
        let entry = self.entries.get(&proxy.id)?;
        entry
            .matches(self.user.as_deref()?, proxy)
            .then(|| Password::new(entry.password.expose().to_owned()))
    }

    pub fn get(&self, proxy: &Proxy) -> Option<BoundPassword<'_>> {
        let entry = self.entries.get(&proxy.id)?;
        entry
            .matches(self.user.as_deref()?, proxy)
            .then(|| BoundPassword::new(&entry.proxy, entry.password.expose()))
    }

    pub fn status(&self, config: &Config, refs: &References) -> BTreeMap<String, Status> {
        config
            .proxies
            .iter()
            .filter(|p| p.auth != Auth::None)
            .map(|p| {
                (
                    p.id.clone(),
                    Status {
                        remember: refs.contains_key(&p.id),
                        needs_password: self.get(p).is_none(),
                    },
                )
            })
            .collect()
    }

    pub fn prepare(
        &mut self,
        previous: Option<&Proxy>,
        next: Option<&Proxy>,
        refs: &References,
        intent: Intent,
        secret: Option<Password>,
    ) -> Result<Option<Update>, Problem> {
        let Some(proxy) = next.or(previous) else {
            return Ok(None);
        };
        let id = proxy.id.clone();
        let old_ref = refs.get(&id).cloned();
        let same = previous.is_some_and(|old| old.same_binding(proxy));
        let authenticated = next.is_some_and(|p| p.auth != Auth::None);
        if (intent.action == Action::Replace) != secret.is_some()
            || (!authenticated && (secret.is_some() || intent.remember))
        {
            return Err(Problem::InvalidPassword);
        }
        if intent.action == Action::Keep
            && same
            && authenticated
            && intent.remember == old_ref.is_some()
        {
            return Ok(None);
        }
        if old_ref.is_some() && self.backend.is_none() && self.user.is_none() {
            return Err(Problem::VaultUnavailable);
        }
        let replacement = match (authenticated, intent.action) {
            (true, Action::Replace) => {
                let user = self.user.clone().ok_or(Problem::AttributionUnavailable)?;
                let password = secret.ok_or(Problem::CredentialRequired)?;
                password.validate(proxy)?;
                Some(Entry {
                    user,
                    proxy: proxy.clone(),
                    password,
                })
            }
            (true, Action::Keep) if same => {
                let entry = self.entries.get(&id).ok_or(Problem::CredentialRequired)?;
                Some(Entry {
                    user: entry.user.clone(),
                    proxy: proxy.clone(),
                    password: Password::new(entry.password.expose().to_owned()),
                })
            }
            (true, Action::Keep)
                if previous.is_some_and(|old| old.auth != Auth::None)
                    && (self.entries.contains_key(&id) || old_ref.is_some()) =>
            {
                return Err(Problem::CredentialRequired);
            }
            _ => None,
        };
        let new_ref = if intent.remember {
            let item = replacement.as_ref().ok_or(Problem::CredentialRequired)?;
            let backend = self.backend.as_mut().ok_or(Problem::VaultUnavailable)?;
            let reference = uuid::Uuid::new_v4().to_string();
            let verified = backend
                .write(&reference, item)
                .and_then(|()| backend.read(&reference))
                .is_ok_and(|stored| {
                    stored.matches(&item.user, &item.proxy)
                        && stored.password.expose() == item.password.expose()
                });
            if !verified {
                self.cleanup.push(reference);
                self.retry();
                return Err(Problem::VaultUnavailable);
            }
            Some(reference)
        } else {
            None
        };
        Ok(Some(Update {
            id,
            replacement,
            new_ref,
            old_ref,
        }))
    }

    pub fn finish(&mut self, update: Update, committed: bool) {
        let discard = if committed {
            self.entries.remove(&update.id);
            if let Some(entry) = update.replacement {
                self.entries.insert(update.id, entry);
            }
            update.old_ref
        } else {
            update.new_ref
        };
        if let Some(key) = discard {
            self.cleanup.push(key);
            self.retry();
        }
    }

    pub fn retry(&mut self) {
        if let Some(backend) = self.backend.as_mut() {
            self.cleanup.retain(|key| backend.remove(key).is_err());
        }
    }
}
