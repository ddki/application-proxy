//! A, B, C and independent D run from separate executable paths.
//! A launches the same D as a child, which in turn launches E.
use std::{
    env,
    io::{Read, Write},
    net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket},
    process::Command,
    time::Duration,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = env::args().skip(1).collect();
    if let [mode, name] = args.as_slice()
        && mode == "--resolve"
        && name.ends_with(".proxy.test")
    {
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
