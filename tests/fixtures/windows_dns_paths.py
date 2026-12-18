"""Check three cooperating Windows processes with distinct, exclusive DNS paths."""
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
from contextlib import ExitStack
from pathlib import Path
import secrets
import select
import shutil
import socket
import subprocess
import sys
import tempfile
import time

from windows_dns import ROOT, check_environment, question, windows_build


def lookup(process, route, name):
    process.stdin.write(f"{route} {name}\n".encode("ascii"))
    process.stdin.flush()
    result = process.stdout.readline()
    if not result:
        raise RuntimeError(f"Windows DNS actor exited with code {process.wait(timeout=2)}")
    return int(result)


def through_lab(route, packet):
    # The parent Rust test uses the project's real protocol clients. No external targets.
    sys.stdout.buffer.write(bytes([route]) + len(packet).to_bytes(2, "big") + packet)
    sys.stdout.buffer.flush()
    size = int.from_bytes(sys.stdin.buffer.read(2), "big")
    if not 12 <= size <= 512:
        raise RuntimeError("Invalid answer from the protocol lab")
    answer = sys.stdin.buffer.read(size)
    if len(answer) != size or answer[:2] != packet[:2]:
        raise RuntimeError("Mismatched lab transaction")
    return answer


def run_round(pool, actors, servers, routes, names):
    known = {f"ap-{name}.proxy.test" for name in names}
    jobs = [pool.submit(lookup, actor, route, name)
            for actor, route, name in zip(actors, routes, names, strict=True)]
    deadline = time.monotonic() + 8
    counts = Counter()
    while not all(job.done() for job in jobs):
        if time.monotonic() > deadline:
            raise TimeoutError("Windows DNS actors did not answer")
        for sock in select.select(list(servers), [], [], 0.01)[0]:
            packet, peer = sock.recvfrom(2048)
            name, kind, query = question(packet)
            if peer[0].split(".")[0] != "127" or name.lower() not in known or kind != 1:
                raise AssertionError("Unexpected DNS request")
            route = servers[sock]
            counts[route] += 1
            if len(packet) != 12 + len(query):
                raise AssertionError("Unexpected additional DNS records")
            sock.sendto(through_lab(route, packet), peer)
    results = [job.result() for job in jobs]
    routes = [{4: 2, 5: 1}.get(route, route) for route in routes]
    counts["correct"] = sum(result == route for result, route in zip(results, routes, strict=True))
    counts["other"] = sum(result in (1, 2, 3) and result != route
                          for result, route in zip(results, routes, strict=True))
    return counts


def measure(pool, actors, servers):
    totals = {key: Counter() for key in ("distinct", "same", "repeat", "switch", "rotate", "fresh")}
    # Reuse actors across both the address change and subsequent lookups.
    for _ in range(10):
        names = [secrets.token_hex(8)] * 3
        for key, routes, ids in (
            ("distinct", (1, 2, 3), [secrets.token_hex(8) for _ in actors]),
            ("same", (1, 2, 3), names),
            ("repeat", (1, 2, 3), names),
            ("switch", (2, 1, 3), names),
            ("rotate", (4, 5, 3), names),
            ("fresh", (4, 5, 3), [secrets.token_hex(8)] * 3),
        ):
            counts = run_round(pool, actors, servers, routes, ids)
            if key == "rotate" and (not counts[4] or not counts[5]):
                raise AssertionError("Missing fresh lookups after rotating endpoints")
            totals[key].update(counts)
    for key, counts in totals.items():
        packets = [counts[i] for i in servers.values()]
        print(f"Windows DNS {key} correct={counts['correct']}/30 "
              f"other_path={counts['other']} packets={packets}", file=sys.stderr, flush=True)
    if any(counts["correct"] != 30 for counts in totals.values()):
        raise AssertionError("Per-process Windows DNS isolation not established")


def main():
    if sys.argv[1:] != ["--protocol-lab"]:
        raise SystemExit("Use mise run test-windows-dns-paths")
    check_environment(ipv4_paths=True)
    with tempfile.TemporaryDirectory(prefix="app-proxy-dns-paths-") as tmp, ExitStack() as stack:
        folder = Path(tmp)
        windows_build(ROOT / "native/windows/dns_paths.cpp", folder, stdout=sys.stderr)
        servers = {}
        for route in range(1, 6):
            sock = stack.enter_context(socket.socket(socket.AF_INET, socket.SOCK_DGRAM))
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
            sock.bind((f"127.0.0.{route}", 53))
            servers[sock] = route
        pool = stack.enter_context(ThreadPoolExecutor(max_workers=3))
        actors = []
        for label in "ABC":
            path = shutil.copyfile(folder / "probe.exe", folder / f"{label}.exe")
            actor = stack.enter_context(subprocess.Popen(
                [path], stdin=subprocess.PIPE, stdout=subprocess.PIPE))
            stack.callback(actor.terminate)
            actors.append(actor)
        measure(pool, actors, servers)
        for actor in actors:
            actor.stdin.close()
            if actor.wait(timeout=3):
                raise RuntimeError("DNS actor did not exit normally")


if __name__ == "__main__":
    main()
