use serde::Serialize;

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
