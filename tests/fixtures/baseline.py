"""Loopback-only calibration of the independent application/child test processes."""
import argparse
import collections
import concurrent.futures
import os
from pathlib import Path
import shutil
import socket
import subprocess
import tempfile

APPLICATIONS = ("A", "B", "C", "D", "E")
EXPECTED = {"A", "B", "C", "A/D", "A/D/E", "D"}
SUFFIX = ".exe" if os.name == "nt" else ""


def receive(sock, tcp):
    records = []
    sock.settimeout(10)
    for _ in EXPECTED:
        if tcp:
            conn, peer = sock.accept()
            with conn:
                conn.settimeout(3)
                with conn.makefile("rb") as stream:
                    packet = stream.readline(128)
                conn.sendall(packet)
        else:
            packet, peer = sock.recvfrom(128)
            sock.sendto(packet, peer)
        if peer[0] != sock.getsockname()[0]:
            raise AssertionError("Unexpected peer")
        records.append(packet.decode("ascii").strip())
    return collections.Counter(records)


def run(directory, family, host):
    with socket.socket(family, socket.SOCK_STREAM) as tcp, socket.socket(family, socket.SOCK_DGRAM) as udp:
        tcp.bind((host, 0))
        tcp.listen()
        udp.bind((host, 0))
        ports = [str(tcp.getsockname()[1]), str(udp.getsockname()[1])]
        with concurrent.futures.ThreadPoolExecutor(max_workers=6) as pool:
            observed = [pool.submit(receive, tcp, True), pool.submit(receive, udp, False)]
            actors = [
                pool.submit(subprocess.run, [directory / (name + SUFFIX), host, *ports, name],
                            check=True, timeout=15)
                for name in ("A", "B", "C", "D")
            ]
            for job in actors:
                job.result()
            for result in observed:
                if result.result() != collections.Counter(EXPECTED):
                    raise AssertionError("Missing or duplicate actor")
    print(f"{host}  TCP 6/6  UDP 6/6  A, B, C, A/D, A/D/E, D")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--actor", type=Path)
    options = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="app-proxy-fixture-") as folder:
        directory = Path(folder)
        binary = directory / ("A" + SUFFIX)
        if options.actor:
            shutil.copyfile(options.actor, binary)
            binary.chmod(0o700)
        else:
            subprocess.run(["rustc", "--edition=2024", "-Dwarnings", Path(__file__).with_name("actor.rs"),
                            "-o", binary], check=True)
        for name in APPLICATIONS[1:]:
            shutil.copy2(binary, directory / (name + SUFFIX))
        run(directory, socket.AF_INET, "127.0.0.1")
        run(directory, socket.AF_INET6, "::1")
