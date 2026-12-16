use proxy_core::model::{Config, Error};
use serde::Serialize;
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
    StaleRevision,
    InvalidSelection,
    PickerUnavailable,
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

pub struct Store {
    _lock: File,
    path: PathBuf,
    pub config: Config,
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
        let config = match fs::read(&path) {
            Ok(data) => serde_json::from_slice::<Config>(&data).map_err(|_| Problem::Corrupt)?,
            Err(err) if err.kind() == ErrorKind::NotFound => Config::default(),
            Err(_) => return Err(Problem::StorageFailed),
        };
        config.validate().map_err(|_| Problem::Corrupt)?;
        Ok(Self {
            _lock: lock,
            path,
            config,
        })
    }

    pub fn commit(&mut self, next: Config) -> Result<(), Problem> {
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
        let mut file = opts.open(&tmp).map_err(|_| Problem::StorageFailed)?;
        let data = serde_json::to_vec_pretty(&next).map_err(|_| Problem::StorageFailed)?;
        let result = file.write_all(&data).and_then(|_| file.sync_all());
        drop(file);
        if result.and_then(|_| fs::rename(&tmp, &self.path)).is_err() {
            let _ = fs::remove_file(&tmp);
            return Err(Problem::StorageFailed);
        }
        self.config = next;
        Ok(())
    }
}
