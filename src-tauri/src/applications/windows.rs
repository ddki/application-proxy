use super::{Catalog, Folder, ScanChange};
use crate::{
    selection::{Selection, powershell},
    storage::Problem,
};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};
use uuid::Uuid;

static SCANNER: Mutex<()> = Mutex::new(());
const TTL: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Serialize, Deserialize)]
struct Index {
    entries: Vec<(String, PathBuf, Option<String>)>,
    limited: bool,
}

#[derive(Serialize, Deserialize)]
struct Cache {
    folders: Vec<Folder>,
    index: Index,
}

fn scan(folders: &[Folder]) -> Result<Index, Problem> {
    let paths: Vec<_> = folders.iter().map(|f| &f.path).collect();
    let output = powershell(include_str!("scan.ps1"))?
        .env(
            "APP_PROXY_FOLDERS",
            serde_json::to_string(&paths).map_err(|_| Problem::ScanFailed)?,
        )
        .output()
        .map_err(|_| Problem::ScanFailed)?;
    if !output.status.success() {
        return Err(Problem::ScanFailed);
    }
    serde_json::from_slice(&output.stdout).map_err(|_| Problem::ScanFailed)
}

fn local(path: &Path) -> bool {
    let bytes = path.as_os_str().as_encoded_bytes();
    bytes.len() > 3 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\"
}

fn materialize(mut index: Index, folders: Vec<Folder>, cached: bool) -> Catalog {
    let mut result = Catalog {
        folders: Some(folders),
        cached,
        limited: index.limited,
        ..Default::default()
    };
    let mut seen = std::collections::HashSet::new();
    index
        .entries
        .sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
    for (label, path, icon) in index.entries {
        let mut item = if local(&path) {
            let Ok(item) = Selection::new(&path) else {
                continue;
            };
            if !local(Path::new(&item.app.location)) {
                continue;
            }
            item
        } else {
            let Some(location) = path.to_str() else {
                continue;
            };
            let Ok(item) = crate::selection::store::select(location, &label) else {
                continue;
            };
            item
        };
        let key = &item.app.app_key;
        if !seen.insert(key.clone()) {
            continue;
        }
        if !label.trim().is_empty() && !label.chars().any(char::is_control) {
            item.label = Some(label);
        }
        if let Some(icon) = icon.filter(|s| s.len() <= 11000 && s.starts_with("iVBORw0KGgo")) {
            result.icons.insert(key.clone(), icon);
        }
        result.items.push(item);
    }
    result
}

fn select_folder() -> Result<Option<PathBuf>, Problem> {
    let output = powershell(r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.Application]::EnableVisualStyles()
$dialog = New-Object System.Windows.Forms.FolderBrowserDialog
$dialog.Description = '选择本机程序目录（包含两层子目录）'
$dialog.ShowNewFolderButton = $false
try {
    if ($dialog.ShowDialog() -eq [Windows.Forms.DialogResult]::OK) {
        $path = $dialog.SelectedPath
        if ($path -notmatch '^[A-Za-z]:\\.' -or [IO.DriveInfo]::new($path.Substring(0,3)).DriveType -ne 'Fixed') { exit 2 }
        $bytes = [Text.Encoding]::UTF8.GetBytes($path)
        [Console]::OpenStandardOutput().Write($bytes,0,$bytes.Length)
    }
} finally { $dialog.Dispose() }
"#)?.output().map_err(|_| Problem::PickerUnavailable)?;
    if !output.status.success() {
        return Err(Problem::InvalidFolder);
    }
    if output.stdout.is_empty() {
        return Ok(None);
    }
    let path = String::from_utf8(output.stdout).map_err(|_| Problem::InvalidFolder)?;
    Ok(Some(PathBuf::from(path)))
}

fn add_folder(folders: &mut Vec<Folder>, path: &Path) -> Result<bool, Problem> {
    if !local(path) {
        return Err(Problem::InvalidFolder);
    }
    let path = dunce::canonicalize(path).map_err(|_| Problem::InvalidFolder)?;
    if !local(&path) || !path.is_dir() {
        return Err(Problem::InvalidFolder);
    }
    if folders.iter().any(|folder| {
        folder
            .path
            .as_os_str()
            .eq_ignore_ascii_case(path.as_os_str())
    }) {
        return Ok(false);
    }
    if folders.len() >= 8 {
        return Err(Problem::FolderLimit);
    }
    folders.push(Folder {
        id: Uuid::new_v4().to_string(),
        path,
    });
    Ok(true)
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), Problem> {
    let tmp = path.with_extension(format!("{}.tmp", Uuid::new_v4()));
    let mut file = fs::File::create_new(&tmp).map_err(|_| Problem::StorageFailed)?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(&serde_json::to_vec(value)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result.map_err(|_| Problem::StorageFailed)
}

fn cached(path: &Path, folders: &[Folder], ttl: Duration) -> Option<Index> {
    let file = fs::File::open(path).ok()?;
    let age = file.metadata().ok()?.modified().ok()?.elapsed().ok()?;
    if age >= ttl {
        return None;
    }
    let mut data = Vec::new();
    file.take(16 * 1024 * 1024).read_to_end(&mut data).ok()?;
    let catalog: Cache = serde_json::from_slice(&data).ok()?;
    (catalog.folders == folders && catalog.index.entries.len() <= 1000).then_some(catalog.index)
}

pub(super) fn list(
    config: &Path,
    cache: &Path,
    change: Option<ScanChange>,
) -> Result<Catalog, Problem> {
    load_catalog(config, cache, change, select_folder)
}

fn load_catalog(
    config: &Path,
    cache: &Path,
    change: Option<ScanChange>,
    pick: impl FnOnce() -> Result<Option<PathBuf>, Problem>,
) -> Result<Catalog, Problem> {
    let _lock = SCANNER.try_lock().map_err(|_| Problem::ScanFailed)?;
    let prefs = config.join("scan-folders.json");
    let file = cache.join("applications-v2.json");
    let mut folders: Vec<Folder> = match fs::read(&prefs) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| Problem::StorageFailed)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        Err(_) => return Err(Problem::StorageFailed),
    };
    if folders.len() > 8 || folders.iter().any(|f| !local(&f.path)) {
        return Err(Problem::InvalidFolder);
    }
    let changed = match &change {
        Some(ScanChange::AddFolder {}) => match pick()? {
            Some(path) => add_folder(&mut folders, &path)?,
            None => false,
        },
        Some(ScanChange::RemoveFolder { id }) => {
            let i = folders
                .iter()
                .position(|f| &f.id == id)
                .ok_or(Problem::InvalidFolder)?;
            folders.remove(i);
            true
        }
        _ => false,
    };
    if !changed
        && !matches!(change, Some(ScanChange::Refresh {}))
        && let Some(index) = cached(&file, &folders, TTL)
    {
        let mut result = materialize(index, folders, true);
        result.age_seconds = fs::metadata(&file)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|m| m.elapsed().ok())
            .unwrap_or(TTL)
            .as_secs();
        return Ok(result);
    }
    let index = scan(&folders)?;
    if changed {
        write_json(&prefs, &folders)?;
    }
    let data = Cache { folders, index };
    if fs::create_dir_all(cache).is_ok() && write_json(&file, &data).is_err() {
        let _ = fs::remove_file(&file);
    }
    Ok(materialize(data.index, data.folders, false))
}

#[cfg(test)]
pub(super) fn local_scan() -> Result<Vec<Selection>, Problem> {
    Ok(materialize(scan(&[])?, vec![], false).items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn cache_validation_reissues_ids_and_rejects_stale_entries() {
        let root = crate::tests::Temp::new("catalog");
        let app = root.0.join("助手 B.exe");
        fs::write(&app, b"fixture").unwrap();
        let mut folders = Vec::new();
        assert!(add_folder(&mut folders, &root.0).unwrap());
        assert!(!add_folder(&mut folders, &root.0).unwrap());
        for path in [r"C:\", r"\\server\not-local", "relative", "C:/"] {
            assert!(matches!(
                add_folder(&mut folders, Path::new(path)),
                Err(Problem::InvalidFolder)
            ));
        }
        assert!(
            serde_json::from_str::<ScanChange>(r#"{"kind":"addFolder","path":"C:\\unapproved"}"#)
                .is_err()
        );
        let cache = root.0.join("fixture.json");
        let data = Cache {
            folders,
            index: Index {
                entries: vec![
                    ("A".into(), app.clone(), Some("http://invalid.test/".into())),
                    ("B".into(), app.clone(), None),
                ],
                limited: false,
            },
        };
        write_json(&cache, &data).unwrap();
        assert!(cached(&cache, &[], TTL).is_none());
        assert!(cached(&cache, &data.folders, Duration::ZERO).is_none());
        let read = || materialize(cached(&cache, &data.folders, TTL).unwrap(), vec![], true);
        let first = read();
        assert_eq!(first.items.len(), 1);
        assert!(first.icons.is_empty());
        assert_ne!(first.items[0].selection_id, read().items[0].selection_id);
        fs::remove_file(app).unwrap();
        assert!(read().items.is_empty());
        fs::write(&cache, b"{").unwrap();
        assert!(cached(&cache, &data.folders, TTL).is_none());
        fs::remove_file(cache).unwrap();
    }

    #[test]
    #[ignore = "scans the real Windows application catalog, reports only counts and timings"]
    fn windows_catalog_roundtrip() {
        let dir = crate::tests::Temp::new("catalog-live");
        let programs = dir.0.join("测试 Programs");
        let nested = programs.join("one/two");
        let deep = nested.join("three");
        fs::create_dir_all(&deep).unwrap();
        let target = nested.join("fixture-windows.exe");
        let ignored = deep.join("fixture-deep.exe");
        fs::write(&target, b"non-executable fixture").unwrap();
        fs::write(&ignored, b"non-executable fixture").unwrap();
        let prefs = dir.0.join("scan-folders.json");
        let cache = dir.0.join("applications-v2.json");
        let config = dir.0.join("config.json");
        fs::write(&config, b"untouched").unwrap();

        let start = Instant::now();
        let first = load_catalog(&dir.0, &dir.0, Some(ScanChange::AddFolder {}), || {
            Ok(Some(programs.clone()))
        })
        .unwrap();
        let cold = start.elapsed();
        let id = first.folders.as_ref().unwrap()[0].id.clone();
        let contains = |catalog: &Catalog| {
            catalog
                .items
                .iter()
                .any(|s| s.app.display_name == "fixture-windows.exe")
        };
        assert!(contains(&first) && !first.cached);
        assert!(
            !first
                .items
                .iter()
                .any(|s| s.app.display_name == "fixture-deep.exe")
        );
        assert!(!first.icons.is_empty());
        let start = Instant::now();
        let warm = list(&dir.0, &dir.0, None).unwrap();
        let elapsed = start.elapsed();
        assert!(warm.cached && contains(&warm));
        assert_eq!(warm.icons, first.icons);
        assert_eq!(warm.items.len(), first.items.len());
        println!(
            "Windows catalog: items={} icons={} scan={cold:?} cached={elapsed:?}",
            warm.items.len(),
            warm.icons.len()
        );
        let packaged: Vec<_> = warm.items.iter().filter(|s| s.store.is_some()).collect();
        let desktop = packaged
            .iter()
            .filter(|s| s.store == Some(crate::selection::store::Kind::Desktop))
            .count();
        let icons = packaged
            .iter()
            .filter(|s| warm.icons.contains_key(&s.app.app_key))
            .count();
        println!(
            "Registered Windows apps: {} desktop={desktop} icons={icons}",
            packaged.len()
        );
        for entry in packaged {
            assert!(entry.app.store_id().is_some());
            entry.recheck().unwrap();
        }
        let cancel =
            load_catalog(&dir.0, &dir.0, Some(ScanChange::AddFolder {}), || Ok(None)).unwrap();
        assert!(cancel.cached && contains(&cancel));
        assert!(
            list(
                &dir.0,
                &dir.0,
                Some(ScanChange::RemoveFolder {
                    id: "unknown".into()
                })
            )
            .is_err()
        );
        let removed = list(&dir.0, &dir.0, Some(ScanChange::RemoveFolder { id })).unwrap();
        assert!(!contains(&removed) && removed.folders.unwrap().is_empty());
        assert_eq!(fs::read(&config).unwrap(), b"untouched");
        fs::write(&cache, b"{").unwrap();
        assert!(!list(&dir.0, &dir.0, None).unwrap().cached);
        assert!(list(&dir.0, &dir.0, None).unwrap().cached);
        assert!(
            !list(&dir.0, &dir.0, Some(ScanChange::Refresh {}))
                .unwrap()
                .cached
        );
        for f in [prefs, cache, target, ignored] {
            fs::remove_file(f).unwrap();
        }
        for folder in [&deep, &nested, &programs.join("one"), &programs] {
            fs::remove_dir(folder).unwrap();
        }
    }
}
