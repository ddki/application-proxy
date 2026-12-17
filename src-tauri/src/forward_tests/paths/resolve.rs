//! Test endpoint for real libnss_resolve clients, only in a fresh private /run.
//! A live child handle and its kernel peer credentials, never its query, select the rule.
use super::*;
use rustix::{
    net::sockopt::socket_peercred,
    process::{
        Pid, PidfdFlags, WaitId, WaitIdOptions, getuid, pidfd_open, set_child_subreaper, waitid,
    },
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::{BufRead, BufReader},
    os::fd::{AsFd, OwnedFd},
    os::unix::{
        fs::MetadataExt,
        net::{UnixListener, UnixStream},
    },
    process::{Command, Stdio},
};

fn identity(pid: u32) -> (Instance, u32) {
    let dir = format!("/proc/{pid}");
    let uid = fs::metadata(&dir).unwrap().uid();
    assert_eq!(uid, getuid().as_raw());
    let stat = fs::read_to_string(format!("{dir}/stat")).unwrap();
    // The command in field 2 may include whitespace or parentheses.
    let mut fields = stat.rsplit_once(')').unwrap().1.split_whitespace();
    let parent = fields.nth(1).unwrap().parse().unwrap();
    let birth = fields.nth(17).unwrap().parse().unwrap();
    (
        Instance {
            user: uid.to_string(),
            pid,
            birth,
            ..instance(pid)
        },
        parent,
    )
}

// The test actors wait for their children. Never infer an exited parent's identity
// from a new process with the same PID.
fn caller(pid: u32, depth: usize) -> (u32, Process, String) {
    assert!(depth < 3);
    let (id, ppid) = identity(pid);
    let file = fs::read_link(format!("/proc/{pid}/exe")).unwrap();
    assert_eq!(file.parent(), std::env::current_exe().unwrap().parent());
    let app = Application::from_path(&file).unwrap();
    let result = if ppid == std::process::id() {
        (
            pid,
            Process::new(id.clone(), app.app_key, Parent::Root),
            app.display_name,
        )
    } else {
        let (root, parent, chain) = caller(ppid, depth + 1);
        assert!(parent.id().birth <= id.birth);
        (
            root,
            Process::new(id.clone(), app.app_key, Parent::Known(&parent)),
            format!("{chain}/{}", app.display_name),
        )
    };
    assert_eq!(identity(pid), (id, ppid));
    result
}

fn read_frame(stream: &UnixStream) -> Vec<u8> {
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut frame = Vec::new();
    BufReader::new(stream.take(4096))
        .read_until(0, &mut frame)
        .unwrap();
    assert_eq!(frame.pop(), Some(0));
    frame
}

// A connected Unix socket may be passed to another process. The peer at
// connect time must match the kernel sender on every part of this request.
// The fixture clients issue one bounded, NUL-terminated call at a time.
fn read_request(stream: &UnixStream, expected: &str) -> Result<Value, u32> {
    use rustix::net::{RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, ReturnFlags, recvmsg};
    use std::{io::IoSliceMut, mem::MaybeUninit};

    let peer = socket_peercred(stream).unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut frame = [0u8; 4096];
    let mut used = 0;
    loop {
        let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmCredentials(1))];
        let mut control = RecvAncillaryBuffer::new(&mut space);
        let received = recvmsg(
            stream,
            &mut [IoSliceMut::new(&mut frame[used..])],
            &mut control,
            RecvFlags::CMSG_CLOEXEC,
        )
        .unwrap();
        assert!(received.bytes > 0 && !received.flags.contains(ReturnFlags::CTRUNC));
        let mut messages = control.drain();
        let Some(RecvAncillaryMessage::ScmCredentials(sender)) = messages.next() else {
            panic!("missing kernel sender");
        };
        assert!(messages.next().is_none());
        if sender != peer {
            return Err(sender.pid.as_raw_pid() as u32);
        }
        used += received.bytes;
        if frame[used - 1] == 0 {
            break;
        }
        assert!(used < frame.len());
    }
    let msg: Value = serde_json::from_slice(&frame[..used - 1]).unwrap();
    assert_eq!(msg["method"], "io.systemd.Resolve.ResolveHostname");
    let params = &msg["parameters"];
    assert_eq!(params["family"].as_i64().unwrap_or(0), 0);
    assert_eq!(params["name"], expected);
    Ok(msg)
}

fn original_lookup(request: &Value) -> Vec<u8> {
    let mut service = UnixStream::connect("/run/systemd/resolve/io.systemd.Resolve").unwrap();
    serde_json::to_writer(&mut service, request).unwrap();
    service.write_all(&[0]).unwrap();
    read_frame(&service)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Expected {
    Address(u8),
    System,
    Blocked,
    Restored,
}
use Expected::{Address, Blocked, Restored, System};

fn resolve(
    routes: &Routes<'_>,
    process: &Process,
    original: &Site,
    request: &Value,
    expected: Expected,
) -> Value {
    let name = request["parameters"]["name"].as_str().unwrap();
    let resolver = Endpoint::host("192.0.2.1", 53).unwrap();
    let flow = routes.select(process, Dns, &resolver).unwrap();
    let mut addresses = Vec::new();
    for (family, kind, size) in [(2, 1, 4), (10, 28, 16)] {
        let mut query = DNS_REQUEST[..12].to_vec();
        for label in name.split('.') {
            assert!((1..=63).contains(&label.len()));
            query.push(label.len() as u8);
            query.extend_from_slice(label.as_bytes());
        }
        query.extend([0, 0, kind, 0, 1]);
        let dial = |p: &Proxy| Ok(connect((std::net::Ipv4Addr::LOCALHOST, p.port).into()));
        let response = match flow
            .query(&query, dial, None, || {
                if flow.source().is_none() {
                    return Ok(original.resolve(&query));
                }
                // Restore the complete hostname lookup once, before any
                // question reached a proxy. The test runner is unselected.
                assert_eq!(expected, Restored);
                assert!(addresses.is_empty());
                Ok(original_lookup(request))
            })
            .unwrap()
        {
            Channel::Original(packet) => packet,
            Channel::Proxied(answer) => answer.packet().to_vec(),
            Channel::Blocked(Failure::Unsupported) => {
                assert_eq!(expected, Blocked);
                assert!(addresses.is_empty());
                return json!({"error": "io.systemd.Resolve.DNSError", "parameters": {"rcode": 5}});
            }
            Channel::Restored(frame, Failure::Unsupported) => {
                assert_eq!(expected, Restored);
                return serde_json::from_slice(&frame).unwrap();
            }
            _ => panic!("unexpected resolved path"),
        };
        // The lab resolver is fixed to a single uncompressed question and one RR.
        assert_eq!(response.len(), query.len() + 12 + size);
        assert_eq!(response[12..query.len()], query[12..]);
        let data = &response[query.len() + 12..];
        addresses.push(json!({ "family": family, "address": data }));
    }
    assert!(matches!(expected, Address(_)));
    json!({ "parameters": { "name": name, "addresses": addresses, "flags": 1 } })
}

// Keep an already verified chain when A exits. The process handle must
// still refer to the same live D, now adopted by the test runner.
struct Adopted {
    root: u32,
    process: Process,
    handle: OwnedFd,
}

impl Adopted {
    fn verify(&self) {
        let pid = self.process.id().pid;
        assert_eq!(
            identity(pid),
            (self.process.id().clone(), std::process::id())
        );
        let file = fs::read_link(format!("/proc/{pid}/exe")).unwrap();
        assert_eq!(file.to_str().unwrap(), self.process.app_key());
        assert!(
            waitid(
                WaitId::PidFd(self.handle.as_fd()),
                WaitIdOptions::EXITED | WaitIdOptions::NOHANG | WaitIdOptions::NOWAIT,
            )
            .unwrap()
            .is_none()
        );
    }
}

// Both failed attempts must leave the original service usable by the same actor.
fn check_held_responses(output: &[u8]) -> &[u8] {
    let mut parts = output.splitn(5, |b| *b == 0);
    for phase in ["before", "denied", "race", "rollback"] {
        let reply: Value = serde_json::from_slice(parts.next().unwrap()).unwrap();
        let params = &reply["parameters"];
        assert_eq!(params["name"], format!("held-{phase}.proxy.test"));
        let records = params["addresses"].as_array().unwrap();
        assert_eq!(records.len(), 2);
        for (family, bytes) in [
            (2, json!([127, 0, 0, 7])),
            (10, json!(std::net::Ipv6Addr::LOCALHOST.octets())),
        ] {
            assert!(
                records
                    .iter()
                    .any(|r| r["family"] == family && r["address"] == bytes)
            );
        }
    }
    println!(
        "held resolver: preflight refused, concurrent open rolled back, original 4/4, same actors retried"
    );
    parts.next().unwrap()
}

enum Mode<'a> {
    Preconnected(&'a mut UnixStream),
    Standalone,
    Paired(&'a mut UnixStream),
    ParentExits(&'a mut UnixStream),
}

fn round(
    listener: &UnixListener,
    lab: &Lab,
    chains: [&str; 3],
    names: &[String; 3],
    expected: [Expected; 3],
    generation: u64,
    mode: Mode<'_>,
) {
    let routes =
        Routes::confirmed(&lab.config, &identity(std::process::id()).0, generation).unwrap();
    let mut pending = HashMap::new();
    let mut pids = [0; 3];
    let held = matches!(mode, Mode::Preconnected(_));
    let parent_exits = matches!(mode, Mode::ParentExits(_));
    let controller = match mode {
        Mode::Standalone => None,
        Mode::Paired(stream) | Mode::Preconnected(stream) | Mode::ParentExits(stream) => {
            Some(stream)
        }
    };
    let mut adopted = None;
    let mode = if controller.is_some() {
        "--wait-resolve"
    } else {
        "--resolve"
    };
    for (index, name) in names.iter().enumerate() {
        let mut chain = chains[index].split('/');
        let executable = std::env::current_exe()
            .unwrap()
            .with_file_name(chain.next().unwrap());
        let mut command = Command::new(executable);
        if held && index == 0 {
            command.env("AP_NSS_HELD", "1");
        } else {
            command.env_remove("AP_NSS_HELD");
        }
        let child = command
            .args([mode, name])
            .stdin(Stdio::piped())
            .stderr(Stdio::piped())
            .args(chain)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        pids[index] = child.id();
        pending.insert(child.id(), (child, index));
    }
    let mut calls = Vec::new();
    // A helper is a different process from the child we launched. Validate
    // each waiting leaf against the live process tree before selecting it.
    let original = controller.and_then(|stream| {
        let mut selected = [0; 3];
        for (&root, (child, index)) in &mut pending {
            let mut bytes = [0; 4];
            child
                .stdout
                .as_mut()
                .unwrap()
                .read_exact(&mut bytes)
                .unwrap();
            let leaf = u32::from_ne_bytes(bytes);
            let (parent, process, chain) = caller(leaf, 0);
            assert_eq!(parent, root);
            assert_eq!(chain, chains[*index]);
            if parent_exits && *index == 0 {
                assert_eq!(chain, "A/D");
                let handle = pidfd_open(
                    Pid::from_raw(leaf.try_into().unwrap()).unwrap(),
                    PidfdFlags::empty(),
                )
                .unwrap();
                let saved = Adopted {
                    root,
                    process: process.clone(),
                    handle,
                };
                // The synthetic A is waiting for its D. D retains the barrier pipe.
                let barrier = child.stdin.take();
                child.kill().unwrap();
                assert!(!child.wait().unwrap().success());
                child.stdin = barrier;
                saved.verify();
                adopted = Some(saved);
            }
            let resolver = Endpoint::host("192.0.2.1", 53).unwrap();
            let flow = routes.select(&process, Dns, &resolver).unwrap();
            if flow.source().is_some() {
                selected[*index] = leaf;
            }
            assert_eq!(selected[*index] != 0, expected[*index] != System);
        }
        if held {
            retry_activation(stream, selected, &mut pending.get_mut(&pids[0]).unwrap().0);
        } else {
            select_actors(stream, selected);
        }
        for (child, _) in pending.values_mut() {
            child.stdin.take().unwrap().write_all(&[1]).unwrap();
        }
        (selected[2] == 0).then(|| pending.remove(&pids[2]).unwrap().0)
    });
    let start = std::time::Instant::now();
    listener.set_nonblocking(true).unwrap();
    for _ in 0..pending.len() {
        let stream = loop {
            match listener.accept() {
                Ok((stream, _)) => break stream,
                Err(e)
                    if e.kind() == std::io::ErrorKind::WouldBlock && start.elapsed() < TIMEOUT =>
                {
                    thread::sleep(Duration::from_millis(2));
                }
                Err(e) => panic!("waiting for {} NSS calls: {e}", pending.len()),
            }
        };
        let peer = socket_peercred(&stream).unwrap();
        assert_eq!(peer.uid, getuid());
        let pid = peer.pid.as_raw_pid() as u32;
        let (root, process, chain) =
            if let Some(saved) = adopted.as_ref().filter(|a| a.process.id().pid == pid) {
                saved.verify();
                (saved.root, saved.process.clone(), String::from("A/D"))
            } else {
                caller(pid, 0)
            };
        let (child, index) = pending.remove(&root).expect("unknown kernel peer");
        assert_eq!(chain, chains[index]);
        let request = read_request(&stream, &names[index]).unwrap();
        calls.push((stream, child, process, request, expected[index]));
    }
    if let Some(child) = original {
        check_original(child.wait_with_output().unwrap());
    }
    thread::scope(|scope| {
        for (mut stream, child, process, request, outcome) in calls {
            let routes = &routes;
            let preconnected = held && process.id().pid == pids[0];
            let exited = adopted
                .as_ref()
                .is_some_and(|a| a.process.id() == process.id());
            scope.spawn(move || {
                let response = resolve(routes, &process, &lab.original, &request, outcome);
                serde_json::to_writer(&mut stream, &response).unwrap();
                stream.write_all(&[0]).unwrap();
                drop(stream);
                let output = child.wait_with_output().unwrap();
                let tag = match outcome {
                    Blocked => {
                        assert_eq!(output.status.code(), Some(1));
                        assert!(output.stdout.is_empty());
                        return;
                    }
                    Restored => return check_original(output),
                    Address(tag) => tag,
                    System => unreachable!(),
                };
                assert_eq!(output.status.success(), !exited);
                let stdout = if preconnected {
                    check_held_responses(&output.stdout)
                } else {
                    &output.stdout
                };
                let text = std::str::from_utf8(stdout).unwrap();
                let mut answers: Vec<_> = text.lines().collect();
                answers.sort_unstable();
                assert_eq!(
                    answers,
                    [format!("192.0.2.{tag}"), format!("2001:db8::{tag:x}")]
                );
            });
        }
    });
    if let Some(saved) = adopted {
        let status = waitid(WaitId::PidFd(saved.handle.as_fd()), WaitIdOptions::EXITED)
            .unwrap()
            .unwrap();
        assert_eq!(status.exit_status(), Some(0));
        assert_eq!(
            waitid(
                WaitId::PidFd(saved.handle.as_fd()),
                WaitIdOptions::EXITED | WaitIdOptions::NOHANG
            )
            .unwrap_err(),
            rustix::io::Errno::CHILD
        );
        println!("parent exited before lookup: adopted D inherited A, reaped handle rejected");
    }
}

#[test]
#[ignore = "requires isolated NSS test container"]
fn system_callers() {
    assert_eq!(std::env::var("AP_NSS_FIXTURE").as_deref(), Ok("1"));
    assert!(std::path::Path::new("/run/.containerenv").is_file());
    assert_ne!(getuid().as_raw(), 0);
    let listener = UnixListener::bind("/run/systemd/resolve/io.systemd.Resolve").unwrap();
    rustix::net::sockopt::set_socket_passcred(&listener, true).unwrap();
    let http = Path::new(11, Kind::Http, false);
    let socks = Path::new(12, Kind::Socks5, false);
    let mut lab = Lab::new(&http, &socks, false);
    let direct = ["A", "B", "C"];
    for mode in ["same", "distinct"] {
        for n in 0..10 {
            let names = std::array::from_fn(|i| {
                let label = if mode == "same" { 0 } else { i };
                format!("{mode}-{n}-{label}.proxy.test")
            });
            round(
                &listener,
                &lab,
                direct,
                &names,
                [Address(11), Address(12), Address(10)],
                1,
                Mode::Standalone,
            );
            let total = 2 * (n + 1);
            for site in [&http.site, &socks.site, &lab.original] {
                assert_eq!(
                    site.hits.read()[2],
                    total + if mode == "same" { 0 } else { 20 }
                );
            }
            println!(
                "NSS round {} {} generation=1 A=HTTP B=SOCKS5 C=original A+AAAA=ok",
                mode,
                n + 1
            );
        }
        println!("NSS {mode}: 30/30 kernel peers and dual-stack responses");
    }
    for path in [&http, &socks] {
        assert_eq!(path.attempts.read(), [0, 0, 40]);
        assert_eq!(path.site.hits.read(), path.attempts.read());
    }
    assert_eq!(lab.original.hits.read(), [0, 0, 40]);
    // Swap both proxies and request a name already resolved in generation 1.
    let [a, b] = lab.config.rules.as_mut_slice() else {
        panic!()
    };
    std::mem::swap(&mut a.proxy_id, &mut b.proxy_id);
    let same = std::array::from_fn(|_| "same-0-0.proxy.test".to_string());
    round(
        &listener,
        &lab,
        direct,
        &same,
        [Address(12), Address(11), Address(10)],
        2,
        Mode::Standalone,
    );
    for site in [&http.site, &socks.site, &lab.original] {
        assert_eq!(site.hits.read(), [0, 0, 42]);
    }
    println!("NSS switch: 3/3 fresh responses, A + AAAA at each resolver");
    helper_rounds(&listener, &mut lab, None);
    for (path, count) in [(&http, 48), (&socks, 50)] {
        assert_eq!(path.attempts.read(), [0, 0, count]);
        assert_eq!(path.site.hits.read(), path.attempts.read());
    }
    assert_eq!(lab.original.hits.read(), [0, 0, 46]);
    println!("NSS helpers: 9/9 inherited, overridden and restored responses");
    fs::File::create_new("nss-passed").unwrap();
}

fn helper_rounds(listener: &UnixListener, lab: &mut Lab, mut controller: Option<&mut UnixStream>) {
    let names = std::array::from_fn(|_| "helpers.proxy.test".to_string());
    let direct = if controller.is_some() {
        System
    } else {
        Address(10)
    };
    let helpers = ["A/D", "A/D/E", "D"];
    round(
        listener,
        lab,
        helpers,
        &names,
        [Address(12), Address(12), direct],
        2,
        controller
            .as_deref_mut()
            .map_or(Mode::Standalone, Mode::Paired),
    );
    let mut override_d = lab.config.rules[1].clone();
    override_d.id = "helper".into();
    override_d.app =
        Application::from_path(&std::env::current_exe().unwrap().with_file_name("D")).unwrap();
    lab.config.put_rule(override_d).unwrap();
    round(
        listener,
        lab,
        helpers,
        &names,
        [Address(11); 3],
        3,
        controller
            .as_deref_mut()
            .map_or(Mode::Standalone, Mode::Paired),
    );
    lab.config.remove_rule("helper").unwrap();
    round(
        listener,
        lab,
        helpers,
        &names,
        [Address(12), Address(12), direct],
        4,
        controller
            .as_deref_mut()
            .map_or(Mode::Standalone, Mode::Paired),
    );
    if let Some(stream) = controller {
        set_child_subreaper(Some(Pid::INIT)).unwrap();
        round(
            listener,
            lab,
            helpers,
            &names,
            [Address(12), Address(12), System],
            4,
            Mode::ParentExits(stream),
        );
        set_child_subreaper(None).unwrap();
    }
}

fn retry_activation(stream: &mut UnixStream, pids: [u32; 3], app: &mut std::process::Child) {
    let step = |app: &mut std::process::Child, action| {
        app.stdin.as_mut().unwrap().write_all(&[action]).unwrap();
        expect_byte(app.stdout.as_mut().unwrap(), b'x');
    };
    // A has a pre-existing resolver. Neither rule may be installed.
    send_actors(stream, pids);
    expect_byte(stream, b'b');
    step(app, b'b');

    // Inject a new resolver between the clean preflight and link creation.
    send_actors(stream, pids);
    expect_byte(stream, b'p');
    step(app, b'p');
    stream.write_all(b"c").unwrap();
    expect_byte(stream, b'r');
    step(app, b'r');

    // The application has closed its second channel. Recheck its identity
    // before retrying the same pair. This time no new connection intervenes.
    for (pid, label) in pids[..2].iter().zip(["A", "B"]) {
        let (root, _, chain) = caller(*pid, 0);
        assert_eq!(root, *pid);
        assert_eq!(chain, label);
    }
    send_actors(stream, pids);
    expect_byte(stream, b'p');
    stream.write_all(b"c").unwrap();
    expect_byte(stream, b'x');
}

fn expect_byte(reader: &mut impl Read, expected: u8) {
    let mut byte = [0];
    reader.read_exact(&mut byte).unwrap();
    assert_eq!(byte, [expected]);
}

fn send_actors(stream: &mut UnixStream, pids: [u32; 3]) {
    for pid in pids {
        stream.write_all(&pid.to_ne_bytes()).unwrap();
    }
}

fn select_actors(stream: &mut UnixStream, pids: [u32; 3]) {
    send_actors(stream, pids);
    expect_byte(stream, b'x');
}

fn check_original(output: std::process::Output) {
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    let mut answers: Vec<_> = text.lines().collect();
    answers.sort_unstable();
    assert_eq!(answers, ["127.0.0.7", "::1"]);
}

#[test]
#[ignore = "requires the private NSS link and real systemd-resolved"]
fn paired_callers() {
    assert_eq!(std::env::var("AP_NSS_FIXTURE").as_deref(), Ok("paired"));
    assert!(std::path::Path::new("/run/.containerenv").is_file());
    assert_ne!(getuid().as_raw(), 0);
    let mut controller = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned().unwrap());
    let endpoint = "/tmp/ap-nss-test.sock";
    let listener = UnixListener::bind(endpoint).unwrap();
    rustix::net::sockopt::set_socket_passcred(&listener, true).unwrap();
    let http = Path::new(11, Kind::Http, false);
    let socks = Path::new(12, Kind::Socks5, false);
    let mut lab = Lab::new(&http, &socks, false);
    let actors = ["A", "B", "C"];
    let original = |actor: &str, name: &str| {
        let exe = std::env::current_exe().unwrap().with_file_name(actor);
        check_original(
            Command::new(exe)
                .args(["--resolve", name])
                .output()
                .unwrap(),
        );
    };
    let warm = "same-0-0.proxy.test";
    original("A", warm);
    let mut questions = 0;
    for mode in ["same", "distinct"] {
        for n in 0..10 {
            let names = std::array::from_fn(|i| {
                let label = if mode == "same" { 0 } else { i };
                format!("{mode}-{n}-{label}.proxy.test")
            });
            round(
                &listener,
                &lab,
                actors,
                &names,
                [Address(11), Address(12), System],
                1,
                if questions == 0 {
                    Mode::Preconnected(&mut controller)
                } else {
                    Mode::Paired(&mut controller)
                },
            );
            questions += 2;
            for path in [&http, &socks] {
                assert_eq!(path.attempts.read(), [0, 0, questions]);
                assert_eq!(path.site.hits.read(), path.attempts.read());
            }
            println!("paired {mode} {} A=HTTP B=SOCKS5 C=resolved", n + 1);
        }
    }
    let [a, b] = lab.config.rules.as_mut_slice() else {
        panic!()
    };
    std::mem::swap(&mut a.proxy_id, &mut b.proxy_id);
    let same = std::array::from_fn(|_| warm.to_string());
    round(
        &listener,
        &lab,
        actors,
        &same,
        [Address(12), Address(11), System],
        2,
        Mode::Paired(&mut controller),
    );
    for path in [&http, &socks] {
        assert_eq!(path.attempts.read(), [0, 0, 42]);
        assert_eq!(path.site.hits.read(), path.attempts.read());
    }
    assert_eq!(lab.original.hits.read(), [0; 3]);
    helper_rounds(&listener, &mut lab, Some(&mut controller));
    for (path, count) in [(&http, 48), (&socks, 54)] {
        assert_eq!(path.attempts.read(), [0, 0, count]);
        assert_eq!(path.site.hits.read(), path.attempts.read());
    }
    assert_eq!(lab.original.hits.read(), [0; 3]);
    println!("paired helpers: 12/12 inheritance, override, restore and parent exit");
    // Both rules now share the same upstream. B's restored answer warms the
    // system cache. Recovery must use the proxy even for that same question.
    let [a, b] = lab.config.rules.as_mut_slice() else {
        panic!()
    };
    b.proxy_id.clone_from(&a.proxy_id);
    let mut attempts = socks.attempts.read()[2];
    let mut hits = socks.site.hits.read()[2];
    for n in 0..10 {
        let names = std::array::from_fn(|i| format!("fault-{n}-{i}.proxy.test"));
        for (fault, expected, tries, delivered) in [
            (Fault::Reject(Dns), [Blocked, Restored, System], 2, 0),
            (Fault::None, [Address(12), Address(12), System], 4, 4),
        ] {
            *socks.fault.lock().unwrap() = fault;
            round(
                &listener,
                &lab,
                actors,
                &names,
                expected,
                5,
                Mode::Paired(&mut controller),
            );
            attempts += tries;
            hits += delivered;
            assert_eq!(socks.attempts.read(), [0, 0, attempts]);
            assert_eq!(socks.site.hits.read(), [0, 0, hits]);
            assert_eq!(lab.original.hits.read(), [0; 3]);
        }
    }
    assert_eq!(http.attempts.read(), [0, 0, 48]);
    println!(
        "paired DNS rejection: blocked=10 restored=10 recovered=20 unaffected=20 attempts=60 delivered=40"
    );
    original("A", "held-reuse.proxy.test");
    persistent_callers(listener, controller, &mut lab, &http, &socks);
    assert_eq!(
        UnixStream::connect(endpoint).unwrap_err().kind(),
        std::io::ErrorKind::NotFound
    );
    for actor in actors {
        original(actor, warm);
        original(
            actor,
            &format!("released-{}.proxy.test", actor.to_lowercase()),
        );
    }
    println!("paired switch: A=SOCKS5 B=HTTP C=resolved, release=6/6 original");
}

// Re-evaluate the same question on the same channels after a rule swap.
// The kernel counts exactly one new connection per caller across all phases.
fn persistent_callers(
    listener: UnixListener,
    mut controller: UnixStream,
    lab: &mut Lab,
    http: &Path,
    socks: &Path,
) {
    use crate::{
        platform::{LossReason, ReleaseReason},
        session::{Change, Session},
        tests::{
            Temp,
            native_readback::{confirm, controlled_by, view},
        },
    };
    let mut apps = ["A", "B"].map(|label| {
        let mut child = Command::new(std::env::current_exe().unwrap().with_file_name(label))
            .arg("--persistent-resolve")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        expect_byte(child.stdout.as_mut().unwrap(), b'x');
        let (root, process, chain) = caller(child.id(), 0);
        assert_eq!(root, child.id());
        assert_eq!(chain, label);
        (child, process)
    });
    let pids = [apps[0].0.id(), apps[1].0.id()];
    let dir = Temp::new("nss");
    lab.config.rules[1].proxy_id = "11".into();
    fs::write(
        dir.0.join("config.json"),
        serde_json::to_vec(&lab.config).unwrap(),
    )
    .unwrap();
    let (mut owner, _) = controlled_by(
        identity(std::process::id()).0,
        Session::open(&dir.0).unwrap(),
        Box::new(|_, request| Ok(request.clone())),
        Box::new(move || Ok(pids.iter().map(|pid| caller(*pid, 0).1).collect())),
    );
    let session = owner.session.as_mut().unwrap();
    for rule in &lab.config.rules {
        confirm(
            session,
            Change::Enable {
                id: rule.id.clone(),
                enabled: true,
            },
        )
        .unwrap();
    }
    select_actors(&mut controller, [pids[0], pids[1], 0]);
    listener.set_nonblocking(false).unwrap();
    let mut streams = [None, None];
    let send = |app: &mut std::process::Child, action| {
        app.stdin.as_mut().unwrap().write_all(&[action]).unwrap();
    };
    let reply = |mut stream: &UnixStream, app: &mut std::process::Child, response: Value| {
        let mut frame = serde_json::to_vec(&response).unwrap();
        frame.push(0);
        stream.write_all(&frame).unwrap();
        let mut received = vec![0; frame.len()];
        app.stdout
            .as_mut()
            .unwrap()
            .read_exact(&mut received)
            .unwrap();
        assert_eq!(received, frame);
    };
    let start = [http, socks].map(|path| (path.attempts.read()[2], path.site.hits.read()[2]));
    for (step, tags) in [[12u8, 11], [11, 12]].into_iter().enumerate() {
        if step == 1 {
            for (rule, tag) in lab.config.rules.iter().zip(tags) {
                let edit = Change::Rule {
                    id: Some(rule.id.clone()),
                    selection_ids: vec![],
                    proxy_id: tag.to_string(),
                    on_failure: rule.on_failure,
                };
                confirm(session, edit).unwrap();
            }
        }
        let routes = session.routes().unwrap();
        for (i, (child, process)) in apps.iter_mut().enumerate() {
            send(child, b'q');
            let stream = streams[i].get_or_insert_with(|| listener.accept().unwrap().0);
            let pid = socket_peercred(&*stream).unwrap().pid.as_raw_pid() as u32;
            assert_eq!(pid, child.id());
            let request = read_request(stream, "held-reuse.proxy.test").unwrap();
            assert_eq!(caller(pid, 0).1.id(), process.id());
            let response = resolve(&routes, process, &lab.original, &request, Address(tags[i]));
            let answers = &response["parameters"]["addresses"];
            assert_eq!(answers[0]["address"], json!([192, 0, 2, tags[i]]));
            let v6 = std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, tags[i].into());
            assert_eq!(answers[1]["address"], json!(v6.octets()));
            reply(stream, child, response);
        }
    }

    // A passes its end to D. SO_PEERCRED alone still identifies A. Reject
    // the request before resolving it, even though D is A's descendant.
    let [Some(a), Some(b)] = streams else {
        unreachable!()
    };
    let [(mut first, _), (mut second, app_b)] = apps;
    send(&mut first, b'd');
    let mut raw = [0; 4];
    first.stdout.as_mut().unwrap().read_exact(&mut raw).unwrap();
    let writer = u32::from_ne_bytes(raw);
    assert_eq!(
        read_request(&a, "held-shared.proxy.test").unwrap_err(),
        writer
    );
    let (root, _, chain) = caller(writer, 0);
    assert_eq!(root, first.id());
    assert_eq!(chain, "A/D");
    assert_eq!(
        socket_peercred(&a).unwrap().pid.as_raw_pid() as u32,
        first.id()
    );
    // The fixture supplies rule readback, but the release callback must wait
    // for the real controller to verify zero links and an empty selection.
    let before = view(session);
    assert_eq!(before["generation"], 4);
    let endpoint = listener
        .local_addr()
        .unwrap()
        .as_pathname()
        .unwrap()
        .to_owned();
    owner.resources.release = Some(Box::new(move |reason, _, force| {
        assert_eq!(reason, ReleaseReason::ComponentLost);
        assert!(force);
        select_actors(&mut controller, [0; 3]);
        fs::remove_file(&endpoint).unwrap();
        Ok(0)
    }));
    drop(listener);
    owner
        .lost(
            before["sessionId"].as_str().unwrap(),
            4,
            LossReason::AttributionUnavailable,
        )
        .unwrap();
    let session = owner.readable().unwrap().unwrap();
    assert!(session.routes().is_err());
    let after = view(session);
    assert_eq!(after["effective"], json!([]));
    assert_eq!(after["canEnable"], false);
    assert_eq!(after["protectionLost"]["reason"], "attributionUnavailable");
    assert_eq!(after["protectionLost"]["cleanupPending"], false);
    assert_eq!(after["protectionLost"]["ruleIds"], json!(["0", "1"]));
    assert_eq!(session.config().rules.len(), 2);
    drop(a);
    assert!(first.wait().unwrap().success());

    // On the surviving channel relay B's new question via the original service.
    send(&mut second, b'q');
    let request = read_request(&b, "held-disabled.proxy.test").unwrap();
    assert_eq!(caller(second.id(), 0).1.id(), app_b.id());
    let response: Value = serde_json::from_slice(&original_lookup(&request)).unwrap();
    let records = response["parameters"]["addresses"].as_array().unwrap();
    assert_eq!(records.len(), 2);
    for bytes in [
        json!([127, 0, 0, 7]),
        json!(std::net::Ipv6Addr::LOCALHOST.octets()),
    ] {
        assert!(records.iter().any(|r| r["address"] == bytes));
    }
    reply(&b, &mut second, response);
    assert!(second.wait().unwrap().success());
    for (path, (attempts, hits)) in [http, socks].into_iter().zip(start) {
        assert_eq!(path.attempts.read()[2], attempts + 4);
        assert_eq!(path.site.hits.read()[2], hits + 4);
    }
    println!(
        "persistent DNS: switched 4/4, changed writer denied 1/1, protectionLost=2, original after loss 1/1"
    );
}
