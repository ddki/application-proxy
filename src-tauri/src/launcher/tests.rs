use super::*;
use crate::{session::Session, tests::Temp};
use std::net::TcpListener;

fn proxy(kind: Kind, port: u16) -> Proxy {
    Proxy {
        id: "fixture".into(),
        name: "Test".into(),
        kind,
        host: "127.0.0.1".into(),
        port,
        auth: Auth::None,
    }
}

#[test]
fn shortcuts_require_native_selection_and_survive_config_edits() {
    let tmp = Temp::new("pins");
    let mut session = Session::open(&tmp.0).unwrap();
    let selected = session
        .select(&[std::env::current_exe().unwrap()])
        .unwrap()
        .remove(0);
    let key = &selected.app.app_key;
    assert!(matches!(
        session.launch_plan(0, key),
        Err(Problem::MissingShortcut)
    ));
    let add = |ids| ShortcutEdit::Add { selection_ids: ids };
    let token = selected.selection_id;
    assert!(
        session
            .update_shortcuts(0, add(vec![token.clone(), key.clone()]))
            .is_err()
    );
    session
        .update_shortcuts(0, add(vec![token.clone(), token]))
        .unwrap();
    assert!(matches!(
        session.launch_plan(0, key),
        Err(Problem::StaleRevision)
    ));
    assert!(session.launch_plan(1, key).unwrap().proxy.is_none());
    session
        .apply(
            1,
            crate::session::Change::Proxy {
                id: None,
                name: "Test".into(),
                kind: Kind::Http,
                host: "localhost".into(),
                port: 8080,
                auth: Auth::None,
            },
            None,
        )
        .unwrap();
    drop(session);
    let mut session = Session::open(&tmp.0).unwrap();
    assert_eq!(
        serde_json::to_value(session.snapshot()).unwrap()["shortcuts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    session
        .update_shortcuts(2, ShortcutEdit::Remove { key: key.clone() })
        .unwrap();
    assert!(session.launch_plan(3, key).is_err());
}

#[cfg(any(windows, target_os = "linux"))]
#[test]
fn desktop_credentials_and_cached_selections_work_without_an_adapter() {
    use crate::{
        session::Change,
        vault::{Action, Intent, Password},
    };
    let tmp = Temp::new("launch-session");
    let mut session = Session::open_desktop(&tmp.0).unwrap();
    let item = session
        .select(&[std::env::current_exe().unwrap()])
        .unwrap()
        .remove(0);
    let secret = "temporary-credential-fixture";
    let config = session
        .apply_edit(
            0,
            Change::Proxy {
                id: None,
                name: "Test".into(),
                kind: Kind::Socks5,
                host: "localhost".into(),
                port: 7890,
                auth: Auth::Password {
                    username: "test".into(),
                },
            },
            None,
            Intent {
                action: Action::Replace,
                remember: false,
            },
            Some(Password::new(secret.into())),
        )
        .unwrap();
    session
        .apply(
            1,
            Change::Rule {
                id: None,
                selection_ids: vec![item.selection_id.clone()],
                proxy_id: config.proxies[0].id.clone(),
                on_failure: proxy_core::model::Policy::Block,
            },
            None,
        )
        .unwrap();
    session
        .update_shortcuts(
            2,
            ShortcutEdit::Add {
                selection_ids: vec![item.selection_id],
            },
        )
        .unwrap();
    let plan = session.launch_plan(3, &item.app.app_key).unwrap();
    assert_eq!(plan.password.as_ref().unwrap().expose(), secret);
    assert!(
        !serde_json::to_string(&session.snapshot())
            .unwrap()
            .contains(secret)
    );
    assert!(
        !fs::read_to_string(tmp.0.join("config.json"))
            .unwrap()
            .contains(secret)
    );
    drop(session);
    let reopened = Session::open_desktop(&tmp.0).unwrap();
    assert!(matches!(
        reopened.launch_plan(3, &item.app.app_key),
        Err(Problem::CredentialRequired)
    ));
}

#[test]
fn proxy_environment_is_child_only_and_failure_policy_is_explicit() {
    let tmp = Temp::new("environment");
    let path = tmp.0.join("助手 B.exe");
    fs::copy(std::env::current_exe().unwrap(), &path).unwrap();
    let app = Selection::new(&path).unwrap().app;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let p = proxy(Kind::Http, listener.local_addr().unwrap().port());
    let plan = |proxy, restore| {
        Plan::new(&app, proxy, restore, &Vault::default())
            .unwrap()
            .prepare(&tmp.0)
    };
    let parent = std::env::var_os("HTTP_PROXY");
    let child = plan(Some(&p), false).unwrap();
    assert_eq!(child.mode, LaunchMode::Environment);
    assert!(
        child
            .command
            .get_envs()
            .any(|(key, value)| key.eq_ignore_ascii_case("HTTP_PROXY")
                && value.unwrap() == std::ffi::OsStr::new(&endpoint(&p, true)))
    );
    assert_eq!(parent, std::env::var_os("HTTP_PROXY"));
    drop(listener);
    assert!(matches!(
        plan(Some(&p), false),
        Err(Problem::ProxyUnavailable)
    ));
    assert_eq!(plan(Some(&p), true).unwrap().mode, LaunchMode::Restored);
    let direct = plan(None, false).unwrap();
    assert_eq!(direct.mode, LaunchMode::Direct);
    assert_eq!(direct.command.get_envs().count(), 0);
    assert_eq!(direct.command.get_args().count(), 0);
}

#[test]
fn chromium_runtime_app_receives_proxy_flag_and_environment() {
    let tmp = Temp::new("chromium-flag");
    let path = tmp.0.join("Notes.exe");
    fs::copy(std::env::current_exe().unwrap(), &path).unwrap();
    fs::write(tmp.0.join("icudtl.dat"), b"fixture").unwrap();
    fs::write(tmp.0.join("resources.pak"), b"fixture").unwrap();
    let app = Selection::new(&path).unwrap().app;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let p = proxy(Kind::Http, listener.local_addr().unwrap().port());
    let launch = Plan::new(&app, Some(&p), false, &Vault::default())
        .unwrap()
        .prepare(&tmp.0)
        .unwrap();
    assert_eq!(launch.mode, LaunchMode::Flag);
    let args = launch
        .command
        .get_args()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert!(
        args.iter()
            .any(|arg| arg == &format!("--proxy-server=http://127.0.0.1:{}", p.port))
    );
    assert!(args.iter().any(|arg| arg == "--disable-quic"));
    assert!(launch.command.get_envs().any(|(key, value)| {
        key.eq_ignore_ascii_case("HTTPS_PROXY")
            && value.unwrap() == std::ffi::OsStr::new(&endpoint(&p, true))
    }));
    assert!(launch.command.get_envs().any(|(key, value)| {
        key == "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS"
            && value.unwrap()
                == std::ffi::OsStr::new(&format!(
                    "--proxy-server=http://127.0.0.1:{} --disable-quic",
                    p.port
                ))
    }));
    assert!(launch.command.get_envs().any(|(key, value)| {
        key == "NODE_USE_ENV_PROXY" && value.unwrap() == std::ffi::OsStr::new("1")
    }));
    drop(listener);
}

#[cfg(windows)]
mod nightly {
    use super::*;
    use std::{
        io::{self, BufRead, BufReader, Read, Write},
        sync::mpsc,
        thread,
        time::Instant,
    };

    const HOST: &str = "launch.fixture.test";

    fn request(mut socket: TcpStream, kind: Kind, auth: bool) -> io::Result<bool> {
        socket.set_nonblocking(false)?;
        socket.set_read_timeout(Some(Duration::from_secs(5)))?;
        if kind == Kind::Socks5 {
            let mut hello = [0; 2];
            socket.read_exact(&mut hello)?;
            let mut methods = vec![0; hello[1] as usize];
            socket.read_exact(&mut methods)?;

            if hello[0] != 5 || !methods.contains(&(if auth { 2 } else { 0 })) {
                return Ok(false);
            }
            if auth {
                socket.write_all(&[5, 2])?;
                let mut login = [0; 5];
                socket.read_exact(&mut login)?;
                if login != [1, 1, b'u', 1, b'p'] {
                    return Ok(false);
                }
                socket.write_all(&[1, 0])?;
            } else {
                socket.write_all(&[5, 0])?;
            }
            let mut header = [0; 5];
            socket.read_exact(&mut header)?;

            if header[..4] != [5, 1, 0, 3] {
                return Ok(false);
            }
            let mut name = vec![0; header[4] as usize];
            socket.read_exact(&mut name)?;
            let mut port = [0; 2];
            socket.read_exact(&mut port)?;

            if name != HOST.as_bytes() || port != [0, 80] {
                return Ok(false);
            }
            socket.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 80])?;
        }
        if auth && kind == Kind::Http {
            let mut header = String::new();
            let mut r = BufReader::new(&socket);
            while !header.ends_with("\r\n\r\n") {
                if r.read_line(&mut header)? == 0 || header.len() > 4096 {
                    return Ok(false);
                }
            }
            if !header.starts_with(&format!("CONNECT {HOST}:80 ")) {
                return Ok(false);
            }
            if !header.contains("Proxy-Authorization: Basic dTpw\r\n") {
                socket.write_all(b"HTTP/1.1 407 Proxy Authentication Required\r\nProxy-Authenticate: Basic realm=\"test\"\r\n\r\n")?;
                return Ok(false);
            }
            socket.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
        }
        let mut line = String::new();
        let mut reader = BufReader::new(&socket);
        reader.read_line(&mut line)?;
        let expected = if !auth && kind == Kind::Http {
            format!("GET http://{HOST}/proof ")
        } else {
            "GET /proof ".into()
        };

        if !line.starts_with(&expected) {
            return Ok(false);
        }
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                return Ok(false);
            }
            if line == "\r\n" {
                break;
            }
        }
        socket.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nContent-Type: text/html\r\nConnection: close\r\n\r\nOK")?;
        Ok(true)
    }

    #[test]
    #[ignore = "Requires Playwright Firefox on Windows"]
    fn nightly_private_browser_uses_loopback_proxy() {
        let root = PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap()).join("ms-playwright");
        let exe = fs::read_dir(root)
            .unwrap()
            .flatten()
            .map(|d| d.path().join("firefox/private_browsing.exe"))
            .filter(|p| p.is_file())
            .max()
            .expect("Install Playwright Firefox first");
        let app = Selection::new(&exe).unwrap().app;
        for (kind, auth) in [
            (Kind::Http, false),
            (Kind::Socks5, false),
            (Kind::Socks5, true),
            (Kind::Http, true),
        ] {
            let tmp = Temp::new("nightly");
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let mut p = proxy(kind, listener.local_addr().unwrap().port());
            let mut vault = Vault::default();
            if auth {
                p.auth = Auth::Password {
                    username: "u".into(),
                };
                vault.bind("fixture").unwrap();
                let update = vault
                    .prepare(
                        None,
                        Some(&p),
                        &Default::default(),
                        crate::vault::Intent {
                            action: crate::vault::Action::Replace,
                            remember: false,
                        },
                        Some(crate::vault::Password::new("p".into())),
                    )
                    .unwrap()
                    .unwrap();
                vault.finish(update, true);
            }
            let (done, stop) = mpsc::channel::<()>();
            let (success, result) = mpsc::channel();
            let server = thread::spawn(move || {
                while matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                    if let Ok((client, _)) = listener.accept() {
                        let tx = success.clone();
                        thread::spawn(move || {
                            if request(client, kind, auth).unwrap_or(false) {
                                let _ = tx.send(());
                            }
                        });
                    } else {
                        thread::sleep(Duration::from_millis(10));
                    }
                }
            });
            let plan = Plan::new(&app, Some(&p), false, &vault).unwrap();
            let mut launch = plan.prepare(&tmp.0).unwrap();
            assert_eq!(launch.mode, LaunchMode::Firefox);
            // Prevent HTTPS upgrades of the plain HTTP fixture in private mode.
            let dir = PathBuf::from(launch.command.get_args().last().unwrap());
            assert!(
                fs::read_to_string(dir.join("user.js"))
                    .unwrap()
                    .contains("user_pref(\"browser.privatebrowsing.autostart\", true)")
            );
            let mut prefs = File::options()
                .append(true)
                .open(dir.join("user.js"))
                .unwrap();
            writeln!(
                prefs,
                r#"user_pref("dom.security.https_first_pbm", false);
user_pref("dom.security.https_first", false);
user_pref("dom.security.https_only_mode_pbm", false);
user_pref("browser.startup.homepage_override.mstone", "ignore");
user_pref("browser.aboutwelcome.enabled", false);
user_pref("network.captive-portal-service.enabled", false);
user_pref("network.connectivity-service.enabled", false);"#
            )
            .unwrap();
            drop(prefs);

            let png = tmp.0.join("page.png");

            let mut child = launch
                .command
                .args(["-headless", "-screenshot"])
                .arg(&png)
                .arg(format!("http://{HOST}/proof"))
                .spawn()
                .unwrap();
            let serving = launch.bridge.take().map(|b| {
                let port = b.local.port;
                let handle = b.serve(child.id());
                // This parent test process must not be able to use the child's proxy.
                let mut unrelated = TcpStream::connect(("127.0.0.1", port)).unwrap();
                unrelated
                    .set_read_timeout(Some(Duration::from_secs(8)))
                    .unwrap();
                unrelated.write_all(&[5, 1, 0]).unwrap();
                let result = unrelated.read(&mut [0; 2]);
                assert!(
                    matches!(result, Ok(0))
                        || result.is_err_and(|e| e.kind() == io::ErrorKind::ConnectionReset)
                );
                (handle, port)
            });
            let deadline = Instant::now() + Duration::from_secs(30);
            while child.try_wait().unwrap().is_none() {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(100));
            }
            if let Some((handle, port)) = serving {
                drop(handle);
                let deadline = Instant::now() + Duration::from_secs(5);
                while TcpStream::connect(("127.0.0.1", port)).is_ok() {
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(100));
                }
            }
            drop(done);
            server.join().unwrap();
            drop(launch);
            let served = result.try_recv().is_ok();
            let rendered = png.is_file();
            let _ = fs::remove_file(png);
            fs::remove_dir_all(tmp.0.join("launch-profiles")).unwrap();
            assert!(
                served && rendered,
                "{kind:?} auth={auth}: request={served}, screenshot={rendered}"
            );
            println!("{kind:?} auth={auth} received {HOST}/proof from headless Nightly");
        }
    }
}

#[cfg(windows)]
#[test]
#[ignore = "uses installed Calculator, launches only with APP_PROXY_TEST_CALCULATOR=1"]
fn windows_store_shortcut() {
    use crate::{selection::store, session::Change};
    let tmp = Temp::new("store-launch");
    let mut session = Session::open(&tmp.0).unwrap();
    let key = r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App";
    let item = store::select(key, "计算器").unwrap();
    assert_eq!(item.store, Some(store::Kind::System));
    let token = session.remember(vec![item]).remove(0).selection_id;
    session
        .update_shortcuts(
            0,
            ShortcutEdit::Add {
                selection_ids: vec![token.clone()],
            },
        )
        .unwrap();
    let config = session
        .apply(
            1,
            Change::Proxy {
                id: None,
                name: "local".into(),
                kind: Kind::Http,
                host: "127.0.0.1".into(),
                port: 7890,
                auth: Auth::None,
            },
            None,
        )
        .unwrap();
    let edit = Change::Rule {
        id: None,
        selection_ids: vec![token],
        proxy_id: config.proxies[0].id.clone(),
        on_failure: proxy_core::model::Policy::Restore,
    };
    assert!(matches!(
        session.apply(2, edit, None),
        Err(Problem::StoreProxyUnsupported)
    ));
    drop(session);
    let session = Session::open(&tmp.0).unwrap();
    let plan = session.launch_plan(2, key).unwrap();
    assert!(plan.proxy.is_none());
    if std::env::var("APP_PROXY_TEST_CALCULATOR").as_deref() == Ok("1") {
        assert_eq!(plan.start(&tmp.0).unwrap(), LaunchMode::Direct);
    }
}

#[cfg(windows)]
#[test]
#[ignore = "prepares a proxy command for a registered desktop package without launching it"]
fn windows_store_desktop_plan() {
    use crate::{selection::store, session::Change};
    let tmp = Temp::new("store-desktop");
    let entry = crate::applications::list(&tmp.0, &tmp.0, None)
        .unwrap()
        .items
        .into_iter()
        .find(|s| s.store == Some(store::Kind::Desktop))
        .expect("requires a desktop package");
    let key = entry.app.app_key.clone();
    let executable = Selection::program(&entry.app).unwrap();
    let mut session = Session::open(&tmp.0).unwrap();
    let token = session.remember(vec![entry]).remove(0).selection_id;
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let config = session
        .apply(
            0,
            Change::Proxy {
                id: None,
                name: "local".into(),
                kind: Kind::Http,
                host: "127.0.0.1".into(),
                port: addr.port(),
                auth: Auth::None,
            },
            None,
        )
        .unwrap();
    let saved = session
        .apply(
            1,
            Change::Rule {
                id: None,
                selection_ids: vec![token],
                proxy_id: config.proxies[0].id.clone(),
                on_failure: proxy_core::model::Policy::Block,
            },
            None,
        )
        .unwrap();
    assert_eq!(saved.rules[0].app.app_key, key);
    drop(session);
    let session = Session::open(&tmp.0).unwrap();
    let command = session
        .launch_plan(2, &key)
        .unwrap()
        .prepare(&tmp.0)
        .unwrap()
        .command;
    assert_eq!(
        command.get_program(),
        std::ffi::OsStr::new(&executable.location)
    );
    assert!(
        command
            .get_envs()
            .any(|(k, v)| k.eq_ignore_ascii_case("HTTP_PROXY")
                && v == Some(std::ffi::OsStr::new(&format!("http://{addr}"))))
    );
    drop(listener);
    assert!(matches!(
        session.launch_plan(2, &key).unwrap().prepare(&tmp.0),
        Err(Problem::ProxyUnavailable)
    ));
}

#[test]
fn launch_plan_uses_the_selected_entry_for_rule_and_shortcut_launches() {
    let tmp = Temp::new("launch-selected");
    let mut session = Session::open(&tmp.0).unwrap();
    let item = session
        .select(&[std::env::current_exe().unwrap()])
        .unwrap()
        .remove(0);
    let key = item.app.app_key.clone();
    let config = session
        .apply(
            0,
            crate::session::Change::Proxy {
                id: None,
                name: "Office".into(),
                kind: Kind::Http,
                host: "localhost".into(),
                port: 8080,
                auth: Auth::None,
            },
            None,
        )
        .unwrap();
    let p1 = config.proxies[0].id.clone();
    let config = session
        .apply(
            1,
            crate::session::Change::Rule {
                id: None,
                selection_ids: vec![item.selection_id.clone()],
                proxy_id: p1.clone(),
                on_failure: proxy_core::model::Policy::Block,
            },
            None,
        )
        .unwrap();
    let r1 = config.rules[0].id.clone();
    let config = session
        .apply(
            2,
            crate::session::Change::Proxy {
                id: None,
                name: "Backup".into(),
                kind: Kind::Socks5,
                host: "localhost".into(),
                port: 9090,
                auth: Auth::None,
            },
            None,
        )
        .unwrap();
    let p2 = config
        .proxies
        .iter()
        .find(|p| p.id != p1)
        .unwrap()
        .id
        .clone();
    let config = session
        .apply(
            3,
            crate::session::Change::AddEntry {
                app_key: key.clone(),
                proxy_id: p2.clone(),
                on_failure: proxy_core::model::Policy::Block,
            },
            None,
        )
        .unwrap();
    let r2 = config
        .rules
        .iter()
        .find(|r| r.proxy_id == p2)
        .unwrap()
        .id
        .clone();
    assert_eq!(
        session
            .launch_plan(config.revision, &key)
            .unwrap()
            .proxy
            .as_ref()
            .unwrap()
            .id,
        p1
    );
    let next = session
        .apply(
            config.revision,
            crate::session::Change::SelectRule { id: r2.clone() },
            None,
        )
        .unwrap();
    assert_eq!(
        session
            .launch_plan(next.revision, &key)
            .unwrap()
            .proxy
            .as_ref()
            .unwrap()
            .id,
        p2
    );
    assert_eq!(
        session
            .launch_plan_for(next.revision, &key, Some(&r1))
            .unwrap()
            .proxy
            .as_ref()
            .unwrap()
            .id,
        p1
    );
    assert!(matches!(
        session.launch_plan_for(next.revision, &key, Some("missing")),
        Err(Problem::InvalidInput {
            field: proxy_core::model::Error::MissingRule
        })
    ));
    session
        .update_shortcuts(
            next.revision,
            ShortcutEdit::Pin {
                rule_id: r1.clone(),
            },
        )
        .unwrap();
    let revision = session.config().revision;
    assert_eq!(
        session
            .launch_plan(revision, &key)
            .unwrap()
            .proxy
            .as_ref()
            .unwrap()
            .id,
        p2
    );
    let pinned = serde_json::to_value(session.snapshot()).unwrap();
    assert_eq!(
        pinned["shortcuts"][0]["app"]["appKey"],
        serde_json::json!(key)
    );
    assert_eq!(pinned["shortcuts"][0]["ruleId"], serde_json::json!(r1));
    let revision = session.config().revision;
    session
        .update_shortcuts(revision, ShortcutEdit::Remove { key: r1.clone() })
        .unwrap();
    let shortcuts = serde_json::to_value(session.snapshot()).unwrap()["shortcuts"].clone();
    assert_eq!(shortcuts, serde_json::json!([]));
}
