"""Run the portable Rust modules and process fixtures without desktop or network privileges."""
import argparse
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib
import uuid

ROOT = Path(__file__).resolve().parents[2]
REGISTRY = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"


def tool_version(name):
    tool = tomllib.loads((ROOT / "mise.toml").read_text("utf8"))["tools"][name]
    return tool["version"] if isinstance(tool, dict) else tool


RUST = "docker.io/library/rust:" + tool_version("rust") + "-slim-bookworm"
PYTHON = "docker.io/library/python:" + tool_version("python") + "-slim-bookworm"


def run(work, image, command, mounts=(), network="none"):
    if image == RUST:
        command = """
            export CARGO_HOME=/tmp/cargo
            mkdir -p "$CARGO_HOME/registry"
            ln -s /usr/local/cargo/registry/index /usr/local/cargo/registry/cache "$CARGO_HOME/registry/"
        """ + command
    subprocess.run([
        "podman", "run", "--rm", "--pull=never", f"--network={network}", "--cap-drop=all",
        "--security-opt=no-new-privileges", "--read-only", "--tmpfs", "/tmp:rw,exec",
        "-v", f"{work}:/work:{'rw' if image == RUST else 'ro'}", "-w", "/work", *mounts, image, "sh", "-ec", command,
    ], check=True)


def packages(lock):
    return {(p["name"], p["version"], p["checksum"])
            for p in tomllib.loads(lock.read_text("utf8"))["package"] if "checksum" in p}


def verify_resolver(work, mounts, paired):
    image = os.environ.get("AP_RESOLVER_IMAGE", "localhost/application-proxy-resolver:bookworm")
    runtime = ["--tmpfs", "/run/systemd/resolve:rw,mode=1777", "--hostname=ap-resolver"]
    if paired:
        image = "localhost/application-proxy-nss:trixie"
        for file in ("nss.bpf.c", "nss.h", "nss.c"):
            shutil.copyfile(ROOT / "native/linux" / file, work / file)
        subprocess.run([
            "podman", "run", "--rm", "--pull=never", "--network=none", "--read-only",
            "--cap-drop=all", "--security-opt=no-new-privileges", "--user=0", "-v", f"{work}:/work:rw",
            "-w", "/work", image, "sh", "-ec", """
            clang -target bpf -I/usr/include/$(uname -m)-linux-gnu -g -O2 -Wall -Werror -c nss.bpf.c -o nss.bpf.o
            clang -O2 -Wall -Wextra -Werror -std=c11 nss.c -lbpf -o nss-test
        """], check=True)
    run(work, RUST, """
        rustc --edition=2024 -Dwarnings tests/fixtures/actor.rs -o actor
        for name in A B C D E; do cp actor "$name"; done
        export CARGO_TARGET_DIR=/tmp/target
        cargo test --offline --locked -p application-proxy --lib --no-run
        set -- $(find /tmp/target/debug -type f -name 'application_proxy-*' -executable)
        test "$#" = 1
        cp "$1" /work/resolve-test
    """, mounts)
    # resolved reports NetworkDown on a loopback-only host. Use a dedicated
    # internal bridge without a gateway route or a container DNS service.
    network = f"ap-resolved-{uuid.uuid4().hex}"
    subprocess.run(["podman", "network", "create", "--internal", "--disable-dns", network], check=True)
    try:
        if paired:
            # The only process started with these capabilities is the fixed
            # controller. All files passed to this container are read-only.
            subprocess.run([
                "podman", "run", "--rm", "--pull=never", f"--network={network}", "--pid=private",
                "--cgroupns=private", "--cap-drop=all", "--cap-add=BPF", "--cap-add=NET_ADMIN", "--cap-add=PERFMON",
                "--security-opt=no-new-privileges", "--read-only", "--tmpfs", "/tmp:rw",
                "-v", f"{work}:/work:ro", "-w", "/work", *runtime, "--entrypoint", "/work/nss-test", image,
            ], check=True, timeout=80)
            return
        run(work, image, "python3 -B tests/fixtures/resolved.py", runtime, network)
    finally:
        subprocess.run(["podman", "network", "rm", network], check=True)
    # A second empty runtime directory contains only the test endpoint.
    run(work, image, """
        dir=$(mktemp -d)
        cp resolve-test "$dir/resolve-test"
        for name in A B C D E; do cp actor "$dir/$name"; done
        chmod 700 "$dir"/*
        cd "$dir"
        AP_NSS_FIXTURE=1 timeout 60 ./resolve-test --ignored --exact \
            forward_tests::paths::resolve::system_callers --nocapture
        test -f nss-passed
    """, runtime)


def verify(work, resolver=False, paired=False):
    # Only the copy has Tauri removed. Keep the original workspace, sources and lock intact.
    for file in ["native/linux/probe.c", "Cargo.toml", "Cargo.lock", ".cargo/config.toml", "src-tauri/Cargo.toml",
                 "tests/fixtures/actor.rs", "tests/fixtures/baseline.py", "tests/fixtures/dns_baseline.py",
                 "tests/fixtures/resolved.py"]:
        (work / file).parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(ROOT / file, work / file)
    shutil.copytree(ROOT / "crates/proxy-core", work / "crates/proxy-core", ignore=shutil.ignore_patterns("target"))
    manifest = work / "src-tauri/Cargo.toml"
    content = manifest.read_text("utf8")
    content = content[:content.index("[build-dependencies]")] + content[content.index("[dependencies]"):]
    manifest.write_text("".join(line for line in content.splitlines(keepends=True) if not line.startswith("tauri = ")), "utf8")
    src = work / "src-tauri/src"
    src.mkdir()
    shutil.copytree(ROOT / "src-tauri/src/forward_tests", src / "forward_tests")
    shutil.copytree(ROOT / "src-tauri/src/launcher", src / "launcher")
    modules = ["launcher", "applications", "vault", "native_vault", "storage", "selection", "platform", "session", "transfers", "forward", "dns", "forward_tests", "tests"]
    for name in modules:
        shutil.copyfile(ROOT / "src-tauri/src" / f"{name}.rs", src / f"{name}.rs")
    (src / "lib.rs").write_text("".join(f"pub mod {m};\n" for m in modules[:-2]) + "#[cfg(test)]\nmod forward_tests;\n#[cfg(test)]\nmod tests;\n", "utf8")
    mounts = [arg for name in ["index", "cache"] for arg in
              ("-v", f"{REGISTRY / name}:/usr/local/cargo/registry/{name}:ro")]
    run(work, RUST, "cargo metadata --offline --format-version 1 --filter-platform x86_64-unknown-linux-gnu >/dev/null", mounts)
    if not packages(work / "Cargo.lock") <= packages(ROOT / "Cargo.lock"):
        raise RuntimeError("Linux dependency outside the project lock")
    if resolver or paired:
        return verify_resolver(work, mounts, paired)
    run(work, RUST, """
        uname -srm
        stat -fc %T /sys/fs/cgroup
        cc -std=c11 -Wall -Wextra -Werror native/linux/probe.c -o /tmp/probe
        /tmp/probe
        export CARGO_TARGET_DIR=/tmp/target
        cargo test --offline --locked --workspace
        cargo test --offline --locked -p application-proxy --lib real_exit_deadline -- --ignored --nocapture
        export XDG_DATA_HOME=/tmp/user XDG_DATA_DIRS=/tmp/system APP_PROXY_SCAN_FIXTURE=1
        mkdir -p /tmp/user/applications /tmp/system/applications/vendor
        desktop() {
            printf '%s\\n' '[Desktop Entry]' 'Type=Application' "Name=$2" "Exec=$3 %U" > "$1.desktop"
        }
        desktop /tmp/user/applications/alpha Alpha /bin/true
        desktop /tmp/system/applications/alpha Replaced /bin/echo
        desktop /tmp/system/applications/link Duplicate /usr/bin/true
        desktop /tmp/system/applications/beta Beta false
        desktop /tmp/system/applications/vendor/hide Hidden /bin/cat
        printf '%s\\n' '[Desktop Entry]' 'Hidden=true' > /tmp/user/applications/vendor-hide.desktop
        desktop /tmp/system/applications/wrapper Wrapper 'sh -c exit'
        cargo test --offline --locked -p application-proxy applications::local_scan -- --ignored --nocapture
        rustc --edition=2024 -Dwarnings tests/fixtures/actor.rs -o actor
    """, mounts)
    run(work, PYTHON, "python3 -B tests/fixtures/baseline.py --actor /work/actor")
    # Only this network namespace needs a DNS listener. No host ports are published.
    resolver = work / "resolv.conf"
    resolver.write_bytes(b"nameserver 127.0.0.1\noptions timeout:1 attempts:1\n")
    run(work, PYTHON, "python3 -B tests/fixtures/dns_baseline.py",
        ["--cap-add=NET_BIND_SERVICE", "-v", f"{resolver}:/etc/resolv.conf:ro"])


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--resolver", action="store_true")
    mode.add_argument("--paired", action="store_true")
    options = parser.parse_args()
    (ROOT / "target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="linux-") as directory:
        verify(Path(directory), options.resolver, options.paired)
