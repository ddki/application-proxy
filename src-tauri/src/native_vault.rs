//! Only touch keys from this app's private journal. The backend never lists
//! the user's keychain. Empty markers survive interrupted configuration writes.
use crate::{
    storage::Problem,
    vault::{Entry, LocalStore, Password},
};
use keyring_core::{CredentialStore, Entry as Key, Error};
use std::{collections::HashMap, fs, io::ErrorKind, path::PathBuf, sync::Arc};
use zeroize::Zeroizing;

const SERVICE: &str = "dev.application-proxy.desktop.proxy.v1";

pub(crate) struct NativeVault {
    store: Arc<CredentialStore>,
    modifiers: HashMap<&'static str, &'static str>,
    journal: PathBuf,
}

fn valid(key: &str) -> bool {
    uuid::Uuid::parse_str(key).is_ok_and(|id| id.to_string() == key)
}

impl NativeVault {
    pub(crate) fn open(journal: PathBuf) -> Result<Self, Problem> {
        #[cfg(target_os = "macos")]
        use apple_native_keyring_store::keychain::Store;
        #[cfg(windows)]
        use windows_native_keyring_store::Store;
        #[cfg(target_os = "linux")]
        use zbus_secret_service_keyring_store::Store;

        Ok(Self {
            store: Store::new().map_err(|_| Problem::VaultUnavailable)?,
            // Windows defaults to roaming enterprise credentials.
            #[cfg(windows)]
            modifiers: HashMap::from([("persistence", "Local")]),
            #[cfg(not(windows))]
            modifiers: HashMap::new(),
            journal,
        })
    }

    fn key(&self, reference: &str) -> Result<Key, Problem> {
        if !valid(reference) {
            return Err(Problem::VaultUnavailable);
        }
        Key::new_in_store_with_modifiers(&self.store, SERVICE, reference, &self.modifiers)
            .map_err(|_| Problem::VaultUnavailable)
    }
}

impl LocalStore for NativeVault {
    fn write(&mut self, reference: &str, item: &Entry) -> Result<(), Problem> {
        let key = self.key(reference)?;
        let mut record = Zeroizing::new(
            serde_json::to_vec(&(reference, &item.user, &item.proxy))
                .map_err(|_| Problem::VaultUnavailable)?,
        );
        record.push(b'\n');
        record.extend_from_slice(item.password.expose().as_bytes());
        fs::create_dir_all(&self.journal).map_err(|_| Problem::VaultUnavailable)?;
        fs::File::create_new(self.journal.join(reference))
            .and_then(|file| file.sync_all())
            .map_err(|_| Problem::VaultUnavailable)?;
        key.set_secret(&record)
            .map_err(|_| Problem::VaultUnavailable)
    }

    fn read(&mut self, reference: &str) -> Result<Entry, Problem> {
        let secret = Zeroizing::new(
            self.key(reference)?
                .get_secret()
                .map_err(|_| Problem::VaultUnavailable)?,
        );
        let (header, value) = std::str::from_utf8(&secret)
            .ok()
            .and_then(|text| text.split_once('\n'))
            .ok_or(Problem::VaultUnavailable)?;
        let (expected, user, proxy): (&str, _, _) =
            serde_json::from_str(header).map_err(|_| Problem::VaultUnavailable)?;
        if expected != reference {
            return Err(Problem::VaultUnavailable);
        }
        Ok(Entry {
            user,
            proxy,
            password: Password::new(value.to_owned()),
        })
    }

    fn remove(&mut self, reference: &str) -> Result<(), Problem> {
        let key = self.key(reference)?;
        let marker = self.journal.join(reference);
        match fs::symlink_metadata(&marker) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(()),
            Ok(meta) if meta.is_file() && meta.len() == 0 => {}
            _ => return Err(Problem::VaultUnavailable),
        }
        match key.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => {
                fs::remove_file(marker).map_err(|_| Problem::VaultUnavailable)
            }
            Err(_) => Err(Problem::VaultUnavailable),
        }
    }

    fn owned(&mut self) -> Result<Vec<String>, Problem> {
        let entries = match fs::read_dir(&self.journal) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(Problem::VaultUnavailable),
        };
        let mut keys = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|_| Problem::VaultUnavailable)?;
            if let Ok(name) = entry.file_name().into_string()
                && valid(&name)
            {
                let meta = entry.metadata().map_err(|_| Problem::VaultUnavailable)?;
                if !meta.is_file() || meta.len() != 0 {
                    return Err(Problem::VaultUnavailable);
                }
                keys.push(name);
            }
        }
        Ok(keys)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proxy_core::model::{Auth, Kind, Proxy};

    fn sample() -> Entry {
        Entry {
            user: "fixture".into(),
            proxy: Proxy {
                id: "proxy".into(),
                name: "test".into(),
                host: "proxy.test".into(),
                port: 1080,
                kind: Kind::Socks5,
                auth: Auth::Password {
                    username: "测试".into(),
                },
            },
            password: Password::new("合成样本".into()),
        }
    }

    #[test]
    #[ignore = "creates and removes one synthetic OS keyring entry"]
    fn native_roundtrip() {
        let id = uuid::Uuid::new_v4().to_string();
        let journal = std::env::temp_dir().join(format!("ap-keyring-{id}"));
        let mut vault = NativeVault::open(journal.clone()).unwrap();
        let original = sample();
        let verified = vault.write(&id, &original).and_then(|()| {
            let mut reopened = NativeVault::open(journal.clone())?;
            reopened.read(&id)
        });
        // Always attempt cleanup, including after write or read failures.
        vault.remove(&id).unwrap();
        if journal.exists() {
            fs::remove_dir(&journal).unwrap();
        }
        let stored = verified.unwrap();
        assert!(stored.user == original.user && stored.proxy == original.proxy);
        assert!(stored.password.expose() == original.password.expose());
        assert!(matches!(
            vault.key(&id).unwrap().get_secret(),
            Err(Error::NoEntry)
        ));
    }

    #[test]
    fn journal_tracks_only_created_keys_and_rejects_mismatched_records() {
        let journal = std::env::temp_dir().join(format!("ap-journal-{}", uuid::Uuid::new_v4()));
        let mut vault = NativeVault {
            store: keyring_core::mock::Store::new().unwrap(),
            modifiers: HashMap::new(),
            journal: journal.clone(),
        };
        let a = uuid::Uuid::new_v4().to_string();
        let b = uuid::Uuid::new_v4().to_string();
        let other = uuid::Uuid::new_v4().to_string();
        assert!(vault.write("../bad", &sample()).is_err());
        assert!(vault.owned().unwrap().is_empty());
        vault.write(&a, &sample()).unwrap();
        assert_eq!(fs::metadata(journal.join(&a)).unwrap().len(), 0);
        assert_eq!(vault.read(&a).unwrap().password.expose(), "合成样本");
        vault.key(&other).unwrap().set_secret(b"other").unwrap();
        vault.remove(&other).unwrap();
        assert_eq!(vault.key(&other).unwrap().get_secret().unwrap(), b"other");
        assert_eq!(vault.owned().unwrap(), std::slice::from_ref(&a));
        vault.write(&b, &sample()).unwrap();
        vault
            .key(&b)
            .unwrap()
            .set_secret(&vault.key(&a).unwrap().get_secret().unwrap())
            .unwrap();
        assert!(vault.read(&b).is_err());
        vault.remove(&b).unwrap();
        vault.remove(&b).unwrap();
        vault.remove(&a).unwrap();
        assert!(vault.read(&a).is_err());
        fs::File::create_new(journal.join(&a)).unwrap();
        vault.remove(&a).unwrap();
        fs::remove_dir(journal).unwrap();
    }
}
