use crate::model::Error;
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::Arc};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Application {
    pub location: String,
    pub display_name: String,
    pub app_key: String,
}

impl Application {
    /// The native selector resolves links before constructing a stored identity.
    pub fn from_path(path: &Path) -> Result<Self, Error> {
        if !path.is_absolute() {
            return Err(Error::InvalidApp);
        }
        let location = path.to_str().ok_or(Error::InvalidApp)?.to_owned();
        let display_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or(Error::InvalidApp)?
            .to_owned();
        if location.chars().any(char::is_control) {
            return Err(Error::InvalidApp);
        }
        // Keep the canonical spelling, including on case-sensitive Windows volumes.
        let app_key = location.clone();
        Ok(Self {
            location,
            display_name,
            app_key,
        })
    }

    pub fn validate(&self) -> Result<(), Error> {
        if Self::from_path(Path::new(&self.location))? != *self {
            return Err(Error::InvalidApp);
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Instance {
    pub user: String,
    pub boot: u64,
    pub pid: u32,
    pub birth: u64,
}

pub enum Parent<'a> {
    Root,
    Known(&'a Process),
    Unknown,
}

/// Immutable ancestry survives a parent exiting without a lookup by recycled PID.
#[derive(Clone, Debug)]
pub struct Process(Arc<Node>);

#[derive(Debug)]
struct Node {
    id: Instance,
    app_key: String,
    parent: Option<Process>,
    incomplete: bool,
}

impl Process {
    pub fn new(id: Instance, app_key: String, parent: Parent<'_>) -> Self {
        let (parent, incomplete) = match parent {
            Parent::Root => (None, false),
            Parent::Unknown => (None, true),
            Parent::Known(p) if p.id().boot != id.boot || p.id() == &id => (None, true),
            Parent::Known(p) if p.id().user != id.user => (None, false),
            Parent::Known(p) => (Some(p.clone()), false),
        };
        Self(Arc::new(Node {
            id,
            app_key,
            parent,
            incomplete,
        }))
    }
    pub fn id(&self) -> &Instance {
        &self.0.id
    }
    pub fn app_key(&self) -> &str {
        &self.0.app_key
    }
    pub fn parent(&self) -> Parent<'_> {
        match &self.0.parent {
            Some(p) => Parent::Known(p),
            None if self.0.incomplete => Parent::Unknown,
            None => Parent::Root,
        }
    }
}
