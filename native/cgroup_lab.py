"""Run a paired loopback cgroup experiment in a disposable, offline Podman container."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
IMAGE = os.environ.get("AP_CGROUP_IMAGE", "localhost/application-proxy-cgroup:trixie")
BASE = [
    "podman", "run", "--rm", "--pull=never", "--network=none", "--pid=private",
    "--cgroupns=private", "--read-only", "--cap-drop=all", "--security-opt=no-new-privileges",
]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--users", action="store_true", help="Run the two actors as distinct container UIDs")
    # Exit codes distinguish a rejected operation from a broken container or test.
    denial = {"BPF": 77, "NET_ADMIN": 77, "NET_BIND_SERVICE": 78, "SETUID": 79}
    capabilities = ["BPF", "NET_ADMIN", "NET_BIND_SERVICE"]
    parser.add_argument("--without", choices=denial.keys(),
                        help="Omit one capability and report the actual result of the negative control")
    args = parser.parse_args()
    users = args.users
    if users:
        capabilities.append("SETUID")
    if args.without:
        if args.without not in capabilities:
            parser.error("SETUID is only used with --users")
        capabilities.remove(args.without)
    if users and IMAGE != "localhost/application-proxy-cgroup:trixie":
        parser.error("The UID fixture requires the project's local cgroup image")
    (ROOT / "target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="cgroup-test-") as folder:
        work = Path(folder)
        for file in ("probe.c", "lab.c", "lab.h", "lab.bpf.c"):
            shutil.copyfile(ROOT / "native/linux" / file, work / file)
        subprocess.run([*BASE, "--tmpfs", "/tmp:rw,exec", "-v", f"{work}:/lab:rw", "-w", "/lab", IMAGE,
                        "sh", "-ec", """
            clang -Wall -Wextra -Werror -std=c11 probe.c -o /tmp/probe
            /tmp/probe
            clang -target bpf -I/usr/include/$(uname -m)-linux-gnu -g -O2 -Wall -Werror -c lab.bpf.c -o lab.bpf.o
            clang -O2 -Wall -Wextra -Werror -std=c11 lab.c -lbpf -o lab-test
        """], check=True)
        resolver = work / "resolv.conf"
        resolver.write_bytes(b"nameserver 127.0.0.1\noptions attempts:1 timeout:1\n")
        # Run only the compiled test, with no shell and no writable host mounts.
        result = subprocess.run([
            *BASE, *(f"--cap-add={cap}" for cap in capabilities),
            "-v", f"{work}:/lab:ro", "-v", f"{resolver}:/etc/resolv.conf:ro",
            "-w", "/lab", "--entrypoint", "/lab/lab-test", IMAGE, *(["--users"] if users else [])
        ], timeout=45)
        if args.without:
            if result.returncode != denial[args.without]:
                raise SystemExit(f"Unexpected result without {args.without}: {result.returncode}")
            print(f"Negative control without {args.without}: denied as expected")
        else:
            result.check_returncode()


if __name__ == "__main__":
    main()
