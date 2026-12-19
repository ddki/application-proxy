use crate::storage::Problem;
use proxy_core::identity::Application;
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(windows)]
pub(crate) mod store;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Selection {
    pub selection_id: String,
    pub app: Application,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[cfg(windows)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub store: Option<store::Kind>,
}

impl Selection {
    pub fn recheck(&self) -> Result<Application, Problem> {
        Self::verify(&self.app)
    }

    pub fn verify(expected: &Application) -> Result<Application, Problem> {
        #[cfg(windows)]
        if expected.store_id().is_some() {
            store::registered(expected)?;
            return Ok(expected.clone());
        }
        let current = Self::new(Path::new(&expected.location))?;
        if &current.app != expected {
            return Err(Problem::InvalidSelection);
        }
        Ok(current.app)
    }

    pub fn program(expected: &Application) -> Result<Application, Problem> {
        #[cfg(windows)]
        if expected.store_id().is_some() {
            return store::desktop(&store::registered(expected)?)
                .ok_or(Problem::StoreProxyUnsupported);
        }
        Self::verify(expected).map_err(|_| Problem::MissingApp)
    }

    pub fn new(path: &Path) -> Result<Self, Problem> {
        let path = dunce::canonicalize(path).map_err(|_| Problem::InvalidSelection)?;
        #[cfg(target_os = "macos")]
        let path = if path.is_dir()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        {
            bundle_executable(&path)?
        } else {
            path
        };
        let metadata = path.metadata().map_err(|_| Problem::InvalidSelection)?;
        if !metadata.is_file() {
            return Err(Problem::InvalidSelection);
        }
        #[cfg(windows)]
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        {
            return Err(Problem::InvalidSelection);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return Err(Problem::InvalidSelection);
            }
        }
        Ok(Self {
            selection_id: uuid::Uuid::new_v4().to_string(),
            app: Application::from_path(&path)?,
            label: None,
            #[cfg(windows)]
            store: None,
        })
    }
}

#[cfg(any(target_os = "macos", test))]
fn bundle_executable(path: &Path) -> Result<PathBuf, Problem> {
    let info = plist::Value::from_file(path.join("Contents/Info.plist"))
        .map_err(|_| Problem::InvalidSelection)?;
    let name = info
        .as_dictionary()
        .and_then(|d| d.get("CFBundleExecutable"))
        .and_then(|n| n.as_string())
        .filter(|n| Path::new(n).file_name().and_then(|s| s.to_str()) == Some(*n))
        .ok_or(Problem::InvalidSelection)?;
    let executable = dunce::canonicalize(path.join("Contents/MacOS").join(name))
        .map_err(|_| Problem::InvalidSelection)?;
    if !executable.starts_with(path) {
        return Err(Problem::InvalidSelection);
    }
    Ok(executable)
}

#[test]
fn bundle_requires_a_local_main_executable_and_rejects_paths_and_escaping_links() {
    use std::fs;
    let root = std::env::temp_dir().join(format!("{}.app", uuid::Uuid::new_v4()));
    let bin = root.join("Contents/MacOS");
    fs::create_dir_all(&bin).unwrap();
    let root = dunce::canonicalize(&root).unwrap();
    let metadata = root.join("Contents/Info.plist");
    let main = bin.join("助手.exe");
    fs::write(&main, b"test").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&main, fs::Permissions::from_mode(0o700)).unwrap();
    }
    let write_entry = |name: &str| {
        let mut fields = plist::Dictionary::new();
        fields.insert("CFBundleExecutable".into(), name.into());
        plist::Value::Dictionary(fields)
            .to_file_binary(&metadata)
            .unwrap();
    };
    for invalid in ["../MacOS/助手.exe", ".", "", "missing"] {
        write_entry(invalid);
        assert!(matches!(
            bundle_executable(&root),
            Err(Problem::InvalidSelection)
        ));
    }
    write_entry("助手.exe");
    let executable = bundle_executable(&root).unwrap();
    assert_eq!(executable, dunce::canonicalize(&main).unwrap());
    assert_eq!(
        Selection::new(&executable).unwrap().app,
        Selection::new(&bin.join("./助手.exe")).unwrap().app
    );
    #[cfg(target_os = "macos")]
    assert_eq!(
        Selection::new(&root).unwrap().app,
        Selection::new(&executable).unwrap().app
    );
    fs::remove_file(&main).unwrap();
    assert!(bundle_executable(&root).is_err());
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(std::env::current_exe().unwrap(), &main).unwrap();
        assert!(bundle_executable(&root).is_err());
        fs::remove_file(&main).unwrap();
    }
    fs::remove_file(metadata).unwrap();
    fs::remove_dir(bin).unwrap();
    fs::remove_dir(root.join("Contents")).unwrap();
    fs::remove_dir(root).unwrap();
}

#[cfg(windows)]
const PICKER: &str = r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
[System.Windows.Forms.Application]::EnableVisualStyles()
$dialog = New-Object System.Windows.Forms.OpenFileDialog
try {
    $dialog.Filter = 'Applications (*.exe)|*.exe'
    $dialog.Multiselect = $env:APP_PROXY_MULTI -eq '1'
    $dialog.DereferenceLinks = $false
    $files = @()
    if ($dialog.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK) {
        $files = @($dialog.FileNames)
    }
    $json = ConvertTo-Json -InputObject $files -Compress
    $bytes = [Text.Encoding]::UTF8.GetBytes($json)
    [Console]::OpenStandardOutput().Write($bytes, 0, $bytes.Length)
} finally {
    $dialog.Dispose()
}
"#;

#[cfg(windows)]
pub fn powershell(script: &str) -> Result<Command, Problem> {
    use std::os::windows::process::CommandExt;
    let system = std::env::var_os("SystemRoot").ok_or(Problem::PickerUnavailable)?;
    let mut command =
        Command::new(PathBuf::from(system).join(r"System32\WindowsPowerShell\v1.0\powershell.exe"));
    command
        .creation_flags(0x08000000) // CREATE_NO_WINDOW for the console, not the picker
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-STA",
            "-Command",
            script,
        ]);
    Ok(command)
}

#[cfg(windows)]
fn dialog(multiple: bool) -> Result<Command, Problem> {
    let mut command = powershell(PICKER)?;
    command.env("APP_PROXY_MULTI", if multiple { "1" } else { "0" });
    Ok(command)
}

#[cfg(all(test, windows))]
#[test]
fn native_picker_encodes_cancel_and_multiple_unicode_names() {
    // Exercise the actual dialog setup and pipe encoding without opening an interactive window.
    for (multiple, names) in [(false, vec![]), (true, vec!["a file.exe", "助手.exe"])] {
        let script=PICKER.replace("$dialog.ShowDialog()", "([System.Windows.Forms.DialogResult]::Cancel)")
            .replace("$json = ConvertTo-Json", "if ($dialog.Multiselect) { $files = @('a file.exe','助手.exe') }; $json = ConvertTo-Json");
        let out = powershell(&script)
            .unwrap()
            .env("APP_PROXY_MULTI", if multiple { "1" } else { "0" })
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            serde_json::from_slice::<Vec<String>>(&out.stdout).unwrap(),
            names
        );
    }
}

#[cfg(target_os = "macos")]
fn dialog(multiple: bool) -> Result<Command, Problem> {
    let mut command = Command::new("/usr/bin/osascript");
    command.args([
        "-l",
        "JavaScript",
        "-e",
        r#"
function run(argv) {
    const ui = Application.currentApplication()
    ui.includeStandardAdditions = true
    const multiple = argv[0] === "1"
    try {
        const paths = ui.chooseFile({multipleSelectionsAllowed: multiple})
        return JSON.stringify((multiple ? paths : [paths]).map(p => p.toString()))
    } catch (e) {
        if (e.errorNumber === -128) return "[]"
        throw e
    }
}"#,
        if multiple { "1" } else { "0" },
    ]);
    Ok(command)
}

#[cfg(any(windows, target_os = "macos"))]
pub fn pick(multiple: bool) -> Result<Vec<PathBuf>, Problem> {
    let output = dialog(multiple)?
        .output()
        .map_err(|_| Problem::PickerUnavailable)?;
    if !output.status.success() {
        return Err(Problem::PickerUnavailable);
    }
    serde_json::from_slice(&output.stdout).map_err(|_| Problem::PickerUnavailable)
}

#[cfg(target_os = "linux")]
pub fn pick(multiple: bool) -> Result<Vec<PathBuf>, Problem> {
    let separator = uuid::Uuid::new_v4().to_string();
    let mut command = Command::new("/usr/bin/zenity");
    command.arg("--file-selection");
    if multiple {
        command
            .arg("--multiple")
            .arg(format!("--separator={separator}"));
    }
    let output = command.output().map_err(|_| Problem::PickerUnavailable)?;
    if output.status.code() == Some(1) {
        return Ok(vec![]);
    }
    if !output.status.success() {
        return Err(Problem::PickerUnavailable);
    }
    let raw = std::str::from_utf8(&output.stdout).map_err(|_| Problem::InvalidSelection)?;
    Ok(raw
        .strip_suffix('\n')
        .unwrap_or(raw)
        .split(&separator)
        .map(PathBuf::from)
        .collect())
}
