//! Opt-in Windows integration, limited to the current desktop user.
use crate::commands::{DesktopOption, DesktopOptions};
use std::{fs, io, path::PathBuf};
use tauri::{
    AppHandle, Manager, Window,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use winreg::{
    RegKey,
    enums::{HKEY_CURRENT_USER, KEY_READ, KEY_SET_VALUE},
};

const TRAY: &str = "background";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn startup_command() -> io::Result<String> {
    let exe = std::env::current_exe()?;
    let path = exe.to_str().ok_or(io::ErrorKind::InvalidData)?;
    let value = format!("\"{path}\" --login");
    if value.encode_utf16().count() > 260 {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    Ok(value)
}

fn startup(key: &RegKey, id: &str, change: Option<bool>) -> io::Result<bool> {
    let value = startup_command()?;
    let enabled = match key.get_value::<String, _>(id) {
        Ok(existing) if existing == value => true,
        Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => false,
        Err(e) => return Err(e),
    };
    match change {
        Some(true) if !enabled => key.set_value(id, &value)?,
        Some(false) if enabled => key.delete_value(id)?,
        _ => return Ok(enabled),
    }
    Ok(!enabled)
}

fn marker(app: &AppHandle) -> Result<PathBuf, &'static str> {
    app.path()
        .app_config_dir()
        .map(|dir| dir.join("close-to-tray"))
        .map_err(|_| "storage")
}

fn restore(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.unminimize();
        let _ = main.set_focus();
    }
}

fn enable_tray(app: &AppHandle) -> Result<(), &'static str> {
    if app.tray_by_id(TRAY).is_some() {
        return Ok(());
    }
    let show = MenuItem::with_id(app, "show-main", "显示主窗口", true, None::<&str>)
        .map_err(|_| "tray")?;
    let quit =
        MenuItem::with_id(app, "quit-app", "退出", true, None::<&str>).map_err(|_| "tray")?;
    let menu = Menu::with_items(app, &[&show, &quit]).map_err(|_| "tray")?;
    TrayIconBuilder::with_id(TRAY)
        .icon(app.default_window_icon().ok_or("icon")?.clone())
        .tooltip("Application Proxy")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                restore(tray.app_handle());
            }
        })
        .build(app)
        .map_err(|_| "tray")?;
    Ok(())
}

pub fn setup(app: &AppHandle) {
    app.on_menu_event(|app, event| match event.id().as_ref() {
        "show-main" => restore(app),
        "quit-app" => {
            restore(app);
            crate::commands::prompt_exit(app);
        }
        _ => {}
    });
    if marker(app).is_ok_and(|file| file.is_file())
        && enable_tray(app).is_ok()
        && std::env::args_os().any(|arg| arg == "--login")
        && let Some(main) = app.get_webview_window("main")
    {
        let _ = main.hide();
    }
}

pub fn hide_on_close(window: &Window) -> bool {
    let app = window.app_handle();
    app.tray_by_id(TRAY).is_some()
        && app
            .state::<crate::session::Desktop>()
            .0
            .lock()
            .is_ok_and(|owner| owner.exit == crate::session::Exit::Idle)
        && window.hide().is_ok()
}

pub fn read(app: &AppHandle) -> DesktopOptions {
    let startup = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|key| startup(&key, &app.config().identifier, None))
        .ok();
    DesktopOptions {
        startup,
        background: app.tray_by_id(TRAY).is_some(),
    }
}

pub fn set(app: &AppHandle, option: DesktopOption, enabled: bool) -> Result<(), &'static str> {
    match option {
        DesktopOption::Startup => {
            let key = RegKey::predef(HKEY_CURRENT_USER)
                .open_subkey_with_flags(RUN, KEY_READ | KEY_SET_VALUE)
                .map_err(|_| "startup")?;
            startup(&key, &app.config().identifier, Some(enabled)).map_err(|_| "startup")?;
        }
        DesktopOption::Background => {
            let file = marker(app)?;
            if enabled {
                enable_tray(app)?;
                if fs::write(file, []).is_err() {
                    app.remove_tray_by_id(TRAY);
                    return Err("storage");
                }
            } else {
                if let Err(e) = fs::remove_file(file)
                    && e.kind() != io::ErrorKind::NotFound
                {
                    return Err("storage");
                }
                app.remove_tray_by_id(TRAY);
            }
        }
    }
    Ok(())
}

#[test]
fn startup_only_touches_the_owned_entry_in_a_disposable_key() {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let path = format!(r"Software\ApplicationProxyTest-{}", uuid::Uuid::new_v4());
    let (key, _) = root.create_subkey(&path).unwrap();
    let id = "fixture";
    assert!(!startup(&key, id, None).unwrap());
    assert!(startup(&key, id, Some(true)).unwrap());
    assert!(startup(&key, id, None).unwrap());
    assert!(!startup(&key, id, Some(false)).unwrap());
    key.set_value(id, &"other").unwrap();
    assert!(startup(&key, id, Some(false)).is_err());
    assert_eq!(key.get_value::<String, _>(id).unwrap(), "other");
    key.delete_value(id).unwrap();
    drop(key);
    root.delete_subkey(path).unwrap();
}
