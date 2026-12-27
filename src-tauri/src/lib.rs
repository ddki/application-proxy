mod applications;
mod commands;
#[cfg(any(windows, target_os = "linux"))]
mod desktop_options;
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
mod updates;
pub mod vault;

pub fn run() {
    tauri::Builder::default()
        .manage(session::Desktop::default())
        .setup(|_app| {
            #[cfg(any(windows, target_os = "linux"))]
            desktop_options::setup(_app.handle());
            Ok(())
        })
        .on_window_event(commands::window_event)
        .invoke_handler(tauri::generate_handler![
            commands::runtime_info,
            commands::desktop_options,
            commands::set_desktop_option,
            commands::check_update,
            commands::install_update,
            commands::request_exit,
            commands::proxy_snapshot,
            commands::pick_application,
            commands::launch_application,
            commands::update_shortcuts,
            commands::scan_applications,
            commands::save_proxy,
            commands::save_rule,
            commands::select_rule,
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
