"""Measure who sends Windows DNS Client queries for three disposable programs."""
from collections import Counter
import contextlib
import os
from pathlib import Path
import secrets
import shutil
import socket
import subprocess
import sys
import tempfile
import time

from dns_baseline import question, reply


ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "native"))
from probe import windows_build


def check_environment(*, ipv4_paths=False):
    servers = ",".join(f"'127.0.0.{i}'" for i in range(1, 6)) if ipv4_paths else "'::1'"
    if sys.platform != "win32" or sys.getwindowsversion().build < 22000:
        raise SystemExit("Requires Windows build 22000 or later")
    # Effective name-resolution policies can override a request's private server.
    shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    status = subprocess.run([shell, "-NoProfile", "-NonInteractive", "-Command",
                             "$ErrorActionPreference='Stop'; "
                             "if (@(Get-DnsClientNrptPolicy -Effective).Count -ne 0) {exit 1}; "
                             "if (@((Get-DnsClientServerAddress).ServerAddresses | "
                             f"Where-Object {{$_ -in @({servers})}}).Count) {{exit 3}}; "
                             "if ((Get-Service Dnscache).Status -ne 'Running') {exit 2}"],
                            capture_output=True, timeout=15)
    if status.returncode:
        raise SystemExit("Requires a running DNS Client without NRPT or a conflicting resolver")


def measure(folder, sock, shared, past, probe):
    ids = [secrets.token_hex(8)] * 3 if shared else [secrets.token_hex(8) for _ in range(3)]
    names = [f"ap-{number}.proxy.test" for number in ids]
    observed = Counter()
    received = set()
    with contextlib.ExitStack() as stack:
        processes = [
            stack.enter_context(subprocess.Popen([folder / f"{label}.exe", number],
                                                 stdin=subprocess.PIPE, stdout=subprocess.PIPE))
            for label, number in zip("ABC", ids, strict=True)
        ]
        if any(p.stdout.readline().strip() != b"ready" for p in processes):
            raise RuntimeError("DNS actor did not start")
        pids = " ".join(str(p.pid) for p in processes)
        for process in processes:
            process.stdin.write(b"1")
            process.stdin.flush()
        deadline = time.monotonic() + 8
        try:
            while any(p.poll() is None for p in processes):
                if time.monotonic() > deadline:
                    raise TimeoutError("Loopback DNS test did not finish")
                try:
                    packet, peer = sock.recvfrom(2048)
                except TimeoutError:
                    continue
                name, kind, query = question(packet)
                if name.lower() in past:
                    observed["late"] += 1
                    continue
                if name.lower() not in names or kind != 1 or peer[0] != "::1":
                    raise AssertionError("Unexpected local query")
                received.add(name.lower())
                # Inspect while the requesting socket is still waiting for an answer.
                probe.stdin.write(f"{peer[1]} {pids}\n".encode("ascii"))
                probe.stdin.flush()
                source = probe.stdout.readline().strip().decode("ascii")
                if source == "service":
                    observed["service"] += 1
                elif source in ("A", "B", "C") and name.lower() == names["ABC".index(source)]:
                    observed["actor"] += 1
                else:
                    raise AssertionError("No reliable owner for local query")
                sock.sendto(reply(packet, kind, query), peer)
            codes = [p.returncode for p in processes]
            if any(codes):
                raise RuntimeError(f"DNS Client exit codes {codes}, loopback packets {observed.total()}")
            if received != set(names):
                raise AssertionError(f"Only {len(received)} distinct questions received")
        finally:
            for process in processes:
                if process.poll() is None:
                    process.terminate()
    past.update(received)
    return observed


def main():
    with tempfile.TemporaryDirectory(prefix="app-proxy-dns-") as tmp:
        folder = Path(tmp)
        windows_build(ROOT / "native/windows/query.cpp", folder)
        for name in "ABC":
            shutil.copyfile(folder / "probe.exe", folder / f"{name}.exe")
        windows_build(ROOT / "native/windows/fixture.cpp", folder)
        check_environment()
        with (socket.socket(socket.AF_INET6, socket.SOCK_DGRAM) as sock,
              subprocess.Popen([folder / "probe.exe", "dns"], stdin=subprocess.PIPE,
                               stdout=subprocess.PIPE) as probe):
            if probe.stdout.readline().strip() != b"ready":
                raise RuntimeError("DNS observer did not start")
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_EXCLUSIVEADDRUSE, 1)
            sock.setsockopt(socket.IPPROTO_IPV6, socket.IPV6_V6ONLY, 1)
            sock.bind(("::1", 53))
            sock.settimeout(0.02)
            past = set()
            for shared in (False, True):
                counts = Counter()
                for _ in range(10):
                    counts.update(measure(folder, sock, shared, past, probe))
                mode = "same" if shared else "distinct"
                print(f"Windows {mode} 30/30, actor={counts['actor']} service={counts['service']} "
                      f"late={counts['late']}", flush=True)
            probe.stdin.close()
            if probe.wait(timeout=3):
                raise RuntimeError("DNS observer did not exit normally")


if __name__ == "__main__":
    main()
