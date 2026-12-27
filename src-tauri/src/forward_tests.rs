mod paths;

use crate::forward::{BoundPassword, Channel, Routes};
use proxy_core::{
    failure::Failure,
    identity::{Application, Instance, Parent, Process},
    model::{Auth, Config, Kind, Policy, Proxy, Rule},
    outcome::Category,
    upstream::Endpoint,
};
use std::{
    cell::Cell,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

fn instance(pid: u32) -> Instance {
    Instance {
        user: "owner".into(),
        boot: 1,
        pid,
        birth: pid as u64,
    }
}
fn target() -> Endpoint {
    Endpoint::host("target.test", 443).unwrap()
}
fn setup(policy: Policy) -> (Config, Process) {
    let mut active = Config::default();
    active
        .put_proxy(Proxy {
            id: "p".into(),
            name: "test".into(),
            kind: Kind::Http,
            host: "127.0.0.1".into(),
            port: 8080,
            auth: Auth::None,
        })
        .unwrap();
    let app = Application::from_path(&std::env::current_exe().unwrap()).unwrap();
    let process = Process::new(instance(1), app.app_key.clone(), Parent::Root);
    active
        .put_rule(Rule {
            id: "r".into(),
            app,
            proxy_id: "p".into(),
            on_failure: policy,
            selected: true,
        })
        .unwrap();
    (active, process)
}

#[test]
fn restore_once_then_retry_the_proxy_and_never_replay() {
    let (active, parent) = setup(Policy::Restore);
    let child = Process::new(instance(2), "helper".into(), Parent::Known(&parent));
    let routes = Routes::confirmed(&active, &instance(3), 7).unwrap();
    let attempts = Cell::new(0);
    let restores = Cell::new(0);
    for failure in [
        Failure::Connect,
        Failure::Login,
        Failure::Target,
        Failure::Sent,
        Failure::NoReply,
        Failure::Lost,
    ] {
        let flow = routes.select(&child, Category::Tcp, &target()).unwrap();
        assert_eq!(flow.source(), Some(("r", true)));
        let result = flow.open(
            || {
                attempts.set(attempts.get() + 1);
                Err::<(), _>(failure)
            },
            || {
                restores.set(restores.get() + 1);
                Ok(17)
            },
        );
        match failure {
            Failure::Connect | Failure::Login => {
                assert!(matches!(result,Ok(Channel::Restored(17,reason)) if reason==failure))
            }
            _ => assert!(matches!(result,Err(reason) if reason==failure)),
        }
    }
    assert_eq!(attempts.get(), 6);
    assert_eq!(restores.get(), 2);
    let flow = routes.select(&child, Category::Tcp, &target()).unwrap();
    assert!(matches!(
        flow.open(|| Ok(42), || Err::<(), _>(Failure::Lost)),
        Ok(Channel::Proxied(42))
    ));
}

#[test]
fn bypass_scope_and_missing_identity_are_distinct() {
    let (active, app) = setup(Policy::Block);
    let routes = Routes::confirmed(&active, &instance(3), 7).unwrap();
    let helper = Process::new(instance(3), app.app_key().into(), Parent::Known(&app));
    let other = Process::new(
        Instance {
            user: "other".into(),
            ..instance(7)
        },
        app.app_key().into(),
        Parent::Root,
    );
    for process in [&helper, &other] {
        let original = routes.select(process, Category::Tcp, &target()).unwrap();
        assert!(matches!(
            original.open(|| Err::<(), _>(Failure::Lost), || Ok(1)),
            Ok(Channel::Original(1))
        ));
    }
    let missing = Process::new(instance(8), "unknown".into(), Parent::Unknown);
    assert!(matches!(
        routes.select(&missing, Category::Udp, &target()),
        Err(Failure::Lost)
    ));
    let local = Endpoint::Ip("127.0.0.1:53".parse().unwrap());
    assert_eq!(
        routes.select(&app, Category::Udp, &local).unwrap().source(),
        None
    );
    assert_eq!(
        routes.select(&app, Category::Dns, &local).unwrap().source(),
        Some(("r", false))
    );
    let udp = routes.select(&app, Category::Udp, &target()).unwrap();
    assert!(matches!(
        udp.udp(|_| panic!(), None, || Ok(())),
        Ok(Channel::Blocked(Failure::Unsupported))
    ));
}

#[test]
fn invalid_identity_is_neither_a_foreign_user_nor_an_unmatched_app() {
    let (active, app) = setup(Policy::Restore);
    let routes = Routes::confirmed(&active, &instance(3), 7).unwrap();
    let anonymous = Instance {
        user: String::new(),
        ..instance(5)
    };
    let missing = Process::new(anonymous.clone(), app.app_key().into(), Parent::Root);
    let orphan = Process::new(instance(8), "helper".into(), Parent::Known(&missing));
    for process in [
        missing,
        orphan,
        Process::new(instance(0), app.app_key().into(), Parent::Root),
        Process::new(instance(6), String::new(), Parent::Root),
        Process::new(instance(7), "bad\npath".into(), Parent::Root),
    ] {
        for category in [Category::Tcp, Category::Udp, Category::Dns] {
            assert!(matches!(
                routes.select(&process, category, &target()),
                Err(Failure::Lost)
            ));
        }
    }
    assert!(Routes::confirmed(&active, &anonymous, 1).is_err());
}

#[test]
fn slow_proxy_reader_allows_replies_and_receives_every_byte() {
    use crate::transfers::{TcpRelay, Transfers};
    use std::net::Shutdown;

    let transfers = Transfers::default();
    let (mut app, local) = pair();
    let (remote, mut proxy) = pair();
    socket2::SockRef::from(&remote)
        .set_send_buffer_size(8192)
        .unwrap();
    let relay = TcpRelay {
        client: transfers.register("app", local, None),
        upstream: transfers.register("app", remote, None),
    };
    let worker = thread::spawn(move || relay.run());
    let payload: Vec<_> = (0..2_000_003).map(|i| (i % 251) as u8).collect();
    let mut writer = app.try_clone().unwrap();
    thread::scope(|scope| {
        scope.spawn(|| {
            writer.write_all(&payload).unwrap();
            writer.shutdown(Shutdown::Write).unwrap();
        });
        // Leave the request queued until a reverse-direction reply arrives.
        assert_eq!(proxy.peek(&mut [0]).unwrap(), 1);
        proxy.write_all(b"ack").unwrap();
        proxy.shutdown(Shutdown::Write).unwrap();
        let mut reply = Vec::new();
        app.read_to_end(&mut reply).unwrap();
        assert_eq!(reply, b"ack");
        let mut received = Vec::new();
        proxy.read_to_end(&mut received).unwrap();
        assert_eq!(received.len(), payload.len());
        assert!(received == payload);
    });
    worker.join().unwrap().unwrap();
    assert!(transfers.is_empty());
}

#[test]
fn forced_release_stops_an_idle_tcp_relay() {
    use crate::transfers::{TcpRelay, Transfers};
    let transfers = Transfers::default();
    let (mut app, local) = pair();
    let (remote, mut proxy) = pair();
    let relay = TcpRelay {
        client: transfers.register("app", local, None),
        upstream: transfers.register("app", remote, None),
    };
    let (done, finished) = std::sync::mpsc::channel();
    let worker = thread::spawn(move || {
        // Concurrent shutdown may surface as EOF or a socket error.
        let _ = relay.run();
        done.send(()).unwrap();
    });
    let mut data = [0];
    app.write_all(b"x").unwrap();
    proxy.read_exact(&mut data).unwrap();
    assert_eq!(&data, b"x");
    proxy.write_all(b"y").unwrap();
    app.read_exact(&mut data).unwrap();
    assert_eq!(&data, b"y");
    transfers.close_all().unwrap();
    finished.recv_timeout(Duration::from_secs(3)).unwrap();
    worker.join().unwrap();
    assert!(transfers.is_empty());
    for mut peer in [app, proxy] {
        match peer.read(&mut data) {
            Ok(0) => {}
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
            outcome => panic!("unexpected read after forced release: {outcome:?}"),
        }
    }
}

pub(crate) fn pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let server = listener.accept().unwrap().0;
    for socket in [&client, &server] {
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        socket
            .set_write_timeout(Some(Duration::from_secs(3)))
            .unwrap();
    }
    (client, server)
}

#[test]
fn changed_binding_rejects_old_secret_and_new_credentials_establish_tunnel() {
    let (mut active, app) = setup(Policy::Block);
    active.proxies[0].kind = Kind::Socks5;
    active.proxies[0].auth = Auth::Password {
        username: "u".into(),
    };
    let mut old = active.proxies[0].clone();
    old.port += 1;
    let routes = Routes::confirmed(&active, &instance(3), 8).unwrap();
    let endpoint = target();
    let flow = routes.select(&app, Category::Tcp, &endpoint).unwrap();
    let result = flow.tcp(
        |_| panic!(),
        Some(BoundPassword::new(&old, "old")),
        || Ok(()),
    );
    assert!(matches!(result, Ok(Channel::Blocked(Failure::Login))));
    let (client, mut peer) = pair();
    let server = thread::spawn(move || {
        let mut hello = [0; 3];
        peer.read_exact(&mut hello).unwrap();
        assert_eq!(hello, [5, 1, 2]);
        peer.write_all(&[5, 2]).unwrap();
        let mut auth = [0; 7];
        peer.read_exact(&mut auth).unwrap();
        assert!(auth == *b"\x01\x01u\x03new");
        peer.write_all(&[1, 0]).unwrap();
        let mut request = [0; 18];
        peer.read_exact(&mut request).unwrap();
        assert_eq!(&request, b"\x05\x01\x00\x03\x0btarget.test\x01\xbb");
        peer.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 1, 42])
            .unwrap();
    });
    let mut next = Some(client);
    let flow = routes.select(&app, Category::Tcp, &endpoint).unwrap();
    let channel = flow
        .tcp(
            |_| Ok(next.take().unwrap()),
            Some(BoundPassword::new(&active.proxies[0], "new")),
            || Ok(()),
        )
        .unwrap();
    let Channel::Proxied(mut tunnel) = channel else {
        panic!()
    };
    let mut data = [0];
    tunnel.read_exact(&mut data).unwrap();
    assert_eq!(data, [42]);
    server.join().unwrap();
}

const DNS_REQUEST: &[u8] =
    b"\x00\x01\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\x04site\x04test\x00\x00\x01\x00\x01";

#[test]
fn dns_cache_scope_excludes_other_processes_new_paths_and_expired_answers() {
    use std::time::Instant;
    let (active, app) = setup(Policy::Block);
    let owner = instance(9);
    let routes = Routes::confirmed(&active, &owner, 3).unwrap();
    let helper = Process::new(instance(4), "child".into(), Parent::Known(&app));
    let resolver = Endpoint::Ip("127.0.0.1:53".parse().unwrap());
    let flow = routes.select(&app, Category::Dns, &resolver).unwrap();
    let (client, mut peer) = pair();
    let server = thread::spawn(move || {
        let expected = b"CONNECT 127.0.0.1:53 HTTP/1.1\r\nHost: 127.0.0.1:53\r\n\r\n";
        let mut header = vec![0; expected.len()];
        peer.read_exact(&mut header).unwrap();
        assert_eq!(header, expected);
        peer.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        let mut size = [0; 2];
        peer.read_exact(&mut size).unwrap();
        let mut request = vec![0; usize::from(u16::from_be_bytes(size))];
        peer.read_exact(&mut request).unwrap();
        assert_eq!(request, DNS_REQUEST);
        request[2] = 0x81;
        request[3] = 0x80;
        request[7] = 1;
        request.extend([0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 5, 0, 4, 127, 0, 0, 7]);
        peer.write_all(&(request.len() as u16).to_be_bytes())
            .unwrap();
        peer.write_all(&request).unwrap();
    });
    let mut socket = Some(client);
    let channel = flow
        .query(
            DNS_REQUEST,
            |_| Ok(socket.take().unwrap()),
            None,
            || panic!(),
        )
        .unwrap();
    server.join().unwrap();
    let Channel::Proxied(answer) = channel else {
        panic!()
    };
    assert!(answer.packet().ends_with(&[127, 0, 0, 7]));
    let now = Instant::now();
    let until = now + Duration::from_secs(5);
    // The native resolver cannot extend the five-second lifetime on the wire.
    let proof = answer.provenance(now + Duration::from_secs(300)).unwrap();
    let mut changed = DNS_REQUEST.to_vec();
    changed[1] = 20;
    assert!(proof.can_reuse(&flow, &changed, now));
    assert!(!proof.can_reuse(&flow, &changed, until));
    changed[24] = 28;
    assert!(!proof.can_reuse(&flow, &changed, now));
    assert!(!proof.can_reuse(
        &routes.select(&helper, Category::Dns, &resolver).unwrap(),
        DNS_REQUEST,
        now
    ));
    assert!(!proof.can_reuse(
        &routes.select(&app, Category::Dns, &target()).unwrap(),
        DNS_REQUEST,
        now
    ));
    let switched = Routes::confirmed(&active, &owner, 4).unwrap();
    assert!(!proof.can_reuse(
        &switched.select(&app, Category::Dns, &resolver).unwrap(),
        DNS_REQUEST,
        now
    ));
    let reopened = Routes::confirmed(&active, &owner, 3).unwrap();
    assert!(!proof.can_reuse(
        &reopened.select(&app, Category::Dns, &resolver).unwrap(),
        DNS_REQUEST,
        now
    ));
}

#[test]
fn dns_fallback_only_before_any_query_bytes_and_no_local_lookup_for_host() {
    let (active, app) = setup(Policy::Restore);
    let routes = Routes::confirmed(&active, &instance(9), 3).unwrap();
    let resolver = Endpoint::Ip("127.0.0.1:53".parse().unwrap());
    let flow = routes.select(&app, Category::Dns, &resolver).unwrap();
    let restored = flow
        .query(DNS_REQUEST, |_| Err(Failure::Connect), None, || Ok(vec![1]))
        .unwrap();
    assert!(matches!(restored, Channel::Restored(_, Failure::Connect)));
    let (client, mut peer) = pair();
    let worker = thread::spawn(move || {
        let mut data = [0; 1];
        let mut header = Vec::new();
        while !header.ends_with(b"\r\n\r\n") {
            peer.read_exact(&mut data).unwrap();
            header.push(data[0]);
        }
        peer.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
        let mut sink = vec![0; 2 + DNS_REQUEST.len()];
        peer.read_exact(&mut sink).unwrap();
    });
    let mut client = Some(client);
    assert!(matches!(
        flow.query(
            DNS_REQUEST,
            |_| Ok(client.take().unwrap()),
            None,
            || panic!()
        ),
        Err(Failure::NoReply)
    ));
    worker.join().unwrap();
    let named = routes.select(&app, Category::Dns, &target()).unwrap();
    assert!(matches!(
        named.query(DNS_REQUEST, |_| panic!(), None, || panic!()),
        Err(Failure::Target)
    ));
    assert!(matches!(
        named.hostname(|_| Err(Failure::Login), None, || Ok(1)),
        Ok(Channel::Restored(1, Failure::Login))
    ));
}

#[test]
fn socks_udp_roundtrip_checks_destination_and_retains_control_until_drop() {
    use std::net::UdpSocket;
    let timeout = Duration::from_secs(3);
    let relay = UdpSocket::bind("127.0.0.1:0").unwrap();
    relay.set_read_timeout(Some(timeout)).unwrap();
    let [hi, lo] = relay.local_addr().unwrap().port().to_be_bytes();
    let (mut active, app) = setup(Policy::Block);
    active.proxies[0].kind = Kind::Socks5;
    let routes = Routes::confirmed(&active, &instance(3), 1).unwrap();
    let destination = Endpoint::Ip("192.0.2.1:1234".parse().unwrap());
    let (client, mut peer) = pair();
    let server = thread::spawn(move || {
        let mut hello = [0; 3];
        peer.read_exact(&mut hello).unwrap();
        assert_eq!(hello, [5, 1, 0]);
        peer.write_all(&[5, 0]).unwrap();
        let mut request = [0; 10];
        peer.read_exact(&mut request).unwrap();
        assert_eq!(request, [5, 3, 0, 1, 0, 0, 0, 0, 0, 0]);
        peer.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, hi, lo]).unwrap();
        let mut data = [0; 64];
        let (n, source) = relay.recv_from(&mut data).unwrap();
        assert_eq!(&data[..n], &[0, 0, 0, 1, 192, 0, 2, 1, 4, 210, 42]);
        data[7] = 2;
        relay.send_to(&data[..n], source).unwrap();
        thread::sleep(Duration::from_millis(180));
        data[7] = 1;
        relay.send_to(&data[..n], source).unwrap();
        assert_eq!(peer.read(&mut hello).unwrap(), 0);
    });
    let flow = routes.select(&app, Category::Udp, &destination).unwrap();
    let channel = flow
        .udp(
            |proxy| {
                assert_eq!(proxy, &active.proxies[0]);
                Ok(client)
            },
            None,
            || Err::<(), _>(Failure::Lost),
        )
        .unwrap();
    let Channel::Proxied(tunnel) = channel else {
        panic!()
    };
    tunnel.send(&[42]).unwrap();
    assert!(matches!(tunnel.receive(timeout), Err(Failure::NoReply)));
    assert_eq!(tunnel.receive(timeout).unwrap(), [42]);
    drop(tunnel);
    server.join().unwrap();
}

#[test]
fn unsupported_udp_restores_only_when_explicitly_allowed() {
    let (active, app) = setup(Policy::Restore);
    let routes = Routes::confirmed(&active, &instance(3), 1).unwrap();
    let destination = target();
    let flow = routes.select(&app, Category::Udp, &destination).unwrap();
    let channel = flow.udp(|_| panic!(), None, || Ok(17)).unwrap();
    assert!(matches!(
        channel,
        Channel::Restored(17, Failure::Unsupported)
    ));
}

#[test]
fn forced_drain_interrupts_socks_udp_and_leaves_original_path_open() {
    use std::{net::UdpSocket, sync::mpsc};
    let (mut active, app) = setup(Policy::Block);
    active.proxies[0].kind = Kind::Socks5;
    let routes = Routes::confirmed(&active, &instance(3), 1).unwrap();
    let destination = Endpoint::Ip("192.0.2.1:1234".parse().unwrap());
    let (original, mut other) = pair();
    let unmanaged = Process::new(instance(9), "other".into(), Parent::Root);
    let flow = routes
        .select(&unmanaged, Category::Tcp, &destination)
        .unwrap();
    let Channel::Original(mut direct) = flow.tcp(|_| panic!(), None, || Ok(original)).unwrap()
    else {
        panic!()
    };
    assert!(routes.transfers.is_empty());

    let relay = UdpSocket::bind("127.0.0.1:0").unwrap();
    let [hi, lo] = relay.local_addr().unwrap().port().to_be_bytes();
    let (client, mut control) = pair();
    let server = thread::spawn(move || {
        let mut hello = [0; 3];
        control.read_exact(&mut hello).unwrap();
        assert_eq!(hello, [5, 1, 0]);
        control.write_all(&[5, 0]).unwrap();
        let mut request = [0; 10];
        control.read_exact(&mut request).unwrap();
        assert_eq!(request, [5, 3, 0, 1, 0, 0, 0, 0, 0, 0]);
        control
            .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, hi, lo])
            .unwrap();
        assert_eq!(control.read(&mut hello).unwrap(), 0);
    });
    let flow = routes.select(&app, Category::Udp, &destination).unwrap();
    let Channel::Proxied(association) = flow
        .udp(|_| Ok(client), None, || Err::<(), _>(Failure::Lost))
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(routes.transfers.affected(), [app.app_key()]);
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || {
        tx.send(()).unwrap();
        assert!(association.receive(Duration::from_secs(4)).is_err());
        tx.send(()).unwrap();
        assert!(association.send(b"closed").is_err());
    });
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    thread::sleep(Duration::from_millis(50));
    routes.transfers.close_all().unwrap();
    rx.recv_timeout(Duration::from_secs(1)).unwrap();
    server.join().unwrap();
    reader.join().unwrap();
    assert!(routes.transfers.is_empty());
    direct.write_all(&[17]).unwrap();
    let mut message = [0];
    other.read_exact(&mut message).unwrap();
    assert_eq!(message, [17]);
}
