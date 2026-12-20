"""Run a full Linux Tauri build and window test in disposable Podman storage."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import uuid

from linux import REGISTRY, ROOT

IMAGE = "localhost/application-proxy-desktop:bookworm"
HOME = "/home/desktop"


def stage(work):
    # The networked installation sees just the three version/lock manifests.
    manifests = work / "manifests"
    manifests.mkdir()
    for name in ("mise.toml", "package.json", "pnpm-lock.yaml"):
        shutil.copyfile(ROOT / name, manifests / name)
    source = work / "source"
    source.mkdir()
    shutil.copyfile(manifests / "pnpm-lock.yaml", source / "pnpm-lock.yaml")
    for name in ("Cargo.toml", "Cargo.lock", "tsconfig.json", "vite.config.ts", "index.html", "components.json",
                 ".cargo/config.toml", "src-tauri/build.rs", "src-tauri/Cargo.toml", "src-tauri/tauri.conf.json"):
        (source / name).parent.mkdir(exist_ok=True, parents=True)
        shutil.copyfile(ROOT / name, source / name)
    for name in ("crates/proxy-core", "src-tauri/src", "src-tauri/capabilities", "src-tauri/icons",
                 "src", "public", "tests"):
        shutil.copytree(ROOT / name, source / name, ignore=shutil.ignore_patterns("target", "__pycache__"))


def install(work, volume):
    subprocess.run([
        "podman", "run", "--rm", "--pull=never", "--cap-drop=all", "--read-only",
        "--security-opt=no-new-privileges", "--tmpfs", "/tmp:rw,exec",
        "-v", f"{volume}:{HOME}:U", "-v", f"{work / 'manifests'}:/input:ro",
        IMAGE, "sh", "-ec", """
        mkdir -p app
        cd app
        cp /input/* .
        mise trust
        mise exec -- python -c 'import subprocess as sp, tomllib
for name, spec in tomllib.load(open("mise.toml","rb"))["tools"].items():
    version = spec["version"] if isinstance(spec, dict) else spec
    exe = "rustc" if name == "rust" else name
    value = sp.check_output([exe, "--version"], text=True).strip()
    print(name, value, flush=True)
    if version not in value.removeprefix("v").split():
        raise SystemExit("Tool version differs from mise.toml")'
        mise run setup
        cmp pnpm-lock.yaml /input/pnpm-lock.yaml
    """], check=True)


def verify(work, volume):
    mounts = [arg for name in ("index", "cache") for arg in
              ("-v", f"{REGISTRY / name}:/registry/{name}:ro")]
    subprocess.run([
        "podman", "run", "--rm", "--pull=never", "--network=none", "--read-only",
        "--cap-drop=all", "--security-opt=no-new-privileges", "--tmpfs", "/tmp:rw,exec",
        "--shm-size=512m", "-v", f"{volume}:{HOME}", "-v", f"{work / 'source'}:/source:ro", *mounts,
        "-e", f"MISE_DATA_DIR={HOME}/.local/share/mise", "-e", f"MISE_CONFIG_DIR={HOME}/.config/mise",
        "-e", f"MISE_STATE_DIR={HOME}/.local/state/mise", "-e", "CARGO_NET_OFFLINE=true",
        "-e", "PNPM_CONFIG_OFFLINE=true", "-e", "CARGO_BUILD_JOBS=4",
        "-e", "CARGO_PROFILE_DEV_DEBUG=0", "-e", "LIBGL_ALWAYS_SOFTWARE=1",
        IMAGE, "sh", "-ec", """
        cd app
        cp -R /source/. .
        mkdir -p "$CARGO_HOME/registry"
        ln -sfn /registry/index /registry/cache "$CARGO_HOME/registry/"
        mise trust
        mise run check
        mise run test
        mise run test-ui
        mise run test-fixtures
        mise run build
        cmp Cargo.lock /source/Cargo.lock
        cmp pnpm-lock.yaml /source/pnpm-lock.yaml
        dbus-run-session -- xvfb-run -a -s "-screen 0 1280x900x24 -nolisten tcp" \
            /usr/bin/python3 -B tests/fixtures/desktop_window.py
    """], check=True)


def main():
    (ROOT / "target").mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="linux-desktop-") as folder:
        work = Path(folder)
        stage(work)
        volume = f"ap-desktop-{uuid.uuid4().hex}"
        subprocess.run(["podman", "volume", "create", volume], check=True)
        try:
            install(work, volume)
            verify(work, volume)
        finally:
            subprocess.run(["podman", "volume", "rm", volume], check=True)


if __name__ == "__main__":
    main()
