use crate::{
    selection::Selection,
    storage::{Problem, Store},
};
use proxy_core::{
    changes::Impact,
    model::{Auth, Config, Error, Kind, Policy, Proxy, Rule},
};
use std::{path::Path, sync::Mutex};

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
    DeleteRule {
        id: String,
    },
    DeleteProxy {
        id: String,
    },
}

pub struct Session {
    store: Store,
    selections: Vec<Selection>,
    pending: Option<(String, Change)>,
}

#[derive(Default)]
pub struct Desktop(pub Mutex<Option<Session>>);

impl Session {
    pub fn open(dir: &Path) -> Result<Self, Problem> {
        Ok(Self {
            store: Store::open(dir)?,
            selections: Vec::new(),
            pending: None,
        })
    }

    pub fn config(&self) -> &Config {
        &self.store.config
    }

    pub fn select(&mut self, paths: &[std::path::PathBuf]) -> Result<Vec<Selection>, Problem> {
        let mut seen = std::collections::HashSet::new();
        let mut selected = Vec::new();
        for path in paths {
            let item = Selection::new(path)?;
            if seen.insert(item.app.app_key.clone()) {
                selected.push(item);
            }
        }
        if !selected.is_empty() {
            self.selections = selected.clone();
        }
        Ok(selected)
    }

    pub fn apply(
        &mut self,
        revision: u64,
        change: Change,
        confirmation: Option<String>,
    ) -> Result<Config, Problem> {
        let previous = self.pending.take();
        if self.config().revision != revision {
            return Err(Problem::StaleRevision);
        }
        let mut next = self.config().clone();
        next.revision += 1;
        let mut may_restore = false;
        match &change {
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
                next.put_proxy(proxy)?;
            }
            Change::Rule {
                id,
                selection_ids,
                proxy_id,
                on_failure,
            } => {
                may_restore = *on_failure == Policy::Restore;
                let existing = if let Some(id) = id {
                    if selection_ids.len() > 1 {
                        return Err(Problem::InvalidSelection);
                    }
                    Some(
                        next.rules
                            .iter_mut()
                            .find(|r| &r.id == id)
                            .ok_or(Error::MissingRule)?,
                    )
                } else {
                    None
                };
                if selection_ids.is_empty() {
                    let rule = existing.ok_or(Problem::InvalidSelection)?;
                    rule.proxy_id = proxy_id.clone();
                    rule.on_failure = *on_failure;
                } else {
                    let mut seen = std::collections::HashSet::new();
                    for token in selection_ids {
                        if !seen.insert(token) {
                            return Err(Problem::InvalidSelection);
                        }
                        let selected = self
                            .selections
                            .iter()
                            .find(|s| &s.selection_id == token)
                            .ok_or(Problem::InvalidSelection)?;
                        let app = selected.recheck()?;
                        next.put_rule(Rule {
                            id: id
                                .clone()
                                .unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                            app,
                            proxy_id: proxy_id.clone(),
                            on_failure: *on_failure,
                        })?;
                    }
                }
            }
            Change::DeleteProxy { id } => {
                let affected: Vec<_> = next
                    .rules
                    .iter()
                    .filter(|r| r.proxy_id == *id)
                    .map(|r| r.app.location.clone())
                    .collect();
                if !affected.is_empty() {
                    return Err(Problem::InUse { affected });
                }
                next.remove_proxy(id)?;
            }
            Change::DeleteRule { id } => {
                next.remove_rule(id)?;
            }
        }
        // No platform rules are active in configuration-only mode.
        let affected = Impact::between(self.config(), &next, &[], &[], &[]).locations;
        let creating_blocked = matches!(
            change,
            Change::Rule {
                id: None,
                on_failure: Policy::Block,
                ..
            }
        );
        if let Some(token) = confirmation {
            if !previous.is_some_and(|(expected, original)| expected == token && original == change)
            {
                return Err(Problem::StaleRevision);
            }
        } else if !affected.is_empty() && !creating_blocked {
            let confirmation = uuid::Uuid::new_v4().to_string();
            self.pending = Some((confirmation.clone(), change));
            return Err(Problem::ConfirmationRequired {
                confirmation,
                affected,
                may_restore,
            });
        }
        self.store.commit(next)?;
        if matches!(change, Change::Rule { .. }) {
            self.selections.clear();
        }
        Ok(self.config().clone())
    }
}
