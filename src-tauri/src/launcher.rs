//! Launch only saved, revalidated applications. No shell, arbitrary arguments,
//! default browser profile, system policy or global environment changes.
use crate::{selection::Selection, storage::Problem, vault::Vault};
use proxy_core::{
    identity::Application,
    model::{Auth, Kind, Proxy},
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    hash::{DefaultHasher, Hash, Hasher},
    net::{TcpStream, ToSocketAddrs},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::Duration,
};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shortcut {
    pub app: Application,
    pub label: Option<String>,
    #[serde(default, rename = "ruleId", skip_serializing_if = "Option::is_none")]
    pub rule_id: Option<String>,
}

impl Shortcut {
    pub fn key(&self) -> String {
        self.rule_id
            .clone()
            .unwrap_or_else(|| self.app.app_key.clone())
    }
}

#[derive(Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ShortcutEdit {
    Add { selection_ids: Vec<String> },
    Pin { rule_id: String },
    Remove { key: String },
}

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum LaunchMode {
    Direct,
    Firefox,
    Chromium,
    Flag,
    Environment,
    Restored,
}

pub struct Plan {
    app: Application,
    proxy: Option<Proxy>,
    restore: bool,
    #[cfg(any(windows, target_os = "linux"))]
    password: Option<crate::vault::Password>,
}

struct Prepared {
    command: Command,
    mode: LaunchMode,
    lock: Option<File>,
    #[cfg(any(windows, target_os = "linux"))]
    bridge: Option<bridge::Bridge>,
}

impl Plan {
    pub fn new(
        app: &Application,
        proxy: Option<&Proxy>,
        restore: bool,
        vault: &Vault,
    ) -> Result<Self, Problem> {
        if let Some(p) = proxy {
            p.validate()?;
            if p.auth != Auth::None {
                if vault.get(p).is_none() {
                    return Err(Problem::CredentialRequired);
                }
                // Never embed the password in process arguments, environment or user.js.
                #[cfg(not(any(windows, target_os = "linux")))]
                return Err(Problem::LoginUnsupported);
            }
        }
        Ok(Self {
            app: app.clone(),
            proxy: proxy.cloned(),
            #[cfg(any(windows, target_os = "linux"))]
            password: proxy.and_then(|p| vault.launch_password(p)),
            restore,
        })
    }

    pub fn start(self, data: &Path) -> Result<LaunchMode, Problem> {
        #[cfg(windows)]
        if self.proxy.is_none() && self.app.store_id().is_some() {
            let info = crate::selection::store::registered(&self.app)?;
            crate::selection::store::activate(&info)?;
            return Ok(LaunchMode::Direct);
        }
        let Prepared {
            mut command,
            mode,
            lock,
            #[cfg(any(windows, target_os = "linux"))]
            bridge,
        } = self.prepare(data)?;
        let mut child = command.spawn().map_err(|_| Problem::LaunchFailed)?;
        #[cfg(any(windows, target_os = "linux"))]
        let serving = bridge.map(|server| server.serve(child.id()));
        std::thread::spawn(move || {
            let _ = child.wait();
            #[cfg(any(windows, target_os = "linux"))]
            drop(serving);
            drop(lock);
        });
        Ok(mode)
    }

    fn prepare(self, data: &Path) -> Result<Prepared, Problem> {
        let program_app = Selection::program(&self.app)?;
        let path = Path::new(&program_app.location);
        if std::env::current_exe()
            .and_then(dunce::canonicalize)
            .is_ok_and(|exe| exe == path)
        {
            return Err(Problem::InvalidSelection);
        }
        let plain = |mode| Prepared {
            command: program(path),
            mode,
            lock: None,
            #[cfg(any(windows, target_os = "linux"))]
            bridge: None,
        };
        let Some(p) = &self.proxy else {
            return Ok(plain(LaunchMode::Direct));
        };
        #[cfg(any(windows, target_os = "linux"))]
        let secret = self.password.as_ref().map(|s| s.expose());
        #[cfg(not(any(windows, target_os = "linux")))]
        let secret = None;
        if !reachable(p, secret) {
            return if self.restore {
                Ok(plain(LaunchMode::Restored))
            } else {
                Err(Problem::ProxyUnavailable)
            };
        }
        let name = program_app.display_name.to_ascii_lowercase();
        let private = name == "private_browsing.exe";
        let firefox = private || matches!(name.as_str(), "firefox" | "firefox.exe" | "firefox-bin");
        let chromium = matches!(
            name.as_str(),
            "chrome.exe"
                | "msedge.exe"
                | "brave.exe"
                | "chromium.exe"
                | "google chrome"
                | "microsoft edge"
                | "brave browser"
                | "chromium"
                | "google-chrome"
                | "microsoft-edge"
                | "brave-browser"
        );
        #[cfg(any(windows, target_os = "linux"))]
        let bridge = self
            .password
            .map(|password| bridge::Bridge::bind(p.clone(), password))
            .transpose()?;
        #[cfg(any(windows, target_os = "linux"))]
        let route = bridge.as_ref().map(|b| &b.local).unwrap_or(p);
        #[cfg(not(any(windows, target_os = "linux")))]
        let route = p;
        if !firefox && !chromium {
            let chromium_flags = chromium_runtime(path);
            let mut launch = plain(if chromium_flags {
                LaunchMode::Flag
            } else {
                LaunchMode::Environment
            });
            let url = endpoint(route, true);
            let proxy_flag = endpoint(route, false);
            for key in [
                "http_proxy",
                "https_proxy",
                "all_proxy",
                "HTTP_PROXY",
                "HTTPS_PROXY",
                "ALL_PROXY",
            ] {
                launch.command.env(key, &url);
            }
            launch
                .command
                .env(
                    "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS",
                    format!("--proxy-server={proxy_flag} --disable-quic"),
                )
                .env_remove("no_proxy")
                .env_remove("NO_PROXY");
            if chromium_flags {
                launch
                    .command
                    .env("NODE_USE_ENV_PROXY", "1")
                    .arg(format!("--proxy-server={proxy_flag}"))
                    .arg("--disable-quic");
            }
            #[cfg(any(windows, target_os = "linux"))]
            {
                launch.bridge = bridge;
            }
            return Ok(launch);
        }
        let (profile, lock) = profile(data, &self.app, p)?;
        let mut command = program(path);
        let mode = if firefox {
            if private {
                // Nightly's private-window stub normally forwards to this sibling.
                let browser = path.with_file_name("firefox.exe");
                if Path::new(&Selection::new(&browser)?.app.location) != browser {
                    return Err(Problem::InvalidSelection);
                }
                command = program(&browser);
            }
            firefox_prefs(&profile, route, private)?;
            command
                .env("MOZ_NO_REMOTE", "1")
                .args(["-no-remote", "-new-instance", "-profile"])
                .arg(profile);
            LaunchMode::Firefox
        } else {
            let mut dir = std::ffi::OsString::from("--user-data-dir=");
            dir.push(profile);
            command
                .arg(dir)
                .arg(format!("--proxy-server={}", endpoint(route, false)))
                .args([
                    "--no-first-run",
                    "--no-default-browser-check",
                    "--disable-quic",
                ]);
            LaunchMode::Chromium
        };
        Ok(Prepared {
            command,
            mode,
            lock: Some(lock),
            #[cfg(any(windows, target_os = "linux"))]
            bridge,
        })
    }
}

fn program(path: &Path) -> Command {
    let mut command = Command::new(path);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = path.parent() {
        command.current_dir(dir);
    }
    command
}

// Electron and Chromium-based shells ignore proxy environment variables on
// Windows; pass the proxy switch only when the executable directory carries
// Chromium runtime files so unrelated programs never receive unknown flags.
fn chromium_runtime(path: &Path) -> bool {
    let Some(dir) = path.parent() else {
        return false;
    };
    let has = |name: &str| dir.join(name).is_file();
    if has("resources/app.asar")
        || has("resources/app.asar.unpacked")
        || has("resources/app/package.json")
    {
        return true;
    }
    [
        "icudtl.dat",
        "resources.pak",
        "chrome_100_percent.pak",
        "v8_context_snapshot.bin",
    ]
    .iter()
    .filter(|name| has(name))
    .count()
        >= 2
}

fn endpoint(p: &Proxy, remote_dns: bool) -> String {
    let scheme = match p.kind {
        Kind::Http => "http",
        Kind::Socks5 if remote_dns => "socks5h",
        Kind::Socks5 => "socks5",
    };
    let host = if p.host.contains(':') {
        format!("[{}]", p.host)
    } else {
        p.host.clone()
    };
    format!("{scheme}://{host}:{}", p.port)
}

fn reachable(p: &Proxy, secret: Option<&str>) -> bool {
    use proxy_core::upstream::{Credentials, socks_login};
    let login = match (&p.auth, secret) {
        (Auth::Password { username }, Some(password)) => Some((username, password)),
        _ => None,
    };
    let Ok(mut hosts) = (p.host.as_str(), p.port).to_socket_addrs() else {
        return false;
    };
    let limit = Duration::from_secs(2);
    hosts.by_ref().take(3).any(|addr| {
        let Ok(mut socket) = TcpStream::connect_timeout(&addr, limit) else {
            return false;
        };
        if p.kind == Kind::Http {
            return true;
        }

        socket.set_read_timeout(Some(limit)).is_ok()
            && socket.set_write_timeout(Some(limit)).is_ok()
            && socks_login(&mut socket, login.map(|(u, s)| Credentials::new(u, s))).is_ok()
    })
}

fn profile(data: &Path, app: &Application, p: &Proxy) -> Result<(PathBuf, File), Problem> {
    let mut hasher = DefaultHasher::new();
    (
        &app.app_key,
        &p.id,
        endpoint(p, false),
        p.auth != Auth::None,
    )
        .hash(&mut hasher);
    let path = data
        .join("launch-profiles")
        .join(format!("{:016x}", hasher.finish()));
    fs::create_dir_all(&path).map_err(|_| Problem::StorageFailed)?;
    let lock = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.join("launch.lock"))
        .map_err(|_| Problem::StorageFailed)?;
    lock.try_lock().map_err(|_| Problem::BrowserBusy)?;
    Ok((path, lock))
}

fn firefox_prefs(dir: &Path, p: &Proxy, private: bool) -> Result<(), Problem> {
    let mut prefs = serde_json::json!({
        "browser.privatebrowsing.autostart": private,
        "browser.shell.checkDefaultBrowser": false,
        "browser.startup.page": 0,
        "network.proxy.type": 1,
        "network.proxy.no_proxies_on": "",
        "network.proxy.failover_direct": false,
        "network.trr.mode": 5,
        "network.http.http3.enable": false,
    });
    match p.kind {
        Kind::Http => {
            for proto in ["http", "ssl"] {
                prefs[format!("network.proxy.{proto}")] = p.host.clone().into();
                prefs[format!("network.proxy.{proto}_port")] = p.port.into();
            }
        }
        Kind::Socks5 => {
            prefs["network.proxy.socks"] = p.host.clone().into();
            prefs["network.proxy.socks_port"] = p.port.into();
            prefs["network.proxy.socks_version"] = 5.into();
            prefs["network.proxy.socks_remote_dns"] = true.into();
            prefs["network.proxy.socks5_remote_dns"] = true.into();
        }
    }
    let body: String = prefs
        .as_object()
        .unwrap()
        .iter()
        .map(|(key, value)| format!("user_pref(\"{key}\", {value});\n"))
        .collect();
    let tmp = dir.join(format!("{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&tmp, body)
        .and_then(|_| fs::rename(tmp, dir.join("user.js")))
        .map_err(|_| Problem::StorageFailed)
}

#[cfg(any(windows, target_os = "linux"))]
mod bridge;
#[cfg(test)]
mod tests;
