use crate::{launcher::Shortcut, vault::References};
use proxy_core::model::{Config, Error};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default)]
struct OnDisk {
    #[serde(flatten)]
    config: Config,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    shortcuts: Vec<Shortcut>,
    #[serde(
        rename = "credentialRefs",
        default,
        skip_serializing_if = "References::is_empty"
    )]
    references: References,
}
use std::{
    fs::{self, File},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};

#[derive(Debug, Serialize)]
#[serde(
    tag = "code",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Problem {
    Busy,
    Corrupt,
    StorageFailed,
    ReleaseFailed,
    ApplyFailed,
    PermissionDenied,
    ListenerUnavailable,
    Unsupported,
    RolledBack,
    CredentialRequired,
    InvalidPassword,
    VaultUnavailable,
    AttributionUnavailable,
    StaleRevision,
    InvalidSelection,
    MissingSelection {
        selection_id: String,
    },
    MissingApp,
    PickerUnavailable,
    LaunchFailed,
    ProxyUnavailable,
    LoginUnsupported,
    #[cfg(windows)]
    StoreProxyUnsupported,
    BrowserBusy,
    MissingShortcut,
    ScanFailed,
    #[cfg(windows)]
    InvalidFolder,
    #[cfg(windows)]
    FolderLimit,
    InvalidInput {
        field: Error,
    },
    InUse {
        affected: Vec<String>,
    },
    ConfirmationRequired {
        confirmation: String,
        affected: Vec<String>,
        may_restore: bool,
    },
}
impl From<Error> for Problem {
    fn from(field: Error) -> Self {
        Self::InvalidInput { field }
    }
}

pub struct Staged {
    tmp: PathBuf,
    references: References,
    pub config: Config,
    shortcuts: Vec<Shortcut>,
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.tmp);
    }
}

pub struct Store {
    _lock: File,
    pub references: References,
    path: PathBuf,
    pub config: Config,
    pub shortcuts: Vec<Shortcut>,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self, Problem> {
        fs::create_dir_all(dir).map_err(|_| Problem::StorageFailed)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(dir.join("writer.lock"))
            .map_err(|_| Problem::StorageFailed)?;
        lock.try_lock().map_err(|e| match e {
            std::fs::TryLockError::WouldBlock => Problem::Busy,
            _ => Problem::StorageFailed,
        })?;
        let path = dir.join("config.json");
        let OnDisk {
            config,
            references,
            shortcuts,
        } = match fs::read(&path) {
            Ok(data) => serde_json::from_slice::<OnDisk>(&data).map_err(|_| Problem::Corrupt)?,
            Err(err) if err.kind() == ErrorKind::NotFound => OnDisk::default(),
            Err(_) => return Err(Problem::StorageFailed),
        };
        let config = config.upgrade();
        config.validate().map_err(|_| Problem::Corrupt)?;
        let mut shortcuts = shortcuts;
        for pin in &mut shortcuts {
            if pin.rule_id.is_none()
                && let Some(rule) = config.selected_rule(&pin.app.app_key)
            {
                pin.rule_id = Some(rule.id.clone());
            }
        }
        let mut keys = std::collections::HashSet::new();
        if shortcuts.iter().any(|pin| {
            pin.app.validate().is_err()
                || pin.rule_id.as_ref().is_some_and(|id| {
                    !config
                        .rules
                        .iter()
                        .any(|rule| &rule.id == id && rule.app.app_key == pin.app.app_key)
                })
                || !keys.insert(pin.key())
        }) {
            return Err(Problem::Corrupt);
        }
        let mut unique = std::collections::HashSet::new();
        for (id, key) in &references {
            if !config
                .proxies
                .iter()
                .any(|p| &p.id == id && p.auth != proxy_core::model::Auth::None)
                || !uuid::Uuid::parse_str(key).is_ok_and(|v| v.to_string() == *key)
                || !unique.insert(key)
            {
                return Err(Problem::Corrupt);
            }
        }
        Ok(Self {
            references,
            shortcuts,
            _lock: lock,
            path,
            config,
        })
    }

    pub(crate) fn credential_journal(&self) -> PathBuf {
        self.path.with_file_name("credential-refs")
    }

    pub fn stage_with_shortcuts(
        &self,
        next: Config,
        references: References,
        shortcuts: Vec<Shortcut>,
    ) -> Result<Staged, Problem> {
        next.validate()?;
        if next.revision != self.config.revision + 1 {
            return Err(Problem::StaleRevision);
        }
        let tmp = self
            .path
            .with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
        let mut opts = File::options();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        let file_config = OnDisk {
            config: next,
            references,
            shortcuts,
        };
        let data = serde_json::to_vec_pretty(&file_config).map_err(|_| Problem::StorageFailed)?;
        let mut file = opts.open(&tmp).map_err(|_| Problem::StorageFailed)?;
        let result = file.write_all(&data).and_then(|_| file.sync_all());
        drop(file);
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
            return Err(Problem::StorageFailed);
        }
        Ok(Staged {
            tmp,
            config: file_config.config,
            shortcuts: file_config.shortcuts,
            references: file_config.references,
        })
    }

    pub fn publish(&mut self, mut staged: Staged) -> Result<(), Problem> {
        if staged.config.revision != self.config.revision + 1 {
            return Err(Problem::StaleRevision);
        }
        fs::rename(&staged.tmp, &self.path).map_err(|_| Problem::StorageFailed)?;
        self.config = std::mem::take(&mut staged.config);
        self.references = std::mem::take(&mut staged.references);
        self.shortcuts = std::mem::take(&mut staged.shortcuts);
        Ok(())
    }
}
