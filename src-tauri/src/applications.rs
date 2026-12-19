//! Local launch entries only. Never run a discovered command or accept a root from the webview.
use crate::{selection::Selection, storage::Problem};
use std::path::PathBuf;

#[cfg(windows)]
mod windows;

#[derive(Default, serde::Serialize)]
pub struct Catalog {
    pub items: Vec<Selection>,
    pub icons: std::collections::HashMap<String, String>,
    pub folders: Option<Vec<Folder>>,
    pub cached: bool,
    pub age_seconds: u64,
    pub limited: bool,
}

#[derive(serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Folder {
    id: String,
    path: PathBuf,
}

#[derive(serde::Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ScanChange {
    Refresh {},
    #[cfg(windows)]
    AddFolder {},
    #[cfg(windows)]
    RemoveFolder {
        id: String,
    },
}

pub fn list(
    config: &std::path::Path,
    cache: &std::path::Path,
    change: Option<ScanChange>,
) -> Result<Catalog, Problem> {
    #[cfg(windows)]
    {
        windows::list(config, cache, change)
    }
    #[cfg(not(windows))]
    {
        let _ = (config, cache, change);
        Ok(Catalog {
            items: scan()?,
            ..Default::default()
        })
    }
}

#[cfg(unix)]
type Entry = (String, PathBuf);

#[cfg(unix)]
pub fn scan() -> Result<Vec<Selection>, Problem> {
    let mut entries = entries()?;
    entries.sort_unstable();
    let mut seen = std::collections::HashSet::new();
    let mut result = Vec::new();
    for (label, path) in entries {
        if !path.is_absolute() {
            continue;
        }
        let Ok(mut item) = Selection::new(&path) else {
            continue;
        };
        if seen.insert(item.app.app_key.clone()) {
            if !label.trim().is_empty() && !label.chars().any(char::is_control) {
                item.label = Some(label);
            }
            result.push(item);
        }
    }
    Ok(result)
}

#[cfg(all(test, windows))]
use windows::local_scan as scan;

#[cfg(unix)]
fn visit(
    root: &std::path::Path,
    depth: u8,
    extension: &str,
    accept: &mut impl FnMut(std::fs::DirEntry),
) {
    let Ok(files) = std::fs::read_dir(root) else {
        return;
    };
    for entry in files.flatten() {
        let path = entry.path();
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(extension))
        {
            accept(entry);
        } else if depth > 0 && entry.file_type().is_ok_and(|ft| ft.is_dir()) {
            visit(&path, depth - 1, extension, accept);
        }
    }
}

#[cfg(target_os = "macos")]
fn entries() -> Result<Vec<Entry>, Problem> {
    let mut result = Vec::new();
    let mut add = |entry: std::fs::DirEntry| {
        let path = entry.path();
        let label = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        result.push((label, path));
    };
    for root in ["/Applications", "/System/Applications"] {
        visit(root.as_ref(), 3, "app", &mut add);
    }
    if let Some(home) = std::env::var_os("HOME") {
        visit(
            &PathBuf::from(home).join("Applications"),
            3,
            "app",
            &mut add,
        );
    }
    Ok(result)
}

#[cfg(target_os = "linux")]
fn desktop_entry(text: &str) -> Option<Entry> {
    let mut section = false;
    let (mut label, mut command, mut application) = (None, None, false);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            section = line == "[Desktop Entry]";
            continue;
        }
        if !section {
            continue;
        }
        match line.split_once('=') {
            Some(("Hidden" | "NoDisplay", "true")) => return None,
            Some(("Type", "Application")) => application = true,
            Some(("Name", s)) => label = Some(s.to_owned()),
            Some(("Exec", s)) => command = Some(s.trim()),
            _ => {}
        }
    }
    if !application {
        return None;
    }
    let command = command?;
    let file = if let Some(quoted) = command.strip_prefix('"') {
        quoted.split_once('"')?.0
    } else {
        command.split_whitespace().next()?
    };
    let mut path = PathBuf::from(file);
    if matches!(
        path.file_name()?.to_str()?,
        "env" | "sh" | "bash" | "flatpak" | "snap" | "xdg-open"
    ) {
        return None;
    }
    if !path.is_absolute() {
        if file.contains('/') {
            return None;
        }
        path = std::env::split_paths(&std::env::var_os("PATH")?)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(file))
            .find(|p| p.is_file())?;
    }
    Some((label?, path))
}

#[cfg(target_os = "linux")]
fn entries() -> Result<Vec<Entry>, Problem> {
    let mut result = Vec::new();
    let home = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|s| PathBuf::from(s).join(".local/share")));
    let dirs = std::env::var_os("XDG_DATA_DIRS")
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut seen = std::collections::HashSet::new();
    for root in home
        .into_iter()
        .chain(std::env::split_paths(&dirs))
        .filter(|p| p.is_absolute())
    {
        let apps = root.join("applications");
        visit(&apps, 2, "desktop", &mut |entry| {
            let path = entry.path();
            let Ok(relative) = path.strip_prefix(&apps) else {
                return;
            };
            // Reserve the desktop ID even if the user hid the system entry.
            let id = relative.to_string_lossy().replace('/', "-");
            if seen.insert(id)
                && entry.file_type().is_ok_and(|meta| meta.is_file())
                && entry.metadata().is_ok_and(|m| m.len() < 256 * 1024)
                && let Ok(text) = std::fs::read_to_string(&path)
                && let Some(item) = desktop_entry(&text)
            {
                result.push(item);
            }
        });
    }
    Ok(result)
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn desktop_entries_only_take_the_executable() {
    let input = "[Desktop Entry]\nName=示例\nType=Application\nExec=\"/opt/my app\" %U\n[Desktop Action Extra]\nExec=/bin/sh";
    assert_eq!(
        desktop_entry(input),
        Some(("示例".into(), PathBuf::from("/opt/my app")))
    );
    assert!(desktop_entry(&input.replace("Type=", "Hidden=true\nType=")).is_none());
    assert!(desktop_entry(&input.replace("\"/opt/my app\"", "env test")).is_none());
}

#[cfg(test)]
#[test]
#[ignore = "reads this desktop's launch entries, reports only counts"]
fn local_scan() {
    let apps = scan().unwrap();
    println!("validated applications: {}", apps.len());
    let mut keys = std::collections::HashSet::new();
    for entry in &apps {
        assert!(keys.insert(&entry.app.app_key));
        entry.recheck().unwrap();
    }
    #[cfg(windows)]
    assert!(apps.len() >= 2);
    #[cfg(target_os = "linux")]
    if std::env::var_os("APP_PROXY_SCAN_FIXTURE").is_some() {
        let labels: Vec<_> = apps.iter().map(|s| s.label.as_deref()).collect();
        assert_eq!(labels, [Some("Alpha"), Some("Beta")]);
    }
    #[cfg(windows)]
    let apps: Vec<_> = apps.into_iter().filter(|s| s.store.is_none()).collect();
    if apps.len() >= 2 {
        use crate::session::{Change, Session};
        use proxy_core::model::{Auth, Kind, Policy};
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let mut session = Session::open(&dir).unwrap();
        let saved = session
            .apply(
                0,
                Change::Proxy {
                    id: None,
                    name: "test".into(),
                    kind: Kind::Http,
                    host: "localhost".into(),
                    port: 8080,
                    auth: Auth::None,
                },
                None,
            )
            .unwrap();
        let picked = session.remember(apps);
        let manual = session
            .select(&[PathBuf::from(&picked[1].app.location)])
            .unwrap();
        assert!(picked[1].selection_id == manual[0].selection_id);
        let create = Change::Rule {
            id: None,
            selection_ids: vec![
                picked[0].selection_id.clone(),
                manual[0].selection_id.clone(),
            ],
            proxy_id: saved.proxies[0].id.clone(),
            on_failure: Policy::Block,
        };
        let result = session.apply(1, create, None).unwrap();
        assert_eq!(result.rules.len(), 2);
        assert_eq!(result.revision, 2);
        drop(session);
        assert_eq!(Session::open(&dir).unwrap().config().rules.len(), 2);
        for name in ["config.json", "writer.lock"] {
            std::fs::remove_file(dir.join(name)).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
}
