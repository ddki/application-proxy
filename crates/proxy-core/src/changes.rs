use crate::{
    identity::{Instance, Process},
    matching::{Active, Route},
    model::Config,
};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Debug, PartialEq, Eq)]
pub struct Impact {
    pub locations: Vec<String>,
    pub instances: Vec<Instance>,
    pub unbind: Vec<String>,
}

fn index<'a>(config: &'a Config, enabled: &HashSet<&str>) -> Active<'a> {
    let mut routes = Active::default();
    for rule in &config.rules {
        if enabled.contains(&rule.id.as_str()) {
            routes.insert(rule)
        }
    }
    routes
}

impl Impact {
    /// Compare both the saved references and the effective routes. The caller
    /// supplies authoritative active ids, never guesses them from saved rules.
    pub fn between(
        before: &Config,
        after: &Config,
        was_active: &[&str],
        now_active: &[&str],
        processes: &[Process],
    ) -> Self {
        Self::with_refresh(before, after, was_active, now_active, processes, None)
    }

    /// A password rotation changes the upstream even when Config is identical.
    pub fn with_refresh(
        before: &Config,
        after: &Config,
        was_active: &[&str],
        now_active: &[&str],
        processes: &[Process],
        refreshed: Option<&str>,
    ) -> Self {
        let was_active: HashSet<_> = was_active.iter().copied().collect();
        let now_active: HashSet<_> = now_active.iter().copied().collect();
        let old_rules: HashMap<_, _> = before
            .rules
            .iter()
            .map(|rule| (rule.id.as_str(), rule))
            .collect();
        let new_rules: HashMap<_, _> = after
            .rules
            .iter()
            .map(|rule| (rule.id.as_str(), rule))
            .collect();
        let new_proxies: HashMap<_, _> = after
            .proxies
            .iter()
            .map(|proxy| (proxy.id.as_str(), proxy))
            .collect();
        let mut locations = BTreeSet::new();
        let mut changed = BTreeSet::new();
        let mut unbind = Vec::new();
        for old in &before.proxies {
            let new = new_proxies.get(old.id.as_str()).copied();
            if new != Some(old) || refreshed == Some(old.id.as_str()) {
                changed.insert(old.id.as_str());
            }
            if !new.is_some_and(|p| p.same_binding(old)) {
                unbind.push(old.id.clone())
            }
        }
        for rule in before.rules.iter().chain(&after.rules) {
            let id = rule.id.as_str();
            let old = old_rules.get(id).copied();
            let new = new_rules.get(id).copied();
            let proxy_changed = old
                .or(new)
                .is_some_and(|r| changed.contains(r.proxy_id.as_str()));
            let active_changed = was_active.contains(&id) != now_active.contains(&id);
            let content_changed = match (old, new) {
                (Some(a), Some(b)) => {
                    a.app != b.app || a.proxy_id != b.proxy_id || a.on_failure != b.on_failure
                }
                (Some(_), None) | (None, Some(_)) => true,
                (None, None) => false,
            };
            let relevant = was_active.contains(&id)
                || now_active.contains(&id)
                || old.is_some_and(|r| r.selected)
                || new.is_some_and(|r| r.selected);
            if proxy_changed || active_changed || (content_changed && relevant) {
                locations.insert(rule.app.location.clone());
            }
        }
        let old = index(before, &was_active);
        let new = index(after, &now_active);
        let mut instances = Vec::new();
        for process in processes {
            let from = old.resolve(process);
            let to = new.resolve(process);
            let upstream_changed = match &from {
                Route::Own(rule) | Route::Inherited(rule) => {
                    changed.contains(rule.proxy_id.as_str())
                }
                Route::Original | Route::Unknown => false,
            };
            if from != to || upstream_changed {
                instances.push(process.id().clone())
            }
        }
        Self {
            locations: locations.into_iter().collect(),
            instances,
            unbind,
        }
    }
}
