//! Independent Windows owner check. Only the disposable actors use these echo sockets.
//! Query the OS before decoding the actor's label. Never rely on a port table for routing.
use super::*;
use std::{
    collections::BTreeMap, net::IpAddr, path::Path as Directory, process::Command, time::Instant,
};

const CHAINS: [&str; 6] = ["A", "B", "C", "D", "A/D", "A/D/E"];

fn owner(dir: &Directory, peer: SocketAddr, remote: u16) -> (String, Process) {
    assert!(peer.ip().is_loopback());
    let output = Command::new(dir.join("probe.exe"))
        .arg(if peer.is_ipv4() { "4" } else { "6" })
        .arg(peer.port().to_string())
        .arg(remote.to_string())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let mut chain = Vec::new();
    let mut process = None;
    for row in std::str::from_utf8(&output.stdout).unwrap().lines().rev() {
        let mut fields = row.split_ascii_whitespace();
        let label = fields.next().unwrap();
        assert!(matches!(label, "A" | "B" | "C" | "D" | "E"));
        let pid = fields.next().unwrap().parse().unwrap();
        let birth = fields.next().unwrap().parse().unwrap();
        assert!(fields.next().is_none());
        let app = Application::from_path(&dir.join(format!("{label}.exe"))).unwrap();
        let parent = process.as_ref().map_or(Parent::Root, Parent::Known);
        process = Some(Process::new(
            Instance {
                birth,
                ..instance(pid)
            },
            app.app_key,
            parent,
        ));
        chain.push(label);
    }
    (chain.join("/"), process.unwrap())
}

fn observe(dir: &Directory, host: IpAddr) -> BTreeMap<String, Process> {
    let tcp = TcpListener::bind((host, 0)).unwrap();
    let udp = UdpSocket::bind((host, 0)).unwrap();
    let port = tcp.local_addr().unwrap().port();
    let udp_port = udp.local_addr().unwrap().port();
    tcp.set_nonblocking(true).unwrap();
    udp.set_read_timeout(Some(TIMEOUT)).unwrap();
    let mut actors: Vec<_> = CHAINS[..4]
        .iter()
        .map(|name| {
            Command::new(dir.join(format!("{name}.exe")))
                .arg(host.to_string())
                .arg(port.to_string())
                .arg(udp_port.to_string())
                .arg(name)
                .spawn()
                .unwrap()
        })
        .collect();
    let observed = thread::scope(|scope| {
        let packets = scope.spawn(|| {
            let mut owners = BTreeMap::new();
            for _ in CHAINS {
                let mut data = [0; 128];
                let (_, peer) = udp.peek_from(&mut data).unwrap();
                let (chain, process) = owner(dir, peer, 0);
                let (len, sender) = udp.recv_from(&mut data).unwrap();
                assert_eq!(sender, peer);
                assert_eq!(&data[..len], format!("{chain}\n").as_bytes());
                udp.send_to(&data[..len], peer).unwrap();
                assert!(owners.insert(chain, process.id().clone()).is_none());
            }
            owners
        });
        let mut connections = BTreeMap::new();
        let deadline = Instant::now() + TIMEOUT;
        for _ in CHAINS {
            let (mut stream, peer) = loop {
                match tcp.accept() {
                    Ok(value) => break value,
                    Err(e)
                        if e.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(2))
                    }
                    Err(e) => panic!("test connection did not arrive: {e}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            prepare(&stream);
            let (chain, process) = owner(dir, peer, port);
            let expected = format!("{chain}\n");
            let data = read(&mut stream, expected.len());
            assert_eq!(data, expected.as_bytes());
            stream.write_all(&data).unwrap();
            assert!(connections.insert(chain, process).is_none());
        }
        let packets = packets.join().unwrap();
        for chain in CHAINS {
            assert!(packets[chain] == *connections[chain].id());
        }
        connections
    });
    for actor in &mut actors {
        assert!(actor.wait().unwrap().success());
    }
    assert_eq!(observed["D"].app_key(), observed["A/D"].app_key());
    assert_ne!(observed["D"].id(), observed["A/D"].id());
    observed
}

#[test]
#[ignore = "requires the Windows SDK fixture"]
fn loopback_owners() {
    let folder = std::env::var_os("AP_WINDOWS_FIXTURE").unwrap();
    let dir = Directory::new(&folder);
    assert!(dir.is_absolute());
    let http = Path::new(11, Kind::Http, false);
    let socks = Path::new(12, Kind::Socks5, false);
    for host in ["127.0.0.1", "::1"] {
        let actors = observe(dir, host.parse().unwrap());
        let mut lab = Lab::new(&http, &socks, false);
        for (rule, name) in lab.config.rules.iter_mut().zip(["A", "B"]) {
            rule.app = Application::from_path(&dir.join(format!("{name}.exe"))).unwrap();
        }
        // Replay only the verified identities in the protocol lab, not any actor traffic.
        for step in 0..3 {
            if step == 1 {
                let mut rule = lab.config.rules[1].clone();
                rule.id = "helper".into();
                rule.app = Application::from_path(&dir.join("D.exe")).unwrap();
                lab.config.put_rule(rule).unwrap();
            } else if step == 2 {
                lab.config.remove_rule("helper").unwrap();
            }
            for (name, process) in &actors {
                let tag = match name.as_str() {
                    "B" => 12,
                    "D" | "A/D" | "A/D/E" if step == 1 => 12,
                    "C" | "D" => 10,
                    "A" | "A/D" | "A/D/E" => 11,
                    _ => panic!("unexpected fixture chain"),
                };
                assert_eq!(lab.exchange_for(process, Tcp, "ok"), Some(tag));
                assert_eq!(
                    lab.exchange_for(process, Udp, "ok"),
                    (tag != 11).then_some(tag)
                );
            }
        }
        assert_eq!(lab.original.hits.read(), [5, 5, 0]);
        println!("{host} Windows ownership: 6 TCP + 6 UDP, 36 path decisions verified");
    }
    assert_eq!(http.attempts.read(), [14, 0, 0]);
    assert_eq!(socks.attempts.read(), [12, 12, 0]);
    assert_eq!(http.site.hits.read(), http.attempts.read());
    assert_eq!(socks.site.hits.read(), socks.attempts.read());
    std::fs::File::create_new(dir.join("owners-passed")).unwrap();
}

// The synthetic callers explicitly select an endpoint. Its index selects a
// fixture path, never a trusted identity for arbitrary Windows DNS traffic.
#[test]
#[ignore = "requires Windows DNS Client and five free loopback endpoints"]
fn cooperative_dns_paths() {
    use std::process::Stdio;
    let http = Path::new(11, Kind::Http, false);
    let socks = Path::new(12, Kind::Socks5, false);
    let lab = Lab::new(&http, &socks, false);
    let routes = Routes::confirmed(&lab.config, &instance(9), 1).unwrap();
    let resolver = Endpoint::host("192.0.2.1", 53).unwrap();
    let script =
        Directory::new(env!("CARGO_MANIFEST_DIR")).join("../tests/fixtures/windows_dns_paths.py");
    let mut child = Command::new("python")
        .arg("-B")
        .arg(script)
        .arg("--protocol-lab")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdout.take().unwrap();
    let mut output = child.stdin.take().unwrap();
    let mut route = [0u8; 1];
    while input.read(&mut route).unwrap() == 1 {
        let app = match route[0] {
            1 | 5 => 0,
            2 | 4 => 1,
            3 => 2,
            _ => panic!("unexpected DNS endpoint"),
        };
        let mut size = [0; 2];
        input.read_exact(&mut size).unwrap();
        let mut query = vec![0; u16::from_be_bytes(size) as usize];
        assert!((12..=512).contains(&query.len()));
        input.read_exact(&mut query).unwrap();
        let flow = routes.select(&lab.apps[app], Dns, &resolver).unwrap();
        let dial = |p: &Proxy| Ok(connect((std::net::Ipv4Addr::LOCALHOST, p.port).into()));
        let answer = match flow
            .query(&query, dial, None, || Ok(lab.original.resolve(&query)))
            .unwrap()
        {
            Channel::Proxied(answer) => answer.packet().to_vec(),
            Channel::Original(answer) => answer,
            _ => panic!("unexpected DNS fallback"),
        };
        output
            .write_all(&(answer.len() as u16).to_be_bytes())
            .unwrap();
        output.write_all(&answer).unwrap();
    }
    assert!(child.wait().unwrap().success());
    for path in [&http, &socks] {
        assert_eq!(path.attempts.read(), path.site.hits.read());
        assert!(path.attempts.read()[2] >= 40);
    }
    assert!(lab.original.hits.read()[2] >= 30);
    println!(
        "DNS received HTTP/SOCKS5/original: {}/{}/{}",
        http.site.hits.read()[2],
        socks.site.hits.read()[2],
        lab.original.hits.read()[2]
    );
}
