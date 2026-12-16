use crate::{
    identity::{Instance, Process},
    matching::{Active, Route},
    model::Config,
};
use std::collections::BTreeSet;

#[derive(Debug, PartialEq, Eq)]
pub struct Impact {
    pub locations: Vec<String>,
    pub instances: Vec<Instance>,
    pub unbind: Vec<String>,
}

fn index<'a>(config: &'a Config, enabled: &[&str]) -> Active<'a> {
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
        let mut locations = BTreeSet::new();
        let mut changed = BTreeSet::new();
        let mut unbind = Vec::new();
        for old in &before.proxies {
            let new = after.proxies.iter().find(|p| p.id == old.id);
            if new != Some(old) {
                changed.insert(old.id.as_str());
            }
            if !new.is_some_and(|p| p.same_binding(old)) {
                unbind.push(old.id.clone())
            }
        }
        for rule in before.rules.iter().chain(&after.rules) {
            let id = rule.id.as_str();
            if changed.contains(rule.proxy_id.as_str())
                || was_active.contains(&id) != now_active.contains(&id)
                || !before.rules.contains(rule)
                || !after.rules.contains(rule)
            {
                locations.insert(rule.app.location.clone());
            }
        }
        let old = index(before, was_active);
        let new = index(after, now_active);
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
