//! Platform-neutral logic for Application Proxy. Keep this crate independent of Tauri.

pub mod changes;
pub mod failure;
pub mod identity;
pub mod matching;
pub mod model;
pub mod outcome;
pub mod upstream;

/// Returns a display name while preserving unknown OS identifiers.
pub fn platform_name(os: &str) -> &str {
    match os {
        "windows" => "Windows",
        "macos" => "macOS",
        "linux" => "Linux",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::platform_name;

    #[test]
    fn formats_desktop_platforms() {
        assert_eq!(platform_name("windows"), "Windows");
        assert_eq!(platform_name("macos"), "macOS");
        assert_eq!(platform_name("linux"), "Linux");
    }

    #[test]
    fn preserves_unknown_platforms() {
        assert_eq!(platform_name("freebsd"), "freebsd");
    }
}
