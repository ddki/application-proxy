//! Loopback calibration for the real flow selector and protocol clients.
//! Every accepted target maps to a fixed test service. Never dial a wire address.
use super::*;

#[cfg(target_os = "linux")]
mod resolve;
#[cfg(windows)]
mod windows;
use proxy_core::outcome::Category::{Dns, Tcp, Udp};
use std::{
    net::{SocketAddr, UdpSocket},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst},
    },
};

const TIMEOUT: Duration = Duration::from_secs(4);
const LOCAL: &str = "127.0.0.1:0";
const GET: &[u8] = b"GET / HTTP/1.1\r\nHost: lab.test\r\n\r\n";
const OK: &[u8] = b"HTTP/1.1 200 OK\r\nContent-Length: 1\r\n\r\n";
const DENIED: &[u8] = b"HTTP/1.1 403 Forbidden\r\nContent-Length: 1\r\n\r\n";

fn connect(addr: SocketAddr) -> TcpStream {
    assert!(addr.ip().is_loopback());
    let stream = TcpStream::connect_timeout(&addr, TIMEOUT).unwrap();
    prepare(&stream);
    stream
}

fn prepare(stream: &TcpStream) {
    stream.set_nodelay(true).unwrap();
    stream.set_read_timeout(Some(TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(TIMEOUT)).unwrap();
}

fn udp_socket() -> UdpSocket {
    let socket = UdpSocket::bind(LOCAL).unwrap();
    socket.set_read_timeout(Some(TIMEOUT)).unwrap();
    socket
}

fn read(stream: &mut TcpStream, count: usize) -> Vec<u8> {
    let mut data = vec![0; count];
    stream.read_exact(&mut data).unwrap();
    data
}

struct Server {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl Server {
    fn start(mut handle: impl FnMut(&mut TcpStream) + Send + 'static) -> Self {
        let socket = TcpListener::bind(LOCAL).unwrap();
        let addr = socket.local_addr().unwrap();
        let stop = Arc::new(AtomicBool::new(false));
        let done = stop.clone();
        let worker = thread::spawn(move || {
            for stream in socket.incoming() {
                if done.load(SeqCst) {
                    break;
                }
                let mut stream = stream.unwrap();
                prepare(&stream);
                handle(&mut stream);
            }
        });
        Self {
            addr,
            stop,
            worker: Some(worker),
        }
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop.store(true, SeqCst);
        let _ = TcpStream::connect_timeout(&self.addr, TIMEOUT);
        let result = self.worker.take().unwrap().join();
        if !thread::panicking() {
            result.unwrap();
        }
    }
}

#[derive(Default)]
struct Counts([AtomicUsize; 3]);

impl Counts {
    fn hit(&self, c: Category) {
        self.0[match c {
            Tcp => 0,
            Udp => 1,
            Dns => 2,
        }]
        .fetch_add(1, SeqCst);
    }
    fn read(&self) -> [usize; 3] {
        self.0.each_ref().map(|n| n.load(SeqCst))
    }
}

fn frame(stream: &mut TcpStream) -> Vec<u8> {
    let mut len = [0; 2];
    stream.read_exact(&mut len).unwrap();
    let n = usize::from(u16::from_be_bytes(len));
    assert!((12..=512).contains(&n));
    read(stream, n)
}

fn write_frame(stream: &mut TcpStream, bytes: &[u8]) {
    stream
        .write_all(&(bytes.len() as u16).to_be_bytes())
        .unwrap();
    stream.write_all(bytes).unwrap();
}

// Independent counters on the receiving side, before returning a path marker.
struct Site {
    web: Server,
    resolver: Server,
    tag: u8,
    hits: Arc<Counts>,
    deny: Arc<AtomicBool>,
}

impl Site {
    fn new(tag: u8) -> Arc<Self> {
        let hits = Arc::new(Counts::default());
        let deny = Arc::new(AtomicBool::new(false));
        let requests = hits.clone();
        let refused = deny.clone();
        let web = Server::start(move |s| {
            assert_eq!(read(s, GET.len()), GET);
            requests.hit(Tcp);
            s.write_all(if refused.load(SeqCst) { DENIED } else { OK })
                .unwrap();
            s.write_all(&[tag]).unwrap();
        });
        let queries = hits.clone();
        let resolver = Server::start(move |s| {
            let mut answer = frame(s);
            let end = answer.len();
            assert!(answer[..end - 4].ends_with(b"\x04test\x00"));
            let address = match &answer[end - 4..] {
                [0, 1, 0, 1] => vec![192, 0, 2, tag],
                [0, 28, 0, 1] => std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 0, 0, 0, 0, tag.into())
                    .octets()
                    .to_vec(),
                _ => panic!("unexpected fixture question"),
            };
            queries.hit(Dns);
            answer[2..4].copy_from_slice(&[0x81, 0x80]);
            answer[7] = 1;
            answer.extend([0xc0, 12]);
            answer.extend_from_within(end - 4..end);
            answer.extend([0, 0, 0, 30, 0, address.len() as u8]);
            answer.extend(address);
            write_frame(s, &answer);
        });
        Arc::new(Self {
            web,
            resolver,
            tag,
            hits,
            deny,
        })
    }

    fn echo(&self, data: &[u8]) -> Vec<u8> {
        let sender = udp_socket();
        let peer = udp_socket();
        sender.connect(peer.local_addr().unwrap()).unwrap();
        sender.send(data).unwrap();
        let mut buf = [0; 64];
        let (n, from) = peer.recv_from(&mut buf).unwrap();
        assert_eq!(from, sender.local_addr().unwrap());
        self.hits.hit(Udp);
        buf[n] = self.tag;
        peer.send_to(&buf[..=n], from).unwrap();
        let n = sender.recv(&mut buf).unwrap();
        buf[..n].to_vec()
    }

    fn resolve(&self, packet: &[u8]) -> Vec<u8> {
        let mut stream = connect(self.resolver.addr);
        write_frame(&mut stream, packet);
        frame(&mut stream)
    }
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Fault {
    #[default]
    None,
    Login,
    Disconnect,
    Reject(Category),
}

struct Path {
    server: Server,
    site: Arc<Site>,
    attempts: Arc<Counts>,
    fault: Arc<Mutex<Fault>>,
    kind: Kind,
}

impl Path {
    fn new(tag: u8, kind: Kind, login: bool) -> Self {
        let site = Site::new(tag);
        let attempts = Arc::new(Counts::default());
        let fault = Arc::new(Mutex::new(Fault::None));
        let dest = site.clone();
        let requests = attempts.clone();
        let mode = fault.clone();
        let server = Server::start(move |s| {
            let fault = *mode.lock().unwrap();
            if fault == Fault::Disconnect {
                return;
            }
            let category = match kind {
                Kind::Http => {
                    let mut header = Vec::new();
                    while !header.ends_with(b"\r\n\r\n") && header.len() < 256 {
                        header.extend(read(s, 1));
                    }
                    let port = if header.starts_with(b"CONNECT 192.0.2.1:53 ") {
                        53
                    } else {
                        80
                    };
                    let start =
                        format!("CONNECT 192.0.2.1:{port} HTTP/1.1\r\nHost: 192.0.2.1:{port}\r\n");
                    let end = header.strip_prefix(start.as_bytes()).unwrap();
                    if login && (end == b"\r\n" || fault == Fault::Login) {
                        s.write_all(b"HTTP/1.1 407 Login\r\nProxy-Authenticate: Basic realm=\"test\"\r\n\r\n").unwrap();
                        return;
                    }
                    if login {
                        assert!(end == b"Proxy-Authorization: Basic dGVzdDpwYXNz\r\n\r\n");
                    } else {
                        assert!(end == b"\r\n");
                    }
                    if port == 53 { Dns } else { Tcp }
                }
                Kind::Socks5 => {
                    let method = if login { 2 } else { 0 };
                    assert_eq!(read(s, 3), [5, 1, method]);
                    s.write_all(&[5, method]).unwrap();
                    if login {
                        assert!(read(s, 11) == b"\x01\x04test\x04pass");
                        s.write_all(&[1, u8::from(fault == Fault::Login)]).unwrap();
                        if fault == Fault::Login {
                            return;
                        }
                    }
                    match read(s, 10).as_slice() {
                        [5, 3, 0, 1, 0, 0, 0, 0, 0, 0] => Udp,
                        [5, 1, 0, 1, 192, 0, 2, 1, 0, 53] => Dns,
                        [5, 1, 0, 1, 192, 0, 2, 1, 0, 80] => Tcp,
                        _ => panic!("unexpected test address"),
                    }
                }
            };
            requests.hit(category);
            if fault == Fault::Reject(category) {
                match kind {
                    Kind::Http => s.write_all(b"HTTP/1.1 501 Unsupported\r\n\r\n").unwrap(),
                    Kind::Socks5 => s.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap(),
                }
                return;
            }
            if category == Udp {
                let relay = udp_socket();
                let [hi, lo] = relay.local_addr().unwrap().port().to_be_bytes();
                s.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, hi, lo]).unwrap();
                let mut data = [0; 64];
                let (n, sender) = relay.recv_from(&mut data).unwrap();
                assert_eq!(&data[..10], &[0, 0, 0, 1, 192, 0, 2, 1, 4, 210]);
                let mut reply = data[..10].to_vec();
                reply.extend(dest.echo(&data[10..n]));
                relay.send_to(&reply, sender).unwrap();
                return;
            }
            match kind {
                Kind::Http => s.write_all(b"HTTP/1.1 200 OK\r\n\r\n").unwrap(),
                Kind::Socks5 => s.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 1]).unwrap(),
            }
            if category == Dns {
                let packet = frame(s);
                write_frame(s, &dest.resolve(&packet));
            } else {
                let mut web = connect(dest.web.addr);
                web.write_all(&read(s, GET.len())).unwrap();
                std::io::copy(&mut web, s).unwrap();
            }
        });
        Self {
            server,
            site,
            attempts,
            fault,
            kind,
        }
    }
}

struct Lab {
    original: Arc<Site>,
    config: Config,
    apps: [Process; 3],
}

impl Lab {
    fn new(a: &Path, b: &Path, login: bool) -> Self {
        let mut config = Config::default();
        let apps = std::array::from_fn(|i| {
            let file = std::env::current_exe()
                .unwrap()
                .with_file_name(["A", "B", "C"][i]);
            let app = Application::from_path(&file).unwrap();
            let process = Process::new(instance(i as u32 + 1), app.app_key.clone(), Parent::Root);
            if let Some(path) = [a, b].get(i) {
                let id = path.site.tag.to_string();
                config
                    .put_proxy(Proxy {
                        id: id.clone(),
                        name: id.clone(),
                        kind: path.kind,
                        host: "127.0.0.1".into(),
                        port: path.server.addr.port(),
                        auth: if login {
                            Auth::Password {
                                username: "test".into(),
                            }
                        } else {
                            Auth::None
                        },
                    })
                    .unwrap();
                config
                    .put_rule(Rule {
                        id: i.to_string(),
                        app,
                        proxy_id: id,
                        on_failure: if i == 0 {
                            Policy::Block
                        } else {
                            Policy::Restore
                        },
                        selected: true,
                    })
                    .unwrap();
            }
            process
        });
        Self {
            original: Site::new(10),
            config,
            apps,
        }
    }

    fn exchange(&self, app: usize, category: Category, label: &str) -> Option<u8> {
        self.exchange_for(&self.apps[app], category, label)
    }

    fn exchange_for(&self, process: &Process, category: Category, label: &str) -> Option<u8> {
        let routes = Routes::confirmed(&self.config, &instance(9), 1).unwrap();
        let port = match category {
            Tcp => 80,
            Udp => 1234,
            Dns => 53,
        };
        let target = Endpoint::host("192.0.2.1", port).unwrap();
        let flow = routes.select(process, category, &target).unwrap();
        let secret = flow.source().and_then(|(id, _)| {
            let rule = self.config.rules.iter().find(|r| r.id == id).unwrap();
            let proxy = self
                .config
                .proxies
                .iter()
                .find(|p| p.id == rule.proxy_id)
                .unwrap();
            (proxy.auth != Auth::None).then(|| BoundPassword::new(proxy, "pass"))
        });
        let dial = |p: &Proxy| Ok(connect((std::net::Ipv4Addr::LOCALHOST, p.port).into()));
        let tag = match category {
            Tcp => {
                let channel = flow
                    .tcp(dial, secret, || Ok(connect(self.original.web.addr)))
                    .unwrap();
                fn request(mut stream: impl Read + Write) -> Vec<u8> {
                    stream.write_all(GET).unwrap();
                    let mut response = Vec::new();
                    stream.read_to_end(&mut response).unwrap();
                    response
                }
                let mut response = match channel {
                    Channel::Blocked(_) => return None,
                    Channel::Original(s) | Channel::Restored(s, _) => request(s),
                    Channel::Proxied(s) => request(s),
                };
                let tag = response.pop().unwrap();
                assert_eq!(response, if label == "denied" { DENIED } else { OK });
                tag
            }
            Udp => {
                let bytes = label.as_bytes();
                let mut result = match flow
                    .udp(dial, secret, || Ok(self.original.echo(bytes)))
                    .unwrap()
                {
                    Channel::Blocked(_) => return None,
                    Channel::Original(v) | Channel::Restored(v, _) => v,
                    Channel::Proxied(s) => {
                        s.send(bytes).unwrap();
                        s.receive(TIMEOUT).unwrap()
                    }
                };
                let tag = result.pop().unwrap();
                assert_eq!(result, bytes);
                tag
            }
            Dns => {
                let mut q = DNS_REQUEST[..12].to_vec();
                q.push(label.len() as u8);
                q.extend(label.as_bytes());
                q.extend(&DNS_REQUEST[17..]);
                let response = match flow
                    .query(&q, dial, secret, || Ok(self.original.resolve(&q)))
                    .unwrap()
                {
                    Channel::Blocked(_) => return None,
                    Channel::Original(v) | Channel::Restored(v, _) => v,
                    Channel::Proxied(a) => a.packet().to_vec(),
                };
                assert_eq!(&response[12..q.len()], &q[12..]);
                *response.last().unwrap()
            }
        };
        Some(tag)
    }
}

#[test]
fn independent_http_socks_and_original_paths() {
    for login in [false, true] {
        let http = Path::new(11, Kind::Http, login);
        let socks = Path::new(12, Kind::Socks5, login);
        let lab = Lab::new(&http, &socks, login);
        for round in 0..20 {
            let gate = std::sync::Barrier::new(3);
            thread::scope(|scope| {
                for app in 0..3 {
                    let name = if round < 10 {
                        format!("same-{round}")
                    } else {
                        format!("app-{app}-{round}")
                    };
                    let (lab, gate) = (&lab, &gate);
                    scope.spawn(move || {
                        let expected = Some([11, 12, 10][app]);
                        gate.wait();
                        assert_eq!(lab.exchange(app, Dns, &name), expected);
                        assert_eq!(lab.exchange(app, Tcp, "ok"), expected);
                    });
                }
            });
        }
        for _ in 0..10 {
            assert_eq!(lab.exchange(0, Udp, "blocked"), None);
            assert_eq!(lab.exchange(1, Udp, "relayed"), Some(12));
        }
        assert_eq!(http.attempts.read(), [20, 0, 20]);
        assert_eq!(socks.attempts.read(), [20, 10, 20]);
        assert_eq!(http.site.hits.read(), http.attempts.read());
        assert_eq!(socks.site.hits.read(), socks.attempts.read());
        assert_eq!(lab.original.hits.read(), [20, 0, 20]);
        let mut lab = lab;
        lab.config.rules[0].on_failure = Policy::Restore;
        for _ in 0..10 {
            assert_eq!(lab.exchange(0, Udp, "restored"), Some(10));
        }
        assert_eq!(lab.original.hits.read(), [20, 10, 20]);
        assert_eq!(http.attempts.read(), [20, 0, 20]);
    }
}

#[test]
fn shared_proxy_faults_never_replay_or_change_unrelated_paths() {
    let path = Path::new(13, Kind::Socks5, true);
    let lab = Lab::new(&path, &path, true);
    for category in [Tcp, Udp, Dns] {
        *path.fault.lock().unwrap() = Fault::Reject(category);
        for _ in 0..10 {
            assert_eq!(lab.exchange(0, category, "block"), None);
            assert_eq!(lab.exchange(1, category, "restore"), Some(10));
            assert_eq!(lab.exchange(2, category, "unmatched"), Some(10));
            for other in [Tcp, Udp, Dns] {
                if other != category {
                    assert_eq!(lab.exchange(0, other, "other"), Some(13));
                }
            }
        }
    }
    assert_eq!(path.attempts.read(), [40; 3]);
    assert_eq!(path.site.hits.read(), [20; 3]);
    assert_eq!(lab.original.hits.read(), [20; 3]);

    for fault in [Fault::Login, Fault::Disconnect] {
        for _ in 0..5 {
            *path.fault.lock().unwrap() = fault;
            assert_eq!(lab.exchange(0, Tcp, "block"), None);
            assert_eq!(lab.exchange(1, Tcp, "restore"), Some(10));
            *path.fault.lock().unwrap() = Fault::None;
            assert_eq!(lab.exchange(0, Tcp, "recover"), Some(13));
            assert_eq!(lab.exchange(1, Tcp, "recover"), Some(13));
        }
    }
    path.site.deny.store(true, SeqCst);
    assert_eq!(lab.exchange(1, Tcp, "denied"), Some(13));
    assert_eq!(path.attempts.read(), [61, 40, 40]);
    assert_eq!(path.site.hits.read(), [41, 20, 20]);
    assert_eq!(lab.original.hits.read(), [30, 20, 20]);
}
