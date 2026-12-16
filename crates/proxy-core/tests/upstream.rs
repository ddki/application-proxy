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
