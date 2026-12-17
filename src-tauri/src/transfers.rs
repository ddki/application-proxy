//! A rule can disappear while its connections are still carrying data.
//! Own local relay sockets and proxy tunnels. Original upstream paths stay with the caller.
use crate::storage::Problem;
use std::{
    collections::HashMap,
    io::{self, Read, Write},
    net::{Shutdown, TcpStream, UdpSocket},
    sync::{Arc, Mutex},
};
use uuid::Uuid;

struct Sockets {
    app: String,
    control: TcpStream,
    udp: Option<UdpSocket>,
}

struct Transfer {
    sockets: Arc<Sockets>,
    revoked: bool,
}

#[derive(Default, Clone)]
pub(crate) struct Transfers(Arc<Mutex<HashMap<Uuid, Transfer>>>);

impl Transfers {
    pub fn register(&self, app: &str, control: TcpStream, udp: Option<UdpSocket>) -> Tunnel {
        let id = Uuid::new_v4();
        let sockets = Sockets {
            app: app.to_owned(),
            control,
            udp,
        };
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(
            id,
            Transfer {
                sockets: Arc::new(sockets),
                revoked: false,
            },
        );
        Tunnel {
            id,
            transfers: self.clone(),
        }
    }

    pub fn affected(&self) -> Vec<String> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|entry| entry.sockets.app.clone())
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }

    pub fn close_all(&self) -> Result<(), Problem> {
        self.revoke(|sockets| {
            let closed = |result: io::Result<()>| {
                result.is_ok() || result.is_err_and(|e| e.kind() == io::ErrorKind::NotConnected)
            };
            let tcp = closed(sockets.control.shutdown(Shutdown::Both));
            let udp = sockets.udp.as_ref().is_none_or(|socket| {
                closed(socket2::SockRef::from(socket).shutdown(Shutdown::Both))
            });
            tcp && udp
        })
    }

    fn revoke(&self, mut shutdown: impl FnMut(&Sockets) -> bool) -> Result<(), Problem> {
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        entries.retain(|_, entry| {
            // Deny new reads and writes immediately. Keep the handle for
            // cleanup retry until shutdown succeeds or its tunnel drops.
            entry.revoked = true;
            !shutdown(&entry.sockets)
        });
        if entries.is_empty() {
            Ok(())
        } else {
            Err(Problem::ReleaseFailed)
        }
    }
}

#[test]
fn failed_shutdown_retains_only_revoked_handles_for_retry() {
    let transfers = Transfers::default();
    let (local, mut remote) = crate::forward_tests::pair();
    let mut one = transfers.register("one", local, None);
    let (other, _peer) = crate::forward_tests::pair();
    let mut two = transfers.register("two", other, None);
    assert!(matches!(
        transfers.revoke(|s| s.app != "one"),
        Err(Problem::ReleaseFailed)
    ));
    assert_eq!(transfers.affected(), ["one"]);
    assert!(one.write_all(b"x").is_err());
    assert!(two.write_all(b"x").is_err());
    transfers.close_all().unwrap();
    assert!(transfers.is_empty());
    assert_eq!(remote.read(&mut [0]).unwrap(), 0);
}

/// Both ends stay registered until both directions finish or the owner
/// forces shutdown. Only a negotiated, matched connection creates this pair.
pub struct TcpRelay {
    pub(crate) client: Tunnel,
    pub(crate) upstream: Tunnel,
}

struct Direction {
    buffer: [u8; 16384],
    len: usize,
    sent: usize,
    eof: bool,
}

impl Direction {
    fn new() -> Self {
        Self {
            buffer: [0; 16384],
            len: 0,
            sent: 0,
            eof: false,
        }
    }

    // One nonblocking step per direction so a slow reader cannot stall replies.
    fn step(&mut self, from: &mut Tunnel, to: &mut Tunnel) -> io::Result<bool> {
        if self.eof {
            return Ok(false);
        }
        if self.sent == self.len {
            self.len = from.read(&mut self.buffer)?;
            self.sent = 0;
            if self.len == 0 {
                self.eof = true;
                to.sockets()?.control.shutdown(Shutdown::Write)?;
                return Ok(true);
            }
        }
        let written = to.write(&self.buffer[self.sent..self.len])?;
        if written == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.sent += written;
        Ok(true)
    }
}

impl TcpRelay {
    /// Run outside the session lock. A half-close still allows the final reply.
    pub fn run(mut self) -> io::Result<()> {
        // On Windows shutdown alone may leave a blocking read outstanding.
        // Each nonblocking read/write checks that the tunnel is still live.
        self.client.sockets()?.control.set_nonblocking(true)?;
        self.upstream.sockets()?.control.set_nonblocking(true)?;
        let mut outgoing = Direction::new();
        let mut incoming = Direction::new();
        let mut wait_ms = 1;
        while !(outgoing.eof && incoming.eof) {
            let progress = |result: io::Result<bool>| match result {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    Ok(false)
                }
                other => other,
            };
            let sent = progress(outgoing.step(&mut self.client, &mut self.upstream))?;
            let received = progress(incoming.step(&mut self.upstream, &mut self.client))?;
            if sent || received {
                wait_ms = 1;
            } else {
                std::thread::sleep(std::time::Duration::from_millis(wait_ms));
                wait_ms = (wait_ms * 2).min(8);
            }
        }
        Ok(())
    }
}

/// The caller cannot detach an untracked copy of a forwarded socket.
pub struct Tunnel {
    id: Uuid,
    transfers: Transfers,
}

impl Tunnel {
    fn sockets(&self) -> io::Result<Arc<Sockets>> {
        self.transfers
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(&self.id)
            .filter(|entry| !entry.revoked)
            .map(|entry| entry.sockets.clone())
            .ok_or(io::ErrorKind::NotConnected.into())
    }

    pub(crate) fn datagram<T>(&self, f: impl FnOnce(&UdpSocket) -> io::Result<T>) -> io::Result<T> {
        let sockets = self.sockets()?;
        f(sockets.udp.as_ref().ok_or(io::ErrorKind::NotConnected)?)
    }
}

impl Read for Tunnel {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        (&self.sockets()?.control).read(buf)
    }
}

impl Write for Tunnel {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        (&self.sockets()?.control).write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        (&self.sockets()?.control).flush()
    }
}

impl Drop for Tunnel {
    fn drop(&mut self) {
        self.transfers
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}
