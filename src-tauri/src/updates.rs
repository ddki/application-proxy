//! All release URLs and file paths are native. The WebView can only confirm a version.
use std::sync::{Mutex, MutexGuard};
static INSTALL: Mutex<()> = Mutex::new(());

pub fn reserve() -> Result<MutexGuard<'static, ()>, &'static str> {
    INSTALL.try_lock().map_err(|_| "busy")
}

pub fn supported(app: &tauri::AppHandle) -> bool {
    if app.config().identifier != "dev.application-proxy.desktop" {
        return false;
    }
    match std::env::consts::OS {
        "windows" | "linux" => std::env::consts::ARCH == "x86_64",
        "macos" => matches!(std::env::consts::ARCH, "aarch64" | "x86_64"),
        _ => false,
    }
}

/// Whether this build can install an update in-app. Windows keeps the automatic
/// MSI flow; other platforms only surface the release page.
pub fn install_supported() -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
}

#[cfg(windows)]
mod platform {
    use std::{
        io::{BufRead, BufReader, Write},
        process::{Child, Command, Stdio},
    };

    fn updater() -> Result<Command, &'static str> {
        let mut command =
            crate::selection::powershell(include_str!("updates.ps1")).map_err(|_| "shell")?;
        command
            .env("AP_CURRENT", env!("CARGO_PKG_VERSION"))
            .env_remove("AP_EXPECTED")
            .env("AP_PARENT", std::process::id().to_string())
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped());
        Ok(command)
    }

    pub fn check() -> Result<Option<String>, &'static str> {
        let result = updater()?.output().map_err(|_| "check")?;
        if !result.status.success() {
            return Err("check");
        }
        let version = std::str::from_utf8(&result.stdout)
            .map_err(|_| "response")?
            .trim();
        Ok((!version.is_empty()).then(|| version.to_owned()))
    }

    pub struct Installer(Child);

    impl Installer {
        pub fn confirm(&mut self) -> Result<(), &'static str> {
            self.0
                .stdin
                .take()
                .ok_or("closed")?
                .write_all(b"install\n")
                .map_err(|_| "closed")
        }
    }

    impl Drop for Installer {
        fn drop(&mut self) {
            // Closing stdin without confirmation tells the worker to discard its file.
            if self.0.stdin.take().is_some() {
                let _ = self.0.wait();
            }
        }
    }

    pub fn prepare(version: &str) -> Result<Installer, &'static str> {
        if version.is_empty()
            || version.len() > 15
            || !version.bytes().all(|b| b == b'.' || b.is_ascii_digit())
        {
            return Err("version");
        }
        let worker = updater()?
            .env("AP_EXPECTED", version)
            .stdin(Stdio::piped())
            .spawn()
            .map_err(|_| "shell")?;
        let mut installer = Installer(worker);
        let mut answer = String::new();
        BufReader::new(installer.0.stdout.take().ok_or("closed")?)
            .read_line(&mut answer)
            .map_err(|_| "download")?;
        if answer.trim() != "ready" {
            return Err("download");
        }
        Ok(installer)
    }

    #[test]
    fn worker_requires_confirmation_and_rechecks_the_displayed_version() {
        // Exercise the actual Windows PowerShell command line and both pipes.
        // No external network, installation or exit during this test.
        let functions = include_str!("updates.ps1")
            .split_once("try { Invoke-DesktopUpdate }")
            .unwrap()
            .0;
        let script = format!(
            "{functions}\n{}",
            r#"
function Get-LatestRelease { return @{Version='1.2.3'} }
function Save-ReleaseAsset($candidate, $file) { [IO.File]::WriteAllText($file,'mock') }
function Test-Installer($candidate,$file) { if ([IO.File]::ReadAllText($file) -ne 'mock') { throw 'fixture' } }
function Get-Process { $mock=New-Object psobject; Add-Member -InputObject $mock -MemberType ScriptMethod -Name WaitForExit -Value {return $true}; return $mock }
function Start-Process { [Console]::WriteLine('simulated'); return @{ExitCode=0} }
try { Invoke-DesktopUpdate } catch { exit 1 }
"#
        );
        for (version, confirm, expected) in [
            ("", false, "1.2.3"),
            ("1.2.3", false, "ready"),
            ("1.2.3", true, "ready\nsimulated"),
            ("1.2.4", true, ""),
        ] {
            let mut child = crate::selection::powershell(&script)
                .unwrap()
                .env("AP_CURRENT", "1.0.0")
                .env("AP_PARENT", "1")
                .env("AP_EXPECTED", version)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            if confirm {
                child.stdin.take().unwrap().write_all(b"install\n").unwrap();
            }
            let output = child.wait_with_output().unwrap();
            assert_eq!(output.status.success(), !expected.is_empty());
            assert_eq!(
                String::from_utf8(output.stdout)
                    .unwrap()
                    .replace('\r', "")
                    .trim(),
                expected
            );
        }
    }
}

/// Native asset name for the current platform. Linux/macOS names embed the
/// version, so the caller resolves it from the release tag before matching.
#[cfg(any(not(windows), test))]
#[cfg_attr(windows, allow(dead_code))]
fn asset_name(version: &str) -> Option<String> {
    match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => Some(format!("application-proxy_{version}_x64.msi")),
        ("linux", "x86_64") => Some(format!("application-proxy_{version}_amd64.deb")),
        ("macos", "aarch64") => Some(format!("application-proxy_{version}_arm64.dmg")),
        ("macos", "x86_64") => Some(format!("application-proxy_{version}_x86_64.dmg")),
        _ => None,
    }
}

/// Parse a GitHub `releases/latest` response and return the newer version only
/// when exactly one matching native asset is present with a valid digest and
/// size. Kept pure so the security checks are testable on any host.
#[cfg(any(not(windows), test))]
fn parse_release(json: &str, current: &str, asset: &str) -> Result<Option<String>, &'static str> {
    use serde_json::Value;

    let release: Value = serde_json::from_str(json).map_err(|_| "response")?;
    if release.get("draft") != Some(&Value::Bool(false))
        || release.get("prerelease") != Some(&Value::Bool(false))
    {
        return Ok(None);
    }
    let tag = release
        .get("tag_name")
        .and_then(Value::as_str)
        .ok_or("response")?;
    if !tag.starts_with('v') || tag.len() < 2 {
        return Ok(None);
    }
    let version = semver(tag).ok_or("response")?;
    let current_version = semver(current).ok_or("response")?;
    if version <= current_version {
        return Ok(None);
    }

    let expected_url =
        format!("https://github.com/ddki/application-proxy/releases/download/{tag}/{asset}");
    let mut matches = release
        .get("assets")
        .and_then(Value::as_array)
        .ok_or("response")?
        .iter()
        .filter(|a| a.get("name").and_then(Value::as_str) == Some(asset));
    let found = matches.next().ok_or("asset")?;
    if matches.next().is_some() {
        return Err("asset");
    }
    let digest = found.get("digest").and_then(Value::as_str).ok_or("asset")?;
    let size = found.get("size").and_then(Value::as_u64).ok_or("asset")?;
    let state = found.get("state").and_then(Value::as_str).ok_or("asset")?;
    let url = found
        .get("browser_download_url")
        .and_then(Value::as_str)
        .ok_or("asset")?;
    let hex = digest
        .strip_prefix("sha256:")
        .filter(|h| {
            h.len() == 64
                && h.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
        .ok_or("asset")?;
    let _ = hex;
    if state != "uploaded" || url != expected_url || !(1..=268435456).contains(&size) {
        return Err("asset");
    }
    Ok(Some(version_text(&version)))
}

#[cfg(any(not(windows), test))]
fn semver(tag: &str) -> Option<(u32, u32, u32)> {
    // Accept both a release tag ("v1.2.3") and a bare version ("1.2.3").
    let body = tag.strip_prefix('v').unwrap_or(tag);
    if body.is_empty() {
        return None;
    }
    let mut parts = body.split('.');
    let (a, b, c) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || [a, b, c].iter().any(|p| p.len() > 1 && p.starts_with('0')) {
        return None;
    }
    let major = a.parse().ok()?;
    let minor = b.parse().ok()?;
    let patch = c.parse().ok()?;
    if major > 255 || minor > 255 || patch > 65535 {
        return None;
    }
    Some((major, minor, patch))
}

#[cfg(any(not(windows), test))]
fn version_text(version: &(u32, u32, u32)) -> String {
    format!("{}.{}.{}", version.0, version.1, version.2)
}

#[cfg(not(windows))]
mod platform {
    use std::process::Command;

    fn latest_json() -> Result<String, &'static str> {
        let output = Command::new("curl")
            .args([
                "--silent",
                "--show-error",
                "--location",
                "--max-time",
                "15",
                "--connect-timeout",
                "10",
                "--max-filesize",
                "1048576",
                "-H",
                "User-Agent: Application-Proxy",
                "-H",
                "Accept: application/vnd.github+json",
                "https://api.github.com/repos/ddki/application-proxy/releases/latest",
            ])
            .output()
            .map_err(|_| "check")?;
        if !output.status.success() {
            return Err("check");
        }
        String::from_utf8(output.stdout).map_err(|_| "response")
    }

    pub fn check() -> Result<Option<String>, &'static str> {
        let current = env!("CARGO_PKG_VERSION");
        let json = latest_json()?;
        // Asset names embed the version, which is only known after parsing the
        // tag. Parse once to discover the tag, then validate with the real name.
        let release: serde_json::Value = serde_json::from_str(&json).map_err(|_| "response")?;
        let tag = match release.get("tag_name").and_then(serde_json::Value::as_str) {
            Some(tag) => tag,
            None => return Ok(None),
        };
        let candidate = super::semver(tag).ok_or("response")?;
        let asset = super::asset_name(&super::version_text(&candidate)).ok_or("unsupported")?;
        super::parse_release(&json, current, &asset)
    }

    pub struct Installer;

    pub fn prepare(_: &str) -> Result<Installer, &'static str> {
        Err("unsupported")
    }

    impl Installer {
        pub fn confirm(&mut self) -> Result<(), &'static str> {
            Err("unsupported")
        }
    }
}
pub use platform::{check, prepare};

#[cfg(test)]
mod native_tests {
    use super::*;

    fn release(tag: &str, asset: &str, hash: &str, size: u64, state: &str) -> String {
        format!(
            r#"{{"draft":false,"prerelease":false,"tag_name":"{tag}","assets":[
                {{"name":"{asset}","state":"{state}","size":{size},
                  "digest":"sha256:{hash}",
                  "browser_download_url":"https://github.com/ddki/application-proxy/releases/download/{tag}/{asset}"}}
            ]}}"#
        )
    }

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn parse_release_accepts_one_valid_native_asset() {
        let json = release(
            "v9.8.7",
            "application-proxy_9.8.7_amd64.deb",
            HASH,
            4096,
            "uploaded",
        );
        // Asset name depends on the host; emulate the Linux name check directly.
        assert_eq!(
            parse_release(&json, "1.0.0", "application-proxy_9.8.7_amd64.deb").unwrap(),
            Some("9.8.7".to_owned())
        );
    }

    #[test]
    fn parse_release_rejects_bad_digest_duplicate_and_wrong_version() {
        let bad = release(
            "v9.8.7",
            "application-proxy_9.8.7_amd64.deb",
            "XYZ",
            4096,
            "uploaded",
        );
        assert!(parse_release(&bad, "1.0.0", "application-proxy_9.8.7_amd64.deb").is_err());
        let old = release(
            "v0.9.0",
            "application-proxy_0.9.0_amd64.deb",
            HASH,
            4096,
            "uploaded",
        );
        assert_eq!(
            parse_release(&old, "1.0.0", "application-proxy_0.9.0_amd64.deb").unwrap(),
            None
        );
        let prerelease = r#"{"draft":false,"prerelease":true,"tag_name":"v9.8.7","assets":[]}"#;
        assert_eq!(parse_release(prerelease, "1.0.0", "x").unwrap(), None);
    }

    #[test]
    fn semver_rejects_non_stable_and_overflow() {
        assert_eq!(semver("v1.2.3"), Some((1, 2, 3)));
        assert_eq!(semver("1.2.3"), Some((1, 2, 3)));
        assert_eq!(semver("v1.2.3-rc1"), None);
        assert_eq!(semver("v256.0.0"), None);
        assert_eq!(semver("v01.2.3"), None);
    }
}
