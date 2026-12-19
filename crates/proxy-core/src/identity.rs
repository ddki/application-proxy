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

    #[cfg(windows)]
    pub fn store_id(&self) -> Option<&str> {
        self.location.strip_prefix(r"shell:AppsFolder\")
    }

    pub fn validate(&self) -> Result<(), Error> {
        #[cfg(windows)]
        if let Some(id) = self.store_id() {
            let (family, entry) = id.split_once('!').ok_or(Error::InvalidApp)?;
            let (name, publisher) = family.rsplit_once('_').ok_or(Error::InvalidApp)?;
            let valid = |part: &str| {
                !part.is_empty()
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-'))
            };
            if self.app_key != self.location
                || self.display_name.trim().is_empty()
                || self.display_name.chars().any(char::is_control)
                || id.len() > 130
                || !valid(name)
                || !valid(entry)
                || publisher.len() != 13
                || !publisher.bytes().all(|b| b.is_ascii_alphanumeric())
            {
                return Err(Error::InvalidApp);
            }
            return Ok(());
        }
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

impl Instance {
    pub fn is_identified(&self) -> bool {
        self.pid != 0 && !self.user.trim().is_empty() && !self.user.chars().any(char::is_control)
    }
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
    identified: bool,
}

impl Process {
    pub fn new(id: Instance, app_key: String, parent: Parent<'_>) -> Self {
        let (parent, incomplete) = match parent {
            Parent::Root => (None, false),
            Parent::Unknown => (None, true),
            Parent::Known(p)
                if !p.id().is_identified() || p.id().boot != id.boot || p.id() == &id =>
            {
                (None, true)
            }
            Parent::Known(p) if p.id().user != id.user => (None, false),
            Parent::Known(p) => (Some(p.clone()), false),
        };
        // A missing caller is never evidence of a different user or an unmatched app.
        let identified =
            id.is_identified() && !app_key.is_empty() && !app_key.chars().any(char::is_control);
        Self(Arc::new(Node {
            identified,
            id,
            app_key,
            parent,
            incomplete,
        }))
    }
    pub fn is_identified(&self) -> bool {
        self.0.identified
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
