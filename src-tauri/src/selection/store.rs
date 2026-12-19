//! Windows package identities survive updates that move the executable.
use super::*;
use quick_xml::{Reader, events::Event};
use windows::{ApplicationModel::AppInfo, core::HSTRING};

#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Desktop,
    System,
}

pub fn registered(app: &Application) -> Result<AppInfo, Problem> {
    app.validate()?;
    let id = HSTRING::from(app.store_id().ok_or(Problem::InvalidSelection)?);
    let info = AppInfo::GetFromAppUserModelId(&id).map_err(|_| Problem::MissingApp)?;
    if info.AppUserModelId().ok().as_ref() != Some(&id) {
        return Err(Problem::MissingApp);
    }
    Ok(info)
}

pub fn select(location: &str, label: &str) -> Result<Selection, Problem> {
    let app = Application {
        location: location.to_owned(),
        app_key: location.to_owned(),
        display_name: label.to_owned(),
    };
    let info = registered(&app)?;
    let kind = if desktop(&info).is_some() {
        Kind::Desktop
    } else {
        Kind::System
    };
    Ok(Selection {
        selection_id: uuid::Uuid::new_v4().to_string(),
        label: Some(label.to_owned()),
        app,
        store: Some(kind),
    })
}

// Only a full-trust desktop entry may receive a per-process environment.
// Read the installed manifest again at launch. Never use a cached exe path.
fn executable(xml: &[u8], id: &str) -> Option<PathBuf> {
    let mut reader = Reader::from_reader(xml);
    loop {
        match reader.read_event().ok()? {
            Event::Start(entry) | Event::Empty(entry)
                if entry.local_name().as_ref() == "Application" =>
            {
                let mut matches_id = false;
                let mut full = false;
                let mut behavior = None;
                let mut medium = None;
                let mut exe = None;
                for attr in entry.attributes() {
                    let attr = attr.ok()?;
                    let value = attr.value.as_ref();
                    match attr.key.local_name().as_ref() {
                        "Id" => matches_id = value == id,
                        "EntryPoint" => full = value == "Windows.FullTrustApplication",
                        "TrustLevel" => medium = Some(value == "mediumIL"),
                        "RuntimeBehavior" => {
                            behavior = Some(matches!(value, "packagedClassicApp" | "win32App"))
                        }
                        "Executable" => exe = Some(PathBuf::from(value)),
                        _ => {}
                    }
                }
                if matches_id {
                    let exe = exe?;
                    if !medium.unwrap_or(full)
                        || !behavior.unwrap_or(full)
                        || !exe
                            .components()
                            .all(|c| matches!(c, std::path::Component::Normal(_)))
                        || !exe.extension()?.eq_ignore_ascii_case("exe")
                    {
                        return None;
                    }
                    return Some(exe);
                }
            }
            Event::Eof => return None,
            _ => {}
        }
    }
}

pub fn desktop(info: &AppInfo) -> Option<Application> {
    let root = info.Package().ok()?.InstalledPath().ok()?.to_os_string();
    let root = dunce::canonicalize(root).ok()?;
    let xml = std::fs::read(root.join("AppxManifest.xml")).ok()?;
    let relative = executable(&xml, &info.Id().ok()?.to_string())?;
    let app = Selection::new(&root.join(relative)).ok()?.app;
    Path::new(&app.location).starts_with(root).then_some(app)
}

pub fn activate(info: &AppInfo) -> Result<(), Problem> {
    let id = info.AppUserModelId().map_err(|_| Problem::MissingApp)?;
    let entries = info
        .Package()
        .and_then(|p| p.GetAppListEntriesAsync())
        .and_then(|op| op.join())
        .map_err(|_| Problem::MissingApp)?;
    let entry = entries
        .into_iter()
        .find(|e| e.AppUserModelId().ok().as_ref() == Some(&id))
        .ok_or(Problem::MissingApp)?;
    match entry.LaunchAsync().and_then(|op| op.join()) {
        Ok(true) => Ok(()),
        _ => Err(Problem::LaunchFailed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_matching_desktop_entry_can_supply_a_program() {
        let manifest = br#"<Applications>
          <Application Id="First" Executable="app.exe" EntryPoint="My.App"/>
          <Application Id="Second" Executable="bin\tool.exe" EntryPoint="Windows.FullTrustApplication"/>
          <Application Id="Third" Executable="..\escape.exe" EntryPoint="Windows.FullTrustApplication"/>
          <Application Id="Fourth" Executable="app.exe" uap10:TrustLevel="appContainer" uap10:RuntimeBehavior="win32App"/>
          <Application Id="Other" Executable="other.exe" uap10:TrustLevel="mediumIL" uap10:RuntimeBehavior="win32App"/>
        </Applications>"#;
        for id in ["First", "Third", "Fourth", "Missing"] {
            assert!(executable(manifest, id).is_none());
        }
        assert_eq!(
            executable(manifest, "Second").unwrap(),
            Path::new(r"bin\tool.exe")
        );
        assert_eq!(
            executable(manifest, "Other").unwrap(),
            Path::new("other.exe")
        );
    }

    #[test]
    fn invalid_ids_never_become_commands_or_local_paths() {
        for id in [
            "",
            "test!App",
            "test_8wekyb3d8bbwe!a/b",
            "test_8wekyb3d8bbwe!a --help",
            "test_8wekyb3d8bbwe!a!b",
        ] {
            assert!(select(&format!(r"shell:AppsFolder\{id}"), "Invalid").is_err());
        }
    }
}
