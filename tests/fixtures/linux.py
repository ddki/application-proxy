"""Run the portable Rust modules and process fixtures without desktop or network privileges."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[2]
REGISTRY = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo")) / "registry"
RUST = "docker.io/library/rust:" + tomllib.loads((ROOT / "mise.toml").read_text("utf8"))["tools"]["rust"] + "-slim-bookworm"
PYTHON = "docker.io/library/python:3.12-slim-bookworm"


def run(work, image, command, mounts=()):
    if image == RUST:
        command = """
            export CARGO_HOME=/tmp/cargo
            mkdir -p "$CARGO_HOME/registry"
            ln -s /usr/local/cargo/registry/index /usr/local/cargo/registry/cache "$CARGO_HOME/registry/"
        """ + command
    subprocess.run([
        "podman", "run", "--rm", "--pull=never", "--network=none", "--cap-drop=all",
        "--security-opt=no-new-privileges", "--read-only", "--tmpfs", "/tmp:rw,exec",
        "-v", f"{work}:/work:rw", "-w", "/work", *mounts, image, "sh", "-ec", command,
    ], check=True)


def packages(lock):
    return {(p["name"], p["version"], p["checksum"])
            for p in tomllib.loads(lock.read_text("utf8"))["package"] if "checksum" in p}


def verify(work):
    # Only the copy has Tauri removed. Keep the original workspace, sources and lock intact.
    for file in ["Cargo.toml", "Cargo.lock", ".cargo/config.toml", "src-tauri/Cargo.toml",
                 "tests/fixtures/actor.rs", "tests/fixtures/baseline.py", "tests/fixtures/dns_baseline.py"]:
        (work / file).parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(ROOT / file, work / file)
    shutil.copytree(ROOT / "crates/proxy-core", work / "crates/proxy-core", ignore=shutil.ignore_patterns("target"))
    manifest = work / "src-tauri/Cargo.toml"
    content = manifest.read_text("utf8")
    content = content[:content.index("[build-dependencies]")] + content[content.index("[dependencies]"):]
    manifest.write_text(content[:content.index("tauri = ")] + "\n[lints]\nworkspace = true\n", "utf8")
    src = work / "src-tauri/src"
    src.mkdir()
    modules = ["storage", "selection", "session", "tests"]
    for name in modules:
        shutil.copyfile(ROOT / "src-tauri/src" / f"{name}.rs", src / f"{name}.rs")
    (src / "lib.rs").write_text("".join(f"pub mod {m};\n" for m in modules[:-1]) + "#[cfg(test)]\nmod tests;\n", "utf8")
    mounts = [arg for name in ["index", "cache"] for arg in
              ("-v", f"{REGISTRY / name}:/usr/local/cargo/registry/{name}:ro")]
    run(work, RUST, "cargo metadata --offline --format-version 1 --filter-platform x86_64-unknown-linux-gnu >/dev/null", mounts)
    if not packages(work / "Cargo.lock") <= packages(ROOT / "Cargo.lock"):
        raise RuntimeError("Linux dependency outside the project lock")
    run(work, RUST, """
        uname -srm
        stat -fc %T /sys/fs/cgroup
        CARGO_TARGET_DIR=/tmp/target cargo test --offline --locked --workspace
        rustc --edition=2024 -Dwarnings tests/fixtures/actor.rs -o actor
    """, mounts)
    run(work, PYTHON, "python3 -B tests/fixtures/baseline.py --actor /work/actor")
    # Only this network namespace needs a DNS listener. No host ports are published.
    resolver = work / "resolv.conf"
    resolver.write_bytes(b"nameserver 127.0.0.1\noptions timeout:1 attempts:1\n")
    run(work, PYTHON, "python3 -B tests/fixtures/dns_baseline.py",
        ["--cap-add=NET_BIND_SERVICE", "-v", f"{resolver}:/etc/resolv.conf:ro"])


if __name__ == "__main__":
    (ROOT / "target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="linux-") as directory:
        verify(Path(directory))
