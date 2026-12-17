"""Observe actual systemd-resolved fan-in and cache hits in a private Podman network."""
import concurrent.futures
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time

from dns_baseline import question, reply


def observe(sock, pool, actors, names):
    jobs = [pool.submit(subprocess.run, [path, "--resolve", name], check=True,
                        capture_output=True, timeout=6) for path, name in zip(actors, names, strict=True)]
    counts = {1: 0, 28: 0}
    while not all(job.done() for job in jobs):
        try:
            packet, peer = sock.recvfrom(2048)
        except TimeoutError:
            continue
        name, kind, query = question(packet)
        if name not in names or peer[0] != "127.0.0.1":
            raise AssertionError("Unexpected upstream query")
        if not any(counts.values()):
            # Keep the first transaction open while the other two callers arrive.
            time.sleep(0.05)
        counts[kind] += 1
        sock.sendto(reply(packet, kind, query, ttl=30), peer)
    for job in jobs:
        if set(job.result().stdout.splitlines()) != {b"127.0.0.7", b"::1"}:
            raise AssertionError("Unexpected response from system resolver")
    return tuple(counts.values())


def measure(sock, actors):
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:
        for mode in ("same", "distinct"):
            totals = [0, 0]
            for n in range(10):
                names = [f"{mode}-{n}-{c}.proxy.test" for c in ("xxx" if mode == "same" else "abc")]
                counts = observe(sock, pool, actors, names)
                if not all(1 <= value <= 3 for value in counts) or (mode == "distinct" and counts != (3, 3)):
                    raise AssertionError(f"Unexpected upstream counts {counts}")
                totals = [a + b for a, b in zip(totals, counts, strict=True)]
            if mode == "same" and max(totals) >= 30:
                raise AssertionError("No overlapping resolved requests were observed")
            print(f"resolved {mode}: 30/30 lookups, upstream A={totals[0]} AAAA={totals[1]}", flush=True)
            cached = observe(sock, pool, actors, names)
            if cached != (0, 0):
                raise AssertionError("Expected a warm cache in the control service")
            print(f"resolved {mode} repeat: 3/3 lookups, upstream A={cached[0]} AAAA={cached[1]}", flush=True)


def paired(sock, actor):
    # The container controller must drop all capabilities before starting us.
    for line in Path("/proc/self/status").read_text().splitlines():
        if line.startswith(("CapEff:", "CapPrm:", "CapAmb:")) and int(line.split()[1], 16):
            raise AssertionError("NSS clients must have no capabilities")
    # A just-started resolved can still be processing network changes. Prove
    # the cache is effective on a separate name before measuring test traffic.
    with concurrent.futures.ThreadPoolExecutor(max_workers=1) as pool:
        ready = ["ready.proxy.test"]
        cold = observe(sock, pool, [actor], ready)
        warm = observe(sock, pool, [actor], ready)
        print(f"Resolver preflight A/AAAA: cold={cold} repeat={warm}", flush=True)
        if not all(cold) or warm != (0, 0):
            raise AssertionError("Shared resolver cache not ready")
    expected = {f"same-{n}-0.proxy.test" for n in range(10)}
    expected.update(f"distinct-{n}-2.proxy.test" for n in range(10))
    expected.update(("helpers.proxy.test", "held-reuse.proxy.test", "held-disabled.proxy.test"))
    expected.update(f"held-{phase}.proxy.test" for phase in ("before", "denied", "race", "rollback"))
    # A is blocked during rejection. Only B (restored) and C (unmatched)
    # should reach the shared resolver, exactly once per family per name.
    expected.update(f"fault-{n}-{i}.proxy.test" for n in range(10) for i in (1, 2))
    expected.update(f"released-{label}.proxy.test" for label in "abc")
    seen = set()
    test = "forward_tests::paths::resolve::paired_callers"
    with subprocess.Popen(["/work/resolve-test", "--ignored", "--exact", test, "--nocapture"],
                          env={**os.environ, "AP_NSS_FIXTURE": "paired"}) as job:
        try:
            while job.poll() is None:
                try:
                    packet, peer = sock.recvfrom(2048)
                except TimeoutError:
                    continue
                name, kind, query = question(packet)
                if name not in expected or peer[0] != "127.0.0.1":
                    raise AssertionError("Unexpected original resolver question")
                if (name, kind) in seen:
                    raise AssertionError("Unexpected upstream repeat for a cached question")
                seen.add((name, kind))
                sock.sendto(reply(packet, kind, query, ttl=60), peer)
            if job.returncode or seen != {(name, kind) for name in expected for kind in (1, 28)}:
                raise AssertionError(f"Original fixture received {len(seen)} unique questions")
            print(f"Original resolved: {len(expected)} A and {len(expected)} AAAA, cache hits preserved", flush=True)
        finally:
            if job.poll() is None:
                job.terminate()


def main():
    endpoint = Path("/run/systemd/resolve/io.systemd.Resolve")
    if not Path("/run/.containerenv").exists() or endpoint.exists() or os.getuid() == 0:
        raise SystemExit("Requires a fresh unprivileged resolver test container")
    with tempfile.TemporaryDirectory() as folder, socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as sock:
        actors = [Path(folder) / app for app in "ABC"]
        for path in actors:
            shutil.copyfile("/work/actor", path)
            path.chmod(0o700)
        sock.bind(("127.0.0.1", 1053))
        sock.settimeout(0.02)
        with subprocess.Popen(["/lib/systemd/systemd-resolved"], stdin=subprocess.DEVNULL,
                              env={**os.environ, "SYSTEMD_LOG_LEVEL": "warning"}) as service:
            try:
                deadline = time.monotonic() + 4
                while not endpoint.is_socket():
                    if service.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError("Could not start private systemd-resolved")
                    time.sleep(0.02)
                if sys.argv[1:] == ["--paired"]:
                    paired(sock, actors[0])
                else:
                    measure(sock, actors)
            finally:
                service.terminate()
                try:
                    service.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    service.kill()


if __name__ == "__main__":
    main()
