fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "runtime_info",
        "desktop_options",
        "set_desktop_option",
        "check_update",
        "install_update",
        "request_exit",
        "proxy_snapshot",
        "pick_application",
        "launch_application",
        "update_shortcuts",
        "scan_applications",
        "save_proxy",
        "save_rule",
        "select_rule",
        "check_rule",
        "retry_cleanup",
        "retry_credentials",
        "set_rule_enabled",
        "delete_rule",
        "delete_proxy",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to build desktop permissions");
}
