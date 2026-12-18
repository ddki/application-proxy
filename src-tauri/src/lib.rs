mod applications;
mod commands;
pub mod dns;
pub mod forward;
#[cfg(test)]
mod forward_tests;
mod launcher;
mod native_vault;
pub mod platform;
mod selection;
mod session;
pub use session::{Owner, Session};
mod storage;
#[cfg(test)]
mod tests;
mod transfers;
pub mod vault;

pub fn run() {
    tauri::Builder::default()
        .manage(session::Desktop::default())
        .setup(|_app| {
            // macOS already provides the standard Quit item via ExitRequested.
            #[cfg(not(target_os = "macos"))]
            {
                let app = _app;
                use tauri::menu::{Menu, MenuItem, Submenu};
                let quit = MenuItem::with_id(app, "app-quit", "退出", true, Some("Ctrl+Q"))?;
                let menu = Submenu::with_items(app, "应用", true, &[&quit])?;
                app.set_menu(Menu::with_items(app, &[&menu])?)?;
                app.on_menu_event(|app, event| {
                    if event.id() == "app-quit" {
                        commands::prompt_exit(app);
                    }
                });
            }
            Ok(())
        })
        .on_window_event(commands::window_event)
        .invoke_handler(tauri::generate_handler![
            commands::runtime_info,
            commands::request_exit,
            commands::proxy_snapshot,
            commands::pick_application,
            commands::launch_application,
            commands::update_shortcuts,
            commands::scan_applications,
            commands::save_proxy,
            commands::save_rule,
            commands::check_rule,
            commands::retry_cleanup,
            commands::retry_credentials,
            commands::set_rule_enabled,
            commands::delete_rule,
            commands::delete_proxy
        ])
        .build(tauri::generate_context!())
        .expect("failed to build Application Proxy")
        .run(|app, event| {
            if let tauri::RunEvent::ExitRequested {
                api, code: None, ..
            } = event
            {
                api.prevent_exit();
                commands::prompt_exit(app);
            }
        });
}
