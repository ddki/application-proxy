use crate::{
    selection::Selection,
    session::{Change, Desktop, Session},
    storage::Problem,
};
use proxy_core::model::{Auth, Config, Kind, Policy};
use serde::Deserialize;
use serde::Serialize;
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, State, Window, WindowEvent};

pub fn window_event(window: &Window, event: &WindowEvent) {
    if window.label() != "main" {
        return;
    }
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            prompt_exit(window.app_handle());
        }
        WindowEvent::DragDrop(event) => dropped(window, event),
        _ => {}
    }
}

pub fn dropped(window: &Window, event: &DragDropEvent) {
    if let DragDropEvent::Drop { paths, .. } = event {
        let state = window.state::<Desktop>();
        let selected = state
            .0
            .lock()
            .ok()
            .and_then(|mut guard| guard.as_mut()?.select(paths).ok());
        let _ = window.emit_to("main", "application-drop", selected);
    }
}

#[tauri::command]
pub fn proxy_snapshot(app: tauri::AppHandle, state: State<'_, Desktop>) -> Result<Config, Problem> {
    let mut guard = state.0.lock().map_err(|_| Problem::StorageFailed)?;
    if guard.is_none() {
        let dir = app
            .path()
            .app_config_dir()
            .map_err(|_| Problem::StorageFailed)?;
        *guard = Some(Session::open(&dir)?);
    }
    Ok(guard
        .as_ref()
        .ok_or(Problem::StorageFailed)?
        .config()
        .clone())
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
        .as_mut()
        .ok_or(Problem::StorageFailed)?
        .select(&paths)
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
    auth: Auth,
    confirmation: Option<String>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SaveRule {
    revision: u64,
    id: Option<String>,
    selection_ids: Vec<String>,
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
) -> Result<Config, Problem> {
    state
        .0
        .lock()
        .map_err(|_| Problem::StorageFailed)?
        .as_mut()
        .ok_or(Problem::StorageFailed)?
        .apply(revision, change, confirmation)
}

#[tauri::command]
pub fn save_proxy(state: State<'_, Desktop>, request: SaveProxy) -> Result<Config, Problem> {
    apply(
        state,
        request.revision,
        Change::Proxy {
            id: request.id,
            name: request.name,
            kind: request.kind,
            host: request.host,
            port: request.port,
            auth: request.auth,
        },
        request.confirmation,
    )
}
#[tauri::command]
pub fn save_rule(state: State<'_, Desktop>, request: SaveRule) -> Result<Config, Problem> {
    apply(
        state,
        request.revision,
        Change::Rule {
            id: request.id,
            selection_ids: request.selection_ids,
            proxy_id: request.proxy_id,
            on_failure: request.on_failure,
        },
        request.confirmation,
    )
}
#[tauri::command]
pub fn delete_rule(state: State<'_, Desktop>, request: Delete) -> Result<Config, Problem> {
    apply(
        state,
        request.revision,
        Change::DeleteRule { id: request.id },
        request.confirmation,
    )
}
#[tauri::command]
pub fn delete_proxy(state: State<'_, Desktop>, request: Delete) -> Result<Config, Problem> {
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
}

#[tauri::command]
pub(crate) fn runtime_info() -> RuntimeInfo {
    RuntimeInfo {
        version: env!("CARGO_PKG_VERSION"),
        platform: proxy_core::platform_name(std::env::consts::OS),
        arch: std::env::consts::ARCH,
    }
}

#[derive(Default, PartialEq, Debug)]
pub(crate) enum Exit {
    #[default]
    Idle,
    Requested(String),
    Shown(String),
    Native,
    Exiting,
}

type ExitGate = std::sync::Mutex<Exit>;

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
        .state::<ExitGate>()
        .lock()
        .map_err(|_| Problem::Busy)?
        .respond(action, token.ok_or(Problem::StaleRevision)?)?;
    if exit {
        finish_exit(&app);
    }
    Ok(())
}

pub(crate) fn prompt_exit(app: &AppHandle) {
    let state = app.state::<ExitGate>();
    let Ok(mut gate) = state.lock() else { return };
    if *gate != Exit::Idle {
        return;
    }
    let token = uuid::Uuid::new_v4().to_string();
    *gate = Exit::Requested(token.clone());
    drop(gate);
    let _ = app.emit_to("main", "confirm-exit", &token);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let state = app.state::<ExitGate>();
        let Ok(mut gate) = state.lock() else { return };
        if *gate != Exit::Requested(token) {
            return;
        }
        *gate = Exit::Native;
        drop(gate);
        let confirmed = native_confirm();
        if let Ok(mut gate) = state.lock() {
            *gate = if confirmed { Exit::Exiting } else { Exit::Idle };
        }
        if confirmed {
            finish_exit(&app)
        }
    });
}

fn finish_exit(app: &AppHandle) {
    // In configuration-only mode the writer is the only session resource.
    let state = app.state::<Desktop>();
    let mut session = state.0.lock().unwrap_or_else(|e| e.into_inner());
    session.take();
    drop(session);
    app.exit(0);
}

fn native_confirm() -> bool {
    #[cfg(windows)]
    let result=crate::selection::powershell(r#"
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
if ([System.Windows.Forms.MessageBox]::Show('退出应用并放弃未保存的修改？','Application Proxy','YesNo','Question','Button2') -eq 'Yes') { exit 0 }
exit 1
"#).ok().and_then(|mut cmd|cmd.status().ok());
    #[cfg(target_os="macos")]
    let result=std::process::Command::new("/usr/bin/osascript").args(["-e",r#"display dialog "退出应用并放弃未保存的修改？" buttons {"取消","退出"} default button "取消" cancel button "取消""#]).status().ok();
    #[cfg(target_os = "linux")]
    let result = std::process::Command::new("/usr/bin/zenity")
        .args([
            "--question",
            "--default-cancel",
            "--text=退出应用并放弃未保存的修改？",
        ])
        .status()
        .ok();
    result.is_some_and(|s| s.success())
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
