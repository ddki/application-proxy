//! A, B, C and independent D run from separate executable paths.
//! A launches the same D as a child, which in turn launches E.
use std::{
    env,
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket},
    process::Command,
    time::Duration,
};

// Exercise a resolver client with existing and concurrently opened channels.
// Only the paired, isolated Linux experiment uses these fixed test names.
#[cfg(target_os = "linux")]
fn held_lookup(
    socket: &mut std::os::unix::net::UnixStream,
    phase: &str,
) -> std::io::Result<Vec<u8>> {
    use std::io::{BufRead, BufReader};
    socket.set_read_timeout(Some(Duration::from_secs(4)))?;
    let mut request = format!(
        r#"{{"method":"io.systemd.Resolve.ResolveHostname","parameters":{{"name":"held-{phase}.proxy.test","flags":0}}}}"#
    ).into_bytes();
    request.push(0);
    socket.write_all(&request)?;
    let mut frame = Vec::new();
    BufReader::new(socket.take(4096)).read_until(0, &mut frame)?;
    if frame.last() != Some(&0) {
        return Err(std::io::ErrorKind::UnexpectedEof.into());
    }
    Ok(frame)
}

// A and B wait for explicit generation changes on their own control pipes.
// D receives only A's already connected socket, with no new connect call.
#[cfg(target_os = "linux")]
fn persistent_lookup(mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    use std::os::fd::{AsFd, OwnedFd};
    use std::os::unix::net::UnixStream;
    if env::var("AP_NSS_FIXTURE").as_deref() != Ok("paired")
        || !std::path::Path::new("/run/.containerenv").is_file()
    {
        return Err("private NSS fixture required".into());
    }
    if mode == "--shared-resolve" {
        let mut socket = UnixStream::from(std::io::stdin().as_fd().try_clone_to_owned()?);
        // Report the actual sender while it is still waiting for a response.
        std::io::stdout().write_all(&std::process::id().to_ne_bytes())?;
        std::io::stdout().flush()?;
        return match held_lookup(&mut socket, "shared") {
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => Ok(()),
            _ => Err("unapproved writer was not disconnected".into()),
        };
    }
    std::io::stdout().write_all(b"x")?;
    std::io::stdout().flush()?;
    let mut socket: Option<UnixStream> = None;
    for phase in ["reuse", "reuse", "disabled"] {
        let mut signal = [0];
        std::io::stdin().read_exact(&mut signal)?;
        if signal == [b'd'] && phase == "disabled" {
            let result = Command::new(env::current_exe()?.with_file_name("D"))
                .arg("--shared-resolve")
                .stdin(OwnedFd::from(socket.unwrap()))
                .status()?;
            if !result.success() {
                return Err("shared socket test failed".into());
            }
            return Ok(());
        }
        assert_eq!(signal, [b'q']);
        if socket.is_none() {
            socket = Some(UnixStream::connect(
                "/run/systemd/resolve/io.systemd.Resolve",
            )?);
        }
        let reply = held_lookup(socket.as_mut().unwrap(), phase)?;
        std::io::stdout().write_all(&reply)?;
        std::io::stdout().flush()?;
    }
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    #[cfg(target_os = "linux")]
    if let [mode] = args.as_slice()
        && matches!(mode.as_str(), "--persistent-resolve" | "--shared-resolve")
    {
        return persistent_lookup(mode);
    }
    if let [mode, name, helper, rest @ ..] = args.as_slice()
        && matches!(mode.as_str(), "--resolve" | "--wait-resolve")
        && name.ends_with(".proxy.test")
        && matches!(helper.as_str(), "D" | "E")
        && (rest.is_empty() || (helper == "D" && rest == ["E"]))
    {
        let file =
            env::current_exe()?.with_file_name(format!("{helper}{}", env::consts::EXE_SUFFIX));
        if !Command::new(file)
            .args([mode, name])
            .args(rest)
            .status()?
            .success()
        {
            return Err("helper lookup failed".into());
        }
        return Ok(());
    }
    if let [mode, name] = args.as_slice()
        && matches!(mode.as_str(), "--resolve" | "--wait-resolve")
        && name.ends_with(".proxy.test")
    {
        if mode == "--wait-resolve" {
            #[cfg(target_os = "linux")]
            let held = if env::var("AP_NSS_HELD").as_deref() == Ok("1")
                && env::var("AP_NSS_FIXTURE").as_deref() == Ok("paired")
                && std::path::Path::new("/run/.containerenv").is_file()
            {
                let mut socket = std::os::unix::net::UnixStream::connect(
                    "/run/systemd/resolve/io.systemd.Resolve",
                )?;
                let before = held_lookup(&mut socket, "before")?;
                Some((socket, before))
            } else {
                None
            };
            // Only the leaf reports readiness. Parents wait and keep the chain live.
            std::io::stdout().write_all(&std::process::id().to_ne_bytes())?;
            std::io::stdout().flush()?;
            let mut signal = [0];
            std::io::stdin().read_exact(&mut signal)?;
            #[cfg(target_os = "linux")]
            if let Some((mut socket, before)) = held {
                // Keep the same application alive through both failed attempts.
                // The test actor alone closes its own service connections.
                if signal != [b'b'] {
                    return Err("existing channel was not rejected".into());
                }
                let denied = held_lookup(&mut socket, "denied")?;
                drop(socket);
                let next = |expected| -> std::io::Result<()> {
                    std::io::stdout().write_all(b"x")?;
                    std::io::stdout().flush()?;
                    let mut action = [0];
                    std::io::stdin().read_exact(&mut action)?;
                    assert_eq!(action, [expected]);
                    Ok(())
                };
                next(b'p')?;
                let mut socket = std::os::unix::net::UnixStream::connect(
                    "/run/systemd/resolve/io.systemd.Resolve",
                )?;
                let race = held_lookup(&mut socket, "race")?;
                next(b'r')?;
                let rollback = held_lookup(&mut socket, "rollback")?;
                drop(socket);
                std::io::stdout().write_all(b"x")?;
                std::io::stdout().flush()?;
                std::io::stdin().read_exact(&mut signal)?;
                for frame in [before, denied, race, rollback] {
                    std::io::stdout().write_all(&frame)?;
                }
            }
            if signal != [1] {
                return Err("missing lookup barrier".into());
            }
        }
        for address in (name.as_str(), 0).to_socket_addrs()? {
            println!("{}", address.ip());
        }
        return Ok(());
    }
    let [host, tcp, udp, chain] = args.as_slice() else {
        return Err("expected a loopback address, two ports and the actor chain".into());
    };
    let host: IpAddr = host.parse()?;
    if !host.is_loopback() {
        return Err("loopback only".into());
    }
    let deadline = Duration::from_secs(4);
    let message = format!("{chain}\n");
    let mut reply = [0; 128];
    let mut stream = TcpStream::connect_timeout(&SocketAddr::new(host, tcp.parse()?), deadline)?;
    stream.set_read_timeout(Some(deadline))?;
    stream.write_all(message.as_bytes())?;
    stream.read_exact(&mut reply[..message.len()])?;
    assert_eq!(&reply[..message.len()], message.as_bytes());

    let datagram = UdpSocket::bind((host, 0))?;
    datagram.set_read_timeout(Some(deadline))?;
    let peer = SocketAddr::new(host, udp.parse()?);
    if chain == "B" || chain == "D" {
        datagram.connect(peer)?;
        datagram.send(message.as_bytes())?;
    } else {
        datagram.send_to(message.as_bytes(), peer)?;
    }
    let (len, from) = datagram.recv_from(&mut reply)?;
    assert_eq!(from, peer);
    assert_eq!(&reply[..len], message.as_bytes());

    let child = match chain.as_str() {
        "A" => "D",
        "A/D" => "E",
        _ => return Ok(()),
    };
    let child_path =
        env::current_exe()?.with_file_name(format!("{child}{}", env::consts::EXE_SUFFIX));
    let status = Command::new(child_path)
        .args(&args[..3])
        .arg(format!("{chain}/{child}"))
        .status()?;
    if !status.success() {
        return Err("child failed".into());
    }
    Ok(())
}
