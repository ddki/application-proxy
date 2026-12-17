use proxy_core::{
    failure::{Action, Failure, decide},
    model::Policy,
    upstream::{Endpoint, http_connect, socks_connect, socks_udp_associate, udp_frame, udp_reply},
};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream, UdpSocket},
    thread,
    time::Duration,
};

const LIMIT: Duration = Duration::from_secs(3);

fn pair() -> (TcpStream, TcpStream) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let client = TcpStream::connect_timeout(&listener.local_addr().unwrap(), LIMIT).unwrap();
    let server = listener.accept().unwrap().0;
    for stream in [&client, &server] {
        stream.set_read_timeout(Some(LIMIT)).unwrap();
        stream.set_write_timeout(Some(LIMIT)).unwrap();
    }
    (client, server)
}

fn expect(stream: &mut TcpStream, message: &[u8]) {
    let mut data = vec![0; message.len()];
    stream.read_exact(&mut data).unwrap();
    assert_eq!(data, message);
}

#[test]
fn http_tunnel_preserves_the_first_byte_and_ipv6_authority() {
    let (mut client, mut server) = pair();
    let peer = thread::spawn(move || {
        expect(
            &mut server,
            b"CONNECT [::1]:443 HTTP/1.1\r\nHost: [::1]:443\r\n\r\n",
        );
        server
            .write_all(b"HTTP/1.1 200 Connection established\r\n\r\nhello")
            .unwrap();
    });
    http_connect(&mut client, &Endpoint::Ip("[::1]:443".parse().unwrap())).unwrap();
    expect(&mut client, b"hello");
    peer.join().unwrap();
    assert!(Endpoint::host("test\r\nInjected: true", 443).is_err());
}

#[test]
fn http_failure_never_replays_an_ambiguous_target_failure() {
    for (status, failure) in [
        (407, Failure::Login),
        (405, Failure::Unsupported),
        (502, Failure::Target),
    ] {
        let (mut client, mut server) = pair();
        write!(server, "HTTP/1.1 {status} error\r\n\r\n").unwrap();
        assert_eq!(
            http_connect(&mut client, &Endpoint::host("app.test", 443).unwrap()),
            Err(failure)
        );
    }
    assert_eq!(decide(Policy::Restore, Failure::Target), Action::KeepResult);
}

#[test]
fn socks_asks_the_upstream_to_resolve_the_target() {
    let (mut client, mut server) = pair();
    let peer = thread::spawn(move || {
        expect(&mut server, &[5, 1, 0]);
        server.write_all(&[5, 0]).unwrap();
        expect(&mut server, b"\x05\x01\x00\x03\x08app.test\x01\xbb");
        server
            .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 80, 77])
            .unwrap();
    });
    socks_connect(&mut client, &Endpoint::host("app.test", 443).unwrap()).unwrap();
    expect(&mut client, &[77]);
    peer.join().unwrap();
}

#[test]
fn socks_udp_keeps_control_open_and_rejects_wrong_peer_or_fragment() {
    let (mut client, mut server) = pair();
    let relay = UdpSocket::bind("127.0.0.1:0").unwrap();
    let sender = UdpSocket::bind("127.0.0.1:0").unwrap();
    for socket in [&relay, &sender] {
        socket.set_read_timeout(Some(LIMIT)).unwrap();
    }
    let endpoint = relay.local_addr().unwrap();
    let peer = thread::spawn(move || {
        expect(&mut server, &[5, 1, 0]);
        server.write_all(&[5, 0]).unwrap();
        expect(&mut server, &[5, 3, 0, 1, 0, 0, 0, 0, 0, 0]);
        server.write_all(&[5, 0, 0, 1, 127, 0, 0, 1]).unwrap();
        server.write_all(&endpoint.port().to_be_bytes()).unwrap();
        let mut data = [0; 128];
        let (size, remote) = relay.recv_from(&mut data).unwrap();
        assert_eq!(
            &data[..size],
            b"\x00\x00\x00\x01\x7f\x00\x00\x01\x00\x35test"
        );
        relay.send_to(&data[..size], remote).unwrap();
    });
    assert_eq!(
        socks_udp_associate(&mut client, false).unwrap(),
        Endpoint::Ip(endpoint)
    );
    let target = Endpoint::Ip("127.0.0.1:53".parse().unwrap());
    let request = udp_frame(&target, b"test").unwrap();
    sender.send_to(&request, endpoint).unwrap();
    let mut data = [0; 128];
    let (size, from) = sender.recv_from(&mut data).unwrap();
    assert_eq!(
        udp_reply(&data[..size], from, endpoint, &target).unwrap(),
        b"test"
    );
    assert!(
        udp_reply(
            &data[..size],
            sender.local_addr().unwrap(),
            endpoint,
            &target
        )
        .is_err()
    );
    assert!(udp_reply(&data[..5], from, endpoint, &target).is_err());
    data[2] = 1;
    assert!(udp_reply(&data[..size], from, endpoint, &target).is_err());
    peer.join().unwrap();
}

// A synthetic TCP DNS query under .test, with a separate answer per upstream.
// Each peer has exactly one preconnected loopback destination. It cannot act
// as a general-purpose proxy.
fn query(round: u8, path: u8) -> Vec<u8> {
    let mut packet = vec![0, 0, 0, round, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    let label = if round < 10 {
        format!("same-{round}")
    } else {
        format!("app-{path}-{round}")
    };
    packet.push(label.len() as u8);
    packet.extend_from_slice(label.as_bytes());
    packet.extend_from_slice(b"\x04test\x00\x00\x01\x00\x01");
    packet[..2].copy_from_slice(&((label.len() + 23) as u16).to_be_bytes());
    assert_eq!(packet.len() - 2, label.len() + 23);
    packet
}

fn response(round: u8, path: u8) -> Vec<u8> {
    let mut packet = query(round, path);
    packet[4] = 0x81;
    packet[5] = 0x80;
    packet[9] = 1;
    packet.extend_from_slice(&[0xc0, 12, 0, 1, 0, 1, 0, 0, 0, 0, 0, 4, 127, 0, 0, 10 + path]);
    let length = (packet.len() - 2) as u16;
    packet[..2].copy_from_slice(&length.to_be_bytes());
    packet
}

fn forward_frame(from: &mut TcpStream, to: &mut TcpStream) {
    let mut size = [0; 2];
    from.read_exact(&mut size).unwrap();
    let mut frame = vec![0; u16::from_be_bytes(size).into()];
    from.read_exact(&mut frame).unwrap();
    to.write_all(&size).unwrap();
    to.write_all(&frame).unwrap();
}

#[test]
fn three_distinguishable_loopback_dns_paths() {
    thread::scope(|scope| {
        let mut clients = Vec::new();
        for path in 0..3 {
            let (mut outbound, mut resolver) = pair();
            let address = outbound.peer_addr().unwrap();
            scope.spawn(move || {
                for round in 0..20 {
                    expect(&mut resolver, &query(round, path));
                    resolver.write_all(&response(round, path)).unwrap();
                }
            });
            if path == 2 {
                clients.push(outbound);
                continue;
            }
            let (mut client, mut peer) = pair();
            scope.spawn(move || {
                if path == 0 {
                    expect(
                        &mut peer,
                        format!("CONNECT {address} HTTP/1.1\r\nHost: {address}\r\n\r\n").as_bytes(),
                    );
                    peer.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap();
                } else {
                    expect(&mut peer, &[5, 1, 0]);
                    peer.write_all(&[5, 0]).unwrap();
                    let mut request = vec![5, 1, 0, 1, 127, 0, 0, 1];
                    request.extend(address.port().to_be_bytes());
                    expect(&mut peer, &request);
                    peer.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 1]).unwrap();
                }
                for _ in 0..20 {
                    forward_frame(&mut peer, &mut outbound);
                    forward_frame(&mut outbound, &mut peer);
                }
            });
            if path == 0 {
                http_connect(&mut client, &Endpoint::Ip(address)).unwrap();
            } else {
                socks_connect(&mut client, &Endpoint::Ip(address)).unwrap();
            }
            clients.push(client);
        }
        for round in 0..20 {
            for (path, client) in clients.iter_mut().enumerate() {
                client.write_all(&query(round, path as u8)).unwrap();
            }
            for (path, client) in clients.iter_mut().enumerate() {
                expect(client, &response(round, path as u8));
            }
        }
    })
}

#[test]
fn controlled_refusal_never_sends_target_to_rejecting_socks_peer() {
    for policy in [Policy::Block, Policy::Restore] {
        let (mut client, mut peer) = pair();
        peer.write_all(&[5, 255]).unwrap();
        let reason =
            socks_connect(&mut client, &Endpoint::host("site.test", 443).unwrap()).unwrap_err();
        assert_eq!(reason, Failure::Login);
        assert_eq!(
            decide(policy, reason),
            if policy == Policy::Block {
                Action::Block
            } else {
                Action::RestoreOnce
            }
        );
        drop(client);
        expect(&mut peer, &[5, 1, 0]);
        assert_eq!(peer.read(&mut [0; 1]).unwrap(), 0);
    }
}

#[test]
fn basic_only_on_a_fresh_proxy_connection_after_challenge() {
    use proxy_core::upstream::{Credentials, http_tunnel};
    let (first, mut challenge) = pair();
    let (second, mut authorized) = pair();
    let worker = thread::spawn(move || {
        let first_request = b"CONNECT site.test:443 HTTP/1.1\r\nHost: site.test:443\r\n\r\n";
        expect(&mut challenge, first_request);
        challenge.write_all(b"HTTP/1.1 407 Auth required\r\npRoXy-AuThEnTiCaTe: Basic realm=\"local\"\r\nContent-Length: 8\r\n\r\nnot-data").unwrap();
        expect(&mut authorized,b"CONNECT site.test:443 HTTP/1.1\r\nHost: site.test:443\r\nProxy-Authorization: Basic dGVzdDpwYXNz\r\n\r\n");
        authorized
            .write_all(b"HTTP/1.1 200 OK\r\n\r\nready")
            .unwrap();
        expect(&mut authorized, b"payload");
    });
    let mut sockets = [first, second].into_iter();
    let mut tunnel = http_tunnel(
        || sockets.next().ok_or(Failure::Connect),
        &Endpoint::host("site.test", 443).unwrap(),
        Some(Credentials::new("test", "pass")),
    )
    .unwrap();
    expect(&mut tunnel, b"ready");
    tunnel.write_all(b"payload").unwrap();
    worker.join().unwrap();
}

#[test]
fn unsupported_proxy_challenges_cannot_receive_passwords() {
    use proxy_core::upstream::{Credentials, http_tunnel};
    for header in [
        "Proxy-Authenticate: Digest realm=\"Basic\"",
        "WWW-Authenticate: Basic",
        "Proxy-Authenticate: BasicExtra",
    ] {
        let (client, mut server) = pair();
        write!(server, "HTTP/1.1 407 Denied\r\n{header}\r\n\r\n").unwrap();
        let mut socket = Some(client);
        let login = Credentials::new("test", "pass");
        let result = http_tunnel(
            || Ok(socket.take().expect("unexpected second attempt")),
            &Endpoint::host("site.test", 443).unwrap(),
            Some(login),
        );
        assert!(matches!(result, Err(Failure::Login)));
        expect(
            &mut server,
            b"CONNECT site.test:443 HTTP/1.1\r\nHost: site.test:443\r\n\r\n",
        );
        assert_eq!(server.read(&mut [0; 1]).unwrap(), 0);
    }
}

#[test]
fn socks_password_negotiation_cannot_downgrade_and_checks_octet_limits() {
    use proxy_core::upstream::{Credentials, socks_connect_with_auth, socks_udp_with_auth};
    let target = Endpoint::host("site.test", 443).unwrap();
    for success in [false, true] {
        let (mut client, mut server) = pair();
        let worker = thread::spawn(move || {
            expect(&mut server, &[5, 1, 2]);
            server.write_all(&[5, 2]).unwrap();
            expect(&mut server, b"\x01\x04test\x04pass");
            server.write_all(&[1, u8::from(!success)]).unwrap();
            if success {
                expect(&mut server, &[5, 3, 0, 1, 0, 0, 0, 0, 0, 0]);
                server
                    .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 53])
                    .unwrap();
            } else {
                assert_eq!(server.read(&mut [0; 1]).unwrap(), 0);
            }
        });
        let login = Some(Credentials::new("test", "pass"));
        if success {
            assert_eq!(
                socks_udp_with_auth(&mut client, false, login).unwrap(),
                Endpoint::Ip("127.0.0.1:53".parse().unwrap())
            );
        } else {
            assert_eq!(
                socks_connect_with_auth(&mut client, &target, login),
                Err(Failure::Login)
            );
        }
        drop(client);
        worker.join().unwrap();
    }
    let (mut client, mut server) = pair();
    server.write_all(&[5, 0]).unwrap();
    assert_eq!(
        socks_connect_with_auth(&mut client, &target, Some(Credentials::new("test", "pass"))),
        Err(Failure::Login)
    );
    expect(&mut server, &[5, 1, 2]);
    let long = "密".repeat(86);
    assert_eq!(
        socks_connect_with_auth(&mut client, &target, Some(Credentials::new("test", &long))),
        Err(Failure::Login)
    );
    drop(client);
    assert_eq!(server.read(&mut [0; 1]).unwrap(), 0);
}
