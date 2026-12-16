fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&[
        "runtime_info",
        "request_exit",
        "proxy_snapshot",
        "pick_application",
        "save_proxy",
        "save_rule",
        "delete_rule",
        "delete_proxy",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("failed to build desktop permissions");
}
