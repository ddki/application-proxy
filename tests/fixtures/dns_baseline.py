"""Measure the unmodified Linux resolver path inside an isolated Podman network."""
import concurrent.futures
import contextlib
from pathlib import Path
import shutil
import socket
import struct
import subprocess
import tempfile
import time


def question(packet):
    index = 12
    labels = []
    while packet[index]:
        size = packet[index]
        if size > 63:
            raise ValueError("Unexpected compressed question")
        labels.append(packet[index + 1:index + 1 + size])
        index += size + 1
    qtype, qclass = struct.unpack_from("!HH", packet, index + 1)
    if qtype not in (1, 28) or qclass != 1:
        raise ValueError("Unexpected query type")
    return b".".join(labels).decode("ascii"), qtype, packet[12:index + 5]


def reply(packet, qtype, query, ttl=0):
    data = socket.inet_pton(socket.AF_INET, "127.0.0.7") if qtype == 1 else socket.inet_pton(socket.AF_INET6, "::1")
    return (packet[:2] + struct.pack("!HHHHH", 0x8180, 1, 1, 0, 0) + query
            + struct.pack("!HHHIH", 0xC00C, qtype, 1, ttl, len(data)) + data)


def check_round(sock, pool, actors, names):
    jobs = [pool.submit(subprocess.run, [actor, "--resolve", name], check=True,
                        capture_output=True, timeout=6) for actor, name in zip(actors, names, strict=True)]
    observed = {1: set(), 28: set()}
    deadline = time.monotonic() + 5
    while not all(job.done() for job in jobs):
        if time.monotonic() > deadline:
            raise TimeoutError("System resolver did not complete")
        try:
            packet, peer = sock.recvfrom(2048)
        except TimeoutError:
            continue
        name, qtype, query = question(packet)
        if name not in names or peer[0] != "127.0.0.1":
            raise AssertionError("Unexpected DNS request")
        observed[qtype].add((peer, packet[:2], name))
        sock.sendto(reply(packet, qtype, query), peer)
    for job in jobs:
        if set(job.result().stdout.splitlines()) != {b"127.0.0.7", b"::1"}:
            raise AssertionError("Wrong baseline result")
    if any(len(queries) != 3 for queries in observed.values()):
        raise AssertionError("Missing or additional DNS queries")


if __name__ == "__main__":
    if not Path("/run/.containerenv").exists() or Path("/etc/resolv.conf").read_text().splitlines() != [
        "nameserver 127.0.0.1", "options timeout:1 attempts:1"
    ]:
        raise SystemExit("Use mise run test-linux with the isolated resolver fixture")
    with contextlib.ExitStack() as stack:
        root = Path(stack.enter_context(tempfile.TemporaryDirectory()))
        actors = [root / label for label in "ABC"]
        for actor in actors:
            shutil.copyfile("/work/actor", actor)
            actor.chmod(0o700)
        sock = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
        sock.bind(("127.0.0.1", 53))
        sock.settimeout(0.05)
        pool = stack.enter_context(concurrent.futures.ThreadPoolExecutor(max_workers=3))
        for mode in ("same", "distinct"):
            for n in range(10):
                names = [f"{mode}-{n}-{label}.proxy.test" for label in ("xxx" if mode == "same" else "abc")]
                check_round(sock, pool, actors, names)
            print(f"{mode}: 30/30 lookups, 30 A + 30 AAAA, original resolver only")
