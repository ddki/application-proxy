//! A temporary SOCKS5 endpoint for a single credentialed launch on Windows.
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
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::TcpListener,
    process::Child,
    sync::{Arc, Mutex},
    thread,
};

pub(super) struct Bridge {
    listener: TcpListener,
    pub local: Proxy,
    login: Arc<(Proxy, Password)>,
    handle: Serving,
}

pub(super) struct Serving {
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
        let _ = self.inspector.kill();
        let _ = self.inspector.wait();
    }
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
                inspector,
                transfers: Arc::new(Mutex::new(Some(Transfers::default()))),
            },
        })
    }

    // Dropping the handle stops accepting requests when the root process exits.
    pub fn serve(mut self, root: u32) -> Serving {
        let mut input = self.handle.inspector.stdin.take().unwrap();
        let mut output = BufReader::new(self.handle.inspector.stdout.take().unwrap());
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
                let mut answer = String::new();
                if writeln!(input, "{root} {} {}", peer.port(), self.local.port).is_err()
                    || !matches!(output.read_line(&mut answer),Ok(n) if n>0)
                {
                    break;
                }
                if answer.trim() != "1" || !transfers.lock().is_ok_and(|active| active.is_some()) {
                    continue;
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
