//! All release URLs and file paths are native. The WebView can only confirm a version.
use std::sync::{Mutex, MutexGuard};
static INSTALL: Mutex<()> = Mutex::new(());

pub fn reserve() -> Result<MutexGuard<'static, ()>, &'static str> {
    INSTALL.try_lock().map_err(|_| "busy")
}

pub fn supported(app: &tauri::AppHandle) -> bool {
    cfg!(all(windows, target_arch = "x86_64"))
        && app.config().identifier == "dev.application-proxy.desktop"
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

#[cfg(not(windows))]
mod platform {
    pub struct Installer;
    pub fn check() -> Result<Option<String>, &'static str> {
        Err("unsupported")
    }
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
