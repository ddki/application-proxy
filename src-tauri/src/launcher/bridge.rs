//! A temporary SOCKS5 endpoint for a single credentialed launch.
//! Check each client against the running process tree before touching the upstream.
use super::*;
use crate::{
    transfers::{TcpRelay, Transfers},
    vault::Password,
};
use proxy_core::{
    failure::Failure,
    upstream::{Credentials, http_tunnel, read_socks_connect, socks_connect_with_auth},
};
#[cfg(target_os = "linux")]
use std::collections::HashMap;
use std::{
    io::{self, Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
    thread,
};
#[cfg(windows)]
use std::{
    io::{BufRead, BufReader},
    process::Child,
};

pub(super) struct Bridge {
    listener: TcpListener,
    pub local: Proxy,
    login: Arc<(Proxy, Password)>,
    handle: Serving,
}

pub(super) struct Serving {
    #[cfg(windows)]
    inspector: Child,
    transfers: Arc<Mutex<Option<Transfers>>>,
}

impl Drop for Serving {
    fn drop(&mut self) {
        // Interrupt a pending ownership lookup and revoke even late handshakes.
        if let Some(pool) = self
            .transfers
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = pool.close_all();
        }
        #[cfg(windows)]
        {
            let _ = self.inspector.kill();
            let _ = self.inspector.wait();
        }
    }
}

#[cfg(windows)]
struct PipeOwner {
    input: std::process::ChildStdin,
    output: BufReader<std::process::ChildStdout>,
}

#[cfg(windows)]
impl PipeOwner {
    fn owns(&mut self, root: u32, client: u16, server: u16) -> Result<bool, ()> {
        let mut answer = String::new();
        if writeln!(self.input, "{root} {client} {server}").is_err()
            || !matches!(self.output.read_line(&mut answer), Ok(n) if n > 0)
        {
            return Err(());
        }
        Ok(answer.trim() == "1")
    }
}

#[cfg(target_os = "linux")]
struct ProcOwner;

#[cfg(target_os = "linux")]
impl ProcOwner {
    // Only sockets owned by the launched process or its descendants may use the bridge.
    fn owns(&mut self, root: u32, client: u16, server: u16) -> Result<bool, ()> {
        if root == 0 {
            return Ok(false);
        }
        let Some(inode) = connection_inode(client, server) else {
            return Ok(false);
        };
        let mut parents = HashMap::new();
        let Ok(entries) = std::fs::read_dir("/proc") else {
            return Ok(false);
        };
        Ok(entries.flatten().any(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.parse::<u32>().ok())
                .is_some_and(|pid| {
                    descends_from(pid, root, &mut parents) && holds_socket(pid, &inode)
                })
        }))
    }
}

#[cfg(target_os = "linux")]
fn parent_of(pid: u32, cache: &mut HashMap<u32, Option<u32>>) -> Option<u32> {
    if let Some(parent) = cache.get(&pid) {
        return *parent;
    }
    // The command name may contain spaces and parentheses; fields resume after the last ')'.
    let parent = std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()
        .and_then(|line| {
            line.rsplit_once(')')?
                .1
                .split_whitespace()
                .nth(1)?
                .parse::<u32>()
                .ok()
        });
    cache.insert(pid, parent);
    parent
}

#[cfg(target_os = "linux")]
fn descends_from(pid: u32, root: u32, cache: &mut HashMap<u32, Option<u32>>) -> bool {
    let mut current = pid;
    for _ in 0..64 {
        if current == root {
            return true;
        }
        if current <= 1 {
            return false;
        }
        match parent_of(current, cache) {
            Some(parent) if parent != current => current = parent,
            _ => return false,
        }
    }
    false
}

#[cfg(target_os = "linux")]
fn endpoint(text: &str) -> Option<([u8; 4], u16)> {
    let (ip, port) = text.split_once(':')?;
    let ip = u32::from_str_radix(ip, 16).ok()?.to_le_bytes();
    let port = u16::from_str_radix(port, 16).ok()?;
    Some((ip, port))
}

#[cfg(target_os = "linux")]
fn connection_inode(client: u16, server: u16) -> Option<String> {
    let table = std::fs::read_to_string("/proc/net/tcp").ok()?;
    table.lines().skip(1).find_map(|line| {
        let columns: Vec<_> = line.split_whitespace().collect();
        if columns.len() < 10 || columns[3] != "01" {
            return None;
        }
        (endpoint(columns[1]) == Some(([127, 0, 0, 1], client))
            && endpoint(columns[2]) == Some(([127, 0, 0, 1], server)))
        .then(|| columns[9].to_owned())
    })
}

#[cfg(target_os = "linux")]
fn holds_socket(pid: u32, inode: &str) -> bool {
    let Ok(entries) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
        return false;
    };
    let needle = format!("socket:[{inode}]");
    entries.flatten().any(|entry| {
        std::fs::read_link(entry.path())
            .is_ok_and(|target| target.as_os_str() == std::ffi::OsStr::new(&needle))
    })
}

impl Bridge {
    pub fn bind(upstream: Proxy, password: Password) -> Result<Self, Problem> {
        let listener =
            TcpListener::bind("127.0.0.1:0").map_err(|_| Problem::ListenerUnavailable)?;
        listener
            .set_nonblocking(true)
            .map_err(|_| Problem::ListenerUnavailable)?;
        let local = Proxy {
            kind: Kind::Socks5,
            host: "127.0.0.1".into(),
            port: listener
                .local_addr()
                .map_err(|_| Problem::ListenerUnavailable)?
                .port(),
            auth: Auth::None,
            ..upstream.clone()
        };
        #[cfg(windows)]
        let inspector = crate::selection::powershell(include_str!("owner.ps1"))?
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| Problem::LoginUnsupported)?;
        Ok(Self {
            listener,
            local,
            login: Arc::new((upstream, password)),
            handle: Serving {
                #[cfg(windows)]
                inspector,
                transfers: Arc::new(Mutex::new(Some(Transfers::default()))),
            },
        })
    }

    // Dropping the handle stops accepting requests when the root process exits.
    #[cfg_attr(target_os = "linux", allow(unused_mut))]
    pub fn serve(mut self, root: u32) -> Serving {
        #[cfg(windows)]
        let mut checker = PipeOwner {
            input: self.handle.inspector.stdin.take().unwrap(),
            output: BufReader::new(self.handle.inspector.stdout.take().unwrap()),
        };
        #[cfg(target_os = "linux")]
        let mut checker = ProcOwner;
        let transfers = self.handle.transfers.clone();
        thread::spawn(move || {
            while transfers.lock().is_ok_and(|active| active.is_some()) {
                let (socket, peer) = match self.listener.accept() {
                    Ok(pair) => pair,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(15));
                        continue;
                    }
                    Err(_) => break,
                };
                // Windows inherits the listening socket's nonblocking mode.
                if socket.set_nonblocking(false).is_err() || Arc::strong_count(&self.login) > 64 {
                    continue;
                }
                match checker.owns(root, peer.port(), self.local.port) {
                    Ok(true) if transfers.lock().is_ok_and(|active| active.is_some()) => {}
                    Ok(_) => continue,
                    Err(()) => break,
                }
                let login = self.login.clone();
                let pool = transfers.clone();
                thread::spawn(move || {
                    let Ok(upstream) = connect(&socket, &login.0, &login.1) else {
                        return;
                    };
                    drop(login);
                    let relay = {
                        let Ok(active) = pool.lock() else {
                            return;
                        };
                        let Some(pool) = active.as_ref() else {
                            return;
                        };
                        TcpRelay {
                            client: pool.register("launch", socket, None),
                            upstream: pool.register("launch", upstream, None),
                        }
                    };
                    let _ = relay.run();
                });
            }
        });
        self.handle
    }
}

fn connect(
    mut client: &TcpStream,
    proxy: &Proxy,
    password: &Password,
) -> Result<TcpStream, Failure> {
    let timeout = Duration::from_secs(8);
    let setup = |s: &TcpStream| {
        s.set_read_timeout(Some(timeout))
            .and_then(|_| s.set_write_timeout(Some(timeout)))
            .map_err(|_| Failure::Connect)
    };
    setup(client)?;
    let mut hello = [0; 2];
    client
        .read_exact(&mut hello)
        .map_err(|_| Failure::Connect)?;
    let mut methods = vec![0; hello[1] as usize];
    client
        .read_exact(&mut methods)
        .map_err(|_| Failure::Connect)?;
    if hello[0] != 5 || !methods.contains(&0) {
        return Err(Failure::Unsupported);
    }
    client.write_all(&[5, 0]).map_err(|_| Failure::Connect)?;
    let target = read_socks_connect(&mut client)?;
    let Auth::Password { username } = &proxy.auth else {
        return Err(Failure::Login);
    };
    let login = Some(Credentials::new(username, password.expose()));
    let dial = || {
        let stream = (proxy.host.as_str(), proxy.port)
            .to_socket_addrs()
            .map_err(|_| Failure::Connect)?
            .take(3)
            .find_map(|addr| TcpStream::connect_timeout(&addr, timeout).ok())
            .ok_or(Failure::Connect)?;
        setup(&stream)?;
        Ok(stream)
    };
    let stream = match proxy.kind {
        Kind::Http => http_tunnel(dial, &target, login)?,
        Kind::Socks5 => {
            let mut stream = dial()?;
            socks_connect_with_auth(&mut stream, &target, login)?;
            stream
        }
    };
    client
        .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 0])
        .map_err(|_| Failure::Connect)?;
    Ok(stream)
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use std::net::TcpStream;

    #[test]
    fn proc_owner_matches_only_the_launch_tree() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = listener.local_addr().unwrap();
        let client = TcpStream::connect(server).unwrap();
        let (_accepted, _) = listener.accept().unwrap();
        let port = client.local_addr().unwrap().port();
        let mut owner = ProcOwner;
        let root = std::process::id();
        assert!(owner.owns(root, port, server.port()).unwrap());
        assert!(!owner.owns(0, port, server.port()).unwrap());
        assert!(
            !owner
                .owns(root.wrapping_add(100_000), port, server.port())
                .unwrap()
        );
        assert!(
            !owner
                .owns(root, port.wrapping_add(1), server.port())
                .unwrap()
        );
    }

    fn read_line(stream: &mut TcpStream) -> String {
        let mut line = Vec::new();
        let mut byte = [0; 1];
        loop {
            stream.read_exact(&mut byte).unwrap();
            line.push(byte[0]);
            if line.ends_with(b"\r\n") {
                return String::from_utf8(line).unwrap();
            }
        }
    }

    #[test]
    fn bridge_forwards_authenticated_socks5_for_the_launch_tree() {
        let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
        let upstream_addr = upstream.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut socket, _) = upstream.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut hello = [0; 2];
            socket.read_exact(&mut hello).unwrap();
            let mut methods = vec![0; hello[1] as usize];
            socket.read_exact(&mut methods).unwrap();
            assert_eq!(hello[0], 5);
            assert!(methods.contains(&2));
            socket.write_all(&[5, 2]).unwrap();
            let mut login = [0; 5];
            socket.read_exact(&mut login).unwrap();
            assert_eq!(login, [1, 1, b'u', 1, b'p']);
            socket.write_all(&[1, 0]).unwrap();
            let mut header = [0; 5];
            socket.read_exact(&mut header).unwrap();
            assert_eq!(header[..4], [5, 1, 0, 3]);
            let mut name = vec![0; header[4] as usize];
            socket.read_exact(&mut name).unwrap();
            let mut port = [0; 2];
            socket.read_exact(&mut port).unwrap();
            assert_eq!(name, b"bridge.test");
            assert_eq!(port, [0, 80]);
            socket
                .write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 80])
                .unwrap();
            assert!(read_line(&mut socket).starts_with("GET /proof "));
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nOK")
                .unwrap();
        });
        let proxy = Proxy {
            id: "fixture".into(),
            name: "Test".into(),
            kind: Kind::Socks5,
            host: "127.0.0.1".into(),
            port: upstream_addr.port(),
            auth: Auth::Password {
                username: "u".into(),
            },
        };
        let bridge = Bridge::bind(proxy, Password::new("p".into())).expect("bridge binds loopback");
        let port = bridge.local.port;
        let serving = bridge.serve(std::process::id());
        let mut client = TcpStream::connect(("127.0.0.1", port)).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        client.write_all(&[5, 1, 0]).unwrap();
        let mut answer = [0; 2];
        client.read_exact(&mut answer).unwrap();
        assert_eq!(answer, [5, 0]);
        client
            .write_all(&[
                5, 1, 0, 3, 11, b'b', b'r', b'i', b'd', b'g', b'e', b'.', b't', b'e', b's', b't',
                0, 80,
            ])
            .unwrap();
        let mut reply = [0; 10];
        client.read_exact(&mut reply).unwrap();
        assert_eq!(reply, [5, 0, 0, 1, 127, 0, 0, 1, 0, 0]);
        client
            .write_all(b"GET /proof HTTP/1.1\r\nHost: bridge.test\r\n\r\n")
            .unwrap();
        assert!(read_line(&mut client).starts_with("HTTP/1.1 200"));
        drop(serving);
        server.join().unwrap();
    }
}
