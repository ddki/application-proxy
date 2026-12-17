use crate::{failure::Failure, identity::Instance};
use std::collections::HashMap;

#[derive(Debug, Copy, Clone, Hash, PartialEq, Eq)]
pub enum Category {
    Tcp,
    Udp,
    Dns,
}
#[derive(Debug, Copy, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "state", content = "reason", rename_all = "camelCase")]
pub enum ResultKind {
    Proxied,
    Blocked(Failure),
    Restored(Failure),
}

#[derive(Clone, Debug)]
pub struct Observation {
    pub generation: u64,
    pub sequence: u64,
    pub instance: Instance,
    pub rule_id: String,
    pub category: Category,
    pub result: ResultKind,
}

pub struct Outcomes {
    generation: u64,
    latest: HashMap<(Instance, String, Category), (u64, ResultKind)>,
}

impl Outcomes {
    pub fn new(generation: u64) -> Self {
        Self {
            generation,
            latest: HashMap::new(),
        }
    }
    pub fn record(&mut self, item: Observation) -> bool {
        if item.generation != self.generation {
            return false;
        }
        let key = (item.instance, item.rule_id, item.category);
        if self
            .latest
            .get(&key)
            .is_some_and(|(seq, _)| *seq >= item.sequence)
        {
            return false;
        }
        self.latest.insert(key, (item.sequence, item.result));
        true
    }
    pub fn get(&self, id: &Instance, rule: &str, kind: Category) -> Option<ResultKind> {
        self.latest
            .get(&(id.clone(), rule.to_owned(), kind))
            .map(|(_, v)| *v)
    }
    pub fn retire(&mut self, id: &Instance) {
        self.latest.retain(|(owner, _, _), _| owner != id);
    }
}
