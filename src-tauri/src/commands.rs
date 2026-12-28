use crate::{
    selection::Selection,
    session::{Change, Desktop, Exit, Session, Snapshot},
    storage::Problem,
    vault::{Action, Intent, Password},
};
use proxy_core::model::{Auth, Kind, Policy};
use serde::Deserialize;
use serde::Serialize;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State, Window, WindowEvent};

pub fn window_event(window: &Window, event: &WindowEvent) {
    if window.label() != "main" {
        return;
    }
    if let WindowEvent::CloseRequested { api, .. } = event {
        api.prevent_close();
        #[cfg(any(windows, target_os = "linux"))]
        if crate::desktop_options::hide_on_close(window) {
            return;
        }
        prompt_exit(window.app_handle());
    }
}

#[tauri::command]
pub async fn scan_applications(
    app: AppHandle,
    state: State<'_, Desktop>,
    change: Option<crate::applications::ScanChange>,
) -> Result<crate::applications::Catalog, Problem> {
    {
        let mut guard = state.0.lock().map_err(|_| Problem::StorageFailed)?;
        guard.writable()?.as_ref().ok_or(Problem::StorageFailed)?;
    }
    let config = app
        .path()
        .app_config_dir()
        .map_err(|_| Problem::StorageFailed)?;
    let cache = app
        .path()
        .app_cache_dir()
        .map_err(|_| Problem::StorageFailed)?;
    let mut catalog = tauri::async_runtime::spawn_blocking(move || {
        crate::applications::list(&config, &cache, change)
    })
    .await
    .map_err(|_| Problem::ScanFailed)??;
    let mut guard = state.0.lock().map_err(|_| Problem::StorageFailed)?;
    catalog.items = guard
        .writable()?
        .as_mut()
        .ok_or(Problem::StorageFailed)?
        .remember(catalog.items);
    Ok(catalog)
}

#[tauri::command]
pub fn proxy_snapshot(
    app: tauri::AppHandle,
    state: State<'_, Desktop>,
) -> Result<Snapshot, Problem> {
    let mut guard = state.0.lock().map_err(|_| Problem::StorageFailed)?;
    if let Some(session) = guard.readable()? {
        return Ok(session.snapshot());
    }
    let dir = app
        .path()
        .app_config_dir()
        .map_err(|_| Problem::StorageFailed)?;
    Ok(guard
        .writable()?
        .insert(Session::open_desktop(&dir)?)
        .snapshot())
}

#[tauri::command]
pub async fn pick_application(
    state: State<'_, Desktop>,
    multiple: bool,
) -> Result<Vec<Selection>, Problem> {
    let paths = tauri::async_runtime::spawn_blocking(move || crate::selection::pick(multiple))
        .await
        .map_err(|_| Problem::PickerUnavailable)??;
    state
        .0
        .lock()
        .map_err(|_| Problem::StorageFailed)?
        .writable()?
        .as_mut()
        .ok_or(Problem::StorageFailed)?
        .select(&paths)
}

#[derive(Deserialize)]
#[serde(
    tag = "mode",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Login {
    None {},
    Password {
        username: String,
        #[serde(default)]
        secret_action: Action,
        #[serde(default)]
        remember: bool,
        password: Option<Password>,
    },
}

impl Login {
    fn split(self) -> (Auth, Intent, Option<Password>) {
        match self {
            Self::None {} => (Auth::None, Intent::default(), None),
            Self::Password {
                username,
                secret_action,
                remember,
                password,
            } => (
                Auth::Password { username },
                Intent {
                    action: secret_action,
                    remember,
                },
                password,
            ),
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveProxy {
    revision: u64,
    id: Option<String>,
    name: String,
    kind: Kind,
    host: String,
    port: u16,
    auth: Login,
    confirmation: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveRule {
    revision: u64,
    id: Option<String>,
    #[serde(default)]
    selection_ids: Vec<String>,
    app_key: Option<String>,
    proxy_id: String,
    on_failure: Policy,
    confirmation: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    revision: u64,
    id: String,
    confirmation: Option<String>,
}

fn apply(
    state: State<'_, Desktop>,
    revision: u64,
    change: Change,
    confirmation: Option<String>,
) -> Result<Snapshot, Problem> {
    apply_edit(
        state,
        revision,
        change,
        confirmation,
        Intent::default(),
        None,
    )
}

fn apply_edit(
    state: State<'_, Desktop>,
    revision: u64,
    change: Change,
    confirmation: Option<String>,
    intent: Intent,
    password: Option<Password>,
) -> Result<Snapshot, Problem> {
    let mut guard = state.0.lock().map_err(|_| Problem::StorageFailed)?;
    let session = guard.writable()?.as_mut().ok_or(Problem::StorageFailed)?;
    if let Err(problem) = session.apply_edit(revision, change, confirmation, intent, password) {
        if matches!(
            problem,
            Problem::ApplyFailed | Problem::AttributionUnavailable
        ) {
            let _ = guard.retry_cleanup();
        }
        return Err(problem);
    }
    Ok(session.snapshot())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckRule {
    revision: u64,
    id: String,
}

#[tauri::command]
pub fn retry_credentials(state: State<'_, Desktop>) -> Result<Snapshot, Problem> {
    let mut guard = state.0.lock().map_err(|_| Problem::StorageFailed)?;
    let session = guard.writable()?.as_mut().ok_or(Problem::StorageFailed)?;
    session.retry_credentials()?;
    Ok(session.snapshot())
}

#[tauri::command]
pub fn retry_cleanup(state: State<'_, Desktop>) -> Result<Snapshot, Problem> {
    let mut guard = state.0.lock().map_err(|_| Problem::StorageFailed)?;
    guard.retry_cleanup()?;
    Ok(guard
        .writable()?
        .as_ref()
        .ok_or(Problem::StorageFailed)?
        .snapshot())
}

#[tauri::command]
pub fn check_rule(state: State<'_, Desktop>, request: CheckRule) -> Result<(), Problem> {
    state
        .0
        .lock()
        .map_err(|_| Problem::StorageFailed)?
        .writable()?
        .as_ref()
        .ok_or(Problem::StorageFailed)?
        .check_rule(request.revision, &request.id)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LaunchRequest {
    revision: u64,
    key: String,
    #[serde(default)]
    rule_id: Option<String>,
}

#[tauri::command]
pub async fn launch_application(
    app: AppHandle,
    state: State<'_, Desktop>,
    request: LaunchRequest,
) -> Result<crate::launcher::LaunchMode, Problem> {
    let plan = state
        .0
        .lock()
        .map_err(|_| Problem::StorageFailed)?
        .writable()?
        .as_ref()
        .ok_or(Problem::StorageFailed)?
        .launch_plan_for(request.revision, &request.key, request.rule_id.as_deref())?;
    let data = app
        .path()
        .app_local_data_dir()
        .map_err(|_| Problem::StorageFailed)?;
    tauri::async_runtime::spawn_blocking(move || plan.start(&data))
        .await
        .map_err(|_| Problem::LaunchFailed)?
}

#[tauri::command]
pub fn update_shortcuts(
    state: State<'_, Desktop>,
    revision: u64,
    change: crate::launcher::ShortcutEdit,
) -> Result<Snapshot, Problem> {
    let mut guard = state.0.lock().map_err(|_| Problem::StorageFailed)?;
    let session = guard.writable()?.as_mut().ok_or(Problem::StorageFailed)?;
    session.update_shortcuts(revision, change)?;
    Ok(session.snapshot())
}

#[tauri::command]
pub fn save_proxy(state: State<'_, Desktop>, request: SaveProxy) -> Result<Snapshot, Problem> {
    let (auth, intent, password) = request.auth.split();
    apply_edit(
        state,
        request.revision,
        Change::Proxy {
            id: request.id,
            name: request.name,
            kind: request.kind,
            host: request.host,
            port: request.port,
            auth,
        },
        request.confirmation,
        intent,
        password,
    )
}
#[tauri::command]
pub fn save_rule(state: State<'_, Desktop>, request: SaveRule) -> Result<Snapshot, Problem> {
    let change = if request.id.is_none()
        && request.selection_ids.is_empty()
        && let Some(app_key) = request.app_key
    {
        Change::AddEntry {
            app_key,
            proxy_id: request.proxy_id,
            on_failure: request.on_failure,
        }
    } else {
        Change::Rule {
            id: request.id,
            selection_ids: request.selection_ids,
            proxy_id: request.proxy_id,
            on_failure: request.on_failure,
        }
    };
    apply(state, request.revision, change, request.confirmation)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SelectRule {
    revision: u64,
    id: String,
    confirmation: Option<String>,
}

#[tauri::command]
pub fn select_rule(state: State<'_, Desktop>, request: SelectRule) -> Result<Snapshot, Problem> {
    apply(
        state,
        request.revision,
        Change::SelectRule { id: request.id },
        request.confirmation,
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Enable {
    revision: u64,
    id: String,
    enabled: bool,
    confirmation: Option<String>,
}

#[tauri::command]
pub fn set_rule_enabled(state: State<'_, Desktop>, request: Enable) -> Result<Snapshot, Problem> {
    apply(
        state,
        request.revision,
        Change::Enable {
            id: request.id,
            enabled: request.enabled,
        },
        request.confirmation,
    )
}

#[tauri::command]
pub fn delete_rule(state: State<'_, Desktop>, request: Delete) -> Result<Snapshot, Problem> {
    apply(
        state,
        request.revision,
        Change::DeleteRule { id: request.id },
        request.confirmation,
    )
}
#[tauri::command]
pub fn delete_proxy(state: State<'_, Desktop>, request: Delete) -> Result<Snapshot, Problem> {
    apply(
        state,
        request.revision,
        Change::DeleteProxy { id: request.id },
        request.confirmation,
    )
}

#[derive(Serialize)]
pub(crate) struct RuntimeInfo {
    version: &'static str,
    platform: &'static str,
    arch: &'static str,
    updates: bool,
    install_supported: bool,
}

#[tauri::command]
pub(crate) fn runtime_info(app: AppHandle) -> RuntimeInfo {
    RuntimeInfo {
        version: env!("CARGO_PKG_VERSION"),
        platform: proxy_core::platform_name(std::env::consts::OS),
        arch: std::env::consts::ARCH,
        updates: crate::updates::supported(&app),
        install_supported: crate::updates::install_supported(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ExitAction {
    Request,
    Shown,
    Cancel,
    Confirm,
}

impl Exit {
    fn respond(&mut self, action: ExitAction, token: String) -> Result<bool, Problem> {
        match (&*self, action) {
            (Self::Requested(expected), ExitAction::Shown) if *expected == token => {
                *self = Self::Shown(token)
            }
            (Self::Shown(expected), ExitAction::Cancel) if *expected == token => *self = Self::Idle,
            (Self::Shown(expected), ExitAction::Confirm) if *expected == token => {
                *self = Self::Exiting
            }
            _ => return Err(Problem::StaleRevision),
        }
        Ok(*self == Self::Exiting)
    }
}

#[tauri::command]
pub(crate) fn request_exit(
    app: AppHandle,
    action: ExitAction,
    token: Option<String>,
) -> Result<(), Problem> {
    if matches!(action, ExitAction::Request) {
        prompt_exit(&app);
        return Ok(());
    }
    let exit = app
        .state::<Desktop>()
        .0
        .lock()
        .map_err(|_| Problem::Busy)?
        .exit
        .respond(action, token.ok_or(Problem::StaleRevision)?)?;
    if exit {
        finish_exit(&app, Instant::now());
    }
    Ok(())
}

#[derive(Clone, Serialize)]
struct ExitPrompt {
    token: String,
    affected: Vec<String>,
}

pub(crate) fn prompt_exit(app: &AppHandle) {
    let state = app.state::<Desktop>();
    let Ok(mut owner) = state.0.lock() else {
        return;
    };
    if let Exit::Retry(start) = owner.exit {
        owner.exit = Exit::Exiting;
        drop(owner);
        finish_exit(app, start);
        return;
    }
    if owner.exit != Exit::Idle {
        return;
    }
    let token = uuid::Uuid::new_v4().to_string();
    let affected = owner
        .session
        .as_ref()
        .map(Session::affected)
        .unwrap_or_default();
    owner.exit = Exit::Requested(token.clone());
    drop(owner);
    let _ = app.emit_to(
        "main",
        "confirm-exit",
        ExitPrompt {
            token: token.clone(),
            affected: affected.clone(),
        },
    );
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let state = app.state::<Desktop>();
        let Ok(mut owner) = state.0.lock() else {
            return;
        };
        if owner.exit != Exit::Requested(token) {
            return;
        }
        owner.exit = Exit::Native;
        drop(owner);
        let confirmed = native_confirm(&affected);
        let start = Instant::now();
        let Ok(mut owner) = state.0.lock() else {
            return;
        };
        owner.exit = if confirmed { Exit::Exiting } else { Exit::Idle };
        drop(owner);
        if confirmed {
            finish_exit(&app, start)
        }
    });
}

fn finish_exit(app: &AppHandle, start: Instant) {
    let app = app.clone();
    let mut previous_seconds = None;
    let mut poll = move || {
        let state = app.state::<Desktop>();
        let mut owner = state.0.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let result = owner.shutdown(start, now);
        let fallback = if result.is_err() {
            owner.wait_for_retry(start, now)
        } else {
            None
        };
        drop(owner);
        match result {
            Ok(remaining) if remaining.is_zero() => app.exit(0),
            Ok(remaining) => {
                let seconds = remaining.as_nanos().div_ceil(1_000_000_000) as u64;
                if previous_seconds != Some(seconds) {
                    previous_seconds = Some(seconds);
                    let _ = app.emit_to("main", "exit-progress", seconds);
                }
                return Some(remaining.min(Duration::from_millis(100)));
            }
            Err(_) => {
                if let Some(end) = fallback {
                    let handle = app.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(end.saturating_duration_since(Instant::now()));
                        handle
                            .state::<Desktop>()
                            .0
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .expire_retry(start, Instant::now());
                    });
                }
                let _ = app.emit_to("main", "exit-progress", 0u64);
            }
        }
        None
    };
    // Stop intake synchronously. Only the drain loop needs a worker.
    if let Some(wait) = poll() {
        std::thread::spawn(move || {
            let mut delay = wait;
            loop {
                std::thread::sleep(delay);
                let Some(next) = poll() else { break };
                delay = next;
            }
        });
    }
}

fn exit_notice(affected: &[String]) -> String {
    let mut message = String::from("确认退出 Application Proxy 并放弃未保存的修改？");
    if !affected.is_empty() {
        message.push_str("\n新连接将立即恢复原路径，应用可能直接联网。未完成的下载可能在 30 秒后中断。\n受影响的应用");
        for app in affected {
            message.push('\n');
            message.push_str(app);
        }
    }
    message
}

#[cfg(windows)]
const CONFIRM: &str = r#"
$ErrorActionPreference = 'Stop'
[Console]::InputEncoding = [Text.UTF8Encoding]::new($false)
$message = [Console]::In.ReadToEnd()
if (!$message) { exit 1 }
Add-Type -AssemblyName System.Windows.Forms
$form = New-Object System.Windows.Forms.Form
$form.Text = 'Application Proxy'
$form.StartPosition = 'CenterScreen'
$form.Width = 560
$form.Height = 350
$body = New-Object System.Windows.Forms.TextBox
$body.Multiline = $true
$body.ReadOnly = $true
$body.ScrollBars = 'Vertical'
$body.Dock = 'Fill'
$body.Text = $message.Replace("$([char]10)", [Environment]::NewLine)
$buttons = New-Object System.Windows.Forms.FlowLayoutPanel
$buttons.Dock = 'Bottom'
$buttons.FlowDirection = 'RightToLeft'
$buttons.Height = 42
$ok = New-Object System.Windows.Forms.Button
$ok.Text = '确认退出'
$ok.DialogResult = 'OK'
$cancel = New-Object System.Windows.Forms.Button
$cancel.Text = '取消'
$cancel.DialogResult = 'Cancel'
$buttons.Controls.AddRange(@($ok, $cancel))
$form.Controls.AddRange(@($body, $buttons))
$form.CancelButton = $cancel
$form.AcceptButton = $cancel
if ($form.ShowDialog() -eq 'OK') { exit 0 }
exit 1
"#;

fn native_confirm(affected: &[String]) -> bool {
    use std::{io::Write, process::Stdio};
    #[cfg(windows)]
    let Ok(mut command) = crate::selection::powershell(CONFIRM) else {
        return false;
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut p = std::process::Command::new("/usr/bin/osascript");
        p.args([
            "-e",
            r#"set notice to read POSIX file "/dev/stdin" as «class utf8»
display dialog notice buttons {"取消","确认退出"} default button "取消" cancel button "取消""#,
        ]);
        p
    };
    #[cfg(target_os = "linux")]
    let mut command = {
        let mut p = std::process::Command::new("/usr/bin/zenity");
        p.args([
            "--text-info",
            "--title=Application Proxy",
            "--checkbox=确认退出",
            "--ok-label=退出",
            "--cancel-label=取消",
        ]);
        p
    };
    // Treat application paths as plain input, never script source, arguments or markup.
    let Ok(mut child) = command
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let sent = child
        .stdin
        .take()
        .is_some_and(|mut input| input.write_all(exit_notice(affected).as_bytes()).is_ok());
    child.wait().is_ok_and(|s| s.success()) && sent
}

#[test]
fn reviewing_exit_allows_snapshots_and_cancel_but_no_edits() {
    let mut owner = crate::session::Owner {
        exit: Exit::Requested("a".into()),
        ..Default::default()
    };
    assert!(matches!(owner.writable(), Err(Problem::Busy)));
    assert!(owner.readable().is_ok());
    assert!(!owner.exit.respond(ExitAction::Shown, "a".into()).unwrap());
    assert!(matches!(owner.writable(), Err(Problem::Busy)));
    assert!(!owner.exit.respond(ExitAction::Cancel, "a".into()).unwrap());
    assert!(owner.writable().is_ok());
    owner.exit = Exit::Native;
    assert!(matches!(owner.writable(), Err(Problem::Busy)));
    assert!(owner.exit.respond(ExitAction::Confirm, "a".into()).is_err());
    assert!(!exit_notice(&[]).contains("30 秒"));
    assert!(exit_notice(&["A".into(), "助手".into()]).ends_with("\nA\n助手"));
}

#[cfg(windows)]
#[test]
fn fallback_renders_untrusted_names_as_text_and_defaults_to_cancel() {
    use std::{io::Write, process::Stdio};
    // Run the real native form construction without displaying a window.
    let setup = CONFIRM.split_once("if ($form.ShowDialog()").unwrap().0;
    let script = format!(
        r#"{setup}
if ($form.AcceptButton -ne $cancel -or $form.CancelButton -ne $cancel) {{ exit 1 }}
[Console]::OpenStandardOutput().Write([Text.Encoding]::UTF8.GetBytes($body.Text),0,[Text.Encoding]::UTF8.GetByteCount($body.Text))
$form.Dispose()
"#
    );
    let mut child = crate::selection::powershell(&script)
        .unwrap()
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let message = exit_notice(&[r#"助手 路径\$test '""#.into()]);
    child
        .stdin
        .take()
        .unwrap()
        .write_all(message.as_bytes())
        .unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout)
            .unwrap()
            .replace("\r\n", "\n"),
        message
    );
}

#[test]
fn exit_requires_current_prompt_and_consumes_confirmation() {
    let mut gate = Exit::Requested("a".into());
    assert!(gate.respond(ExitAction::Confirm, "a".into()).is_err());
    assert!(!gate.respond(ExitAction::Shown, "a".into()).unwrap());
    assert!(!gate.respond(ExitAction::Cancel, "a".into()).unwrap());
    assert_eq!(gate, Exit::Idle);
    gate = Exit::Requested("b".into());
    gate.respond(ExitAction::Shown, "b".into()).unwrap();
    assert!(gate.respond(ExitAction::Confirm, "a".into()).is_err());
    assert!(gate.respond(ExitAction::Confirm, "b".into()).unwrap());
    assert!(gate.respond(ExitAction::Confirm, "b".into()).is_err());
}

#[test]
fn credential_ipc_rejects_unrelated_fields_and_invalid_operations() {
    for raw in [
        r#"{"mode":"none","password":"ignored"}"#,
        r#"{"mode":"password","username":"u","credentialRef":"foreign"}"#,
        r#"{"mode":"password","username":"u","secretAction":"import"}"#,
    ] {
        assert!(serde_json::from_str::<Login>(raw).is_err());
    }
    let auth: Login = serde_json::from_str(
        r#"{"mode":"password","username":"u","secretAction":"replace","password":"fixture"}"#,
    )
    .unwrap();
    let (_, intent, secret) = auth.split();
    assert_eq!(intent.action, Action::Replace);
    assert!(!intent.remember);
    assert!(secret.is_some());
}

#[tauri::command]
pub(crate) async fn check_update(app: AppHandle) -> Result<Option<String>, &'static str> {
    if !crate::updates::supported(&app) {
        return Err("unsupported");
    }
    tauri::async_runtime::spawn_blocking(crate::updates::check)
        .await
        .map_err(|_| "check")?
}

#[tauri::command]
pub(crate) async fn install_update(app: AppHandle, version: String) -> Result<(), &'static str> {
    if !crate::updates::supported(&app) {
        return Err("unsupported");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<Desktop>();
        let _guard = crate::updates::reserve()?;
        let mut installer = crate::updates::prepare(&version)?;
        let mut owner = state.0.lock().map_err(|_| "busy")?;
        owner.writable().map_err(|_| "busy")?;
        installer.confirm()?;
        owner.exit = Exit::Exiting;
        drop(owner);
        finish_exit(&app, Instant::now());
        Ok(())
    })
    .await
    .map_err(|_| "install")?
}

#[derive(Serialize)]
pub(crate) struct DesktopOptions {
    pub startup: Option<bool>,
    pub background: bool,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum DesktopOption {
    Startup,
    Background,
}

#[tauri::command]
pub(crate) fn desktop_options(_app: AppHandle) -> Result<DesktopOptions, &'static str> {
    #[cfg(any(windows, target_os = "linux"))]
    return Ok(crate::desktop_options::read(&_app));
    #[cfg(not(any(windows, target_os = "linux")))]
    Err("unsupported")
}

#[tauri::command]
pub(crate) fn set_desktop_option(
    app: AppHandle,
    key: DesktopOption,
    enabled: bool,
) -> Result<DesktopOptions, &'static str> {
    #[cfg(any(windows, target_os = "linux"))]
    {
        crate::desktop_options::set(&app, key, enabled)?;
        Ok(crate::desktop_options::read(&app))
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = (app, key, enabled);
        Err("unsupported")
    }
}

#[cfg(test)]
mod tests {
    use super::LaunchRequest;

    #[test]
    fn launch_request_accepts_the_frontend_rule_id_field() {
        let request: LaunchRequest =
            serde_json::from_str(r#"{"revision":3,"key":"App","ruleId":"r1"}"#).unwrap();
        assert_eq!(request.revision, 3);
        assert_eq!(request.key, "App");
        assert_eq!(request.rule_id.as_deref(), Some("r1"));

        let request: LaunchRequest = serde_json::from_str(r#"{"revision":3,"key":"App"}"#).unwrap();
        assert_eq!(request.rule_id, None);
    }
}
