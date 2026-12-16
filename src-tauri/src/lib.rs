mod commands;
mod selection;
mod session;
mod storage;
#[cfg(test)]
mod tests;

pub fn run() {
    tauri::Builder::default()
        .manage(session::Desktop::default())
        .manage(std::sync::Mutex::new(commands::Exit::default()))
        .on_window_event(commands::window_event)
        .on_webview_event(|view, event| {
            if view.label() == "main"
                && let tauri::WebviewEvent::DragDrop(event) = event
            {
                commands::dropped(&view.window(), event);
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::runtime_info,
            commands::request_exit,
            commands::proxy_snapshot,
            commands::pick_application,
            commands::save_proxy,
            commands::save_rule,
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
