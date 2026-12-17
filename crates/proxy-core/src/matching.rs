use crate::{
    identity::{Parent, Process},
    model::Rule,
};
use std::collections::HashMap;

#[derive(Debug, PartialEq, Eq)]
pub enum Route<'a> {
    Own(&'a Rule),
    Inherited(&'a Rule),
    Original,
    Unknown,
}

/// Only rules confirmed active by the platform belong in this index.
#[derive(Default)]
pub struct Active<'a>(HashMap<&'a str, &'a Rule>);

impl<'a> Active<'a> {
    pub fn insert(&mut self, rule: &'a Rule) {
        self.0.insert(&rule.app.app_key, rule);
    }
    pub fn remove(&mut self, rule: &Rule) {
        self.0.remove(rule.app.app_key.as_str());
    }
    pub fn resolve(&self, process: &Process) -> Route<'a> {
        let mut current = process;
        loop {
            if !current.is_identified() {
                return Route::Unknown;
            }
            if let Some(rule) = self.0.get(current.app_key()) {
                return if current.id() == process.id() {
                    Route::Own(rule)
                } else {
                    Route::Inherited(rule)
                };
            }
            match current.parent() {
                Parent::Known(p) => current = p,
                Parent::Unknown => return Route::Unknown,
                Parent::Root => return Route::Original,
            }
        }
    }
}
