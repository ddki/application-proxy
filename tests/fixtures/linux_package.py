"""Verify the existing Linux package and reject modified copies without rebuilding."""
import hashlib
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/package-linux.sh"


def run(*args, check=True):
    return subprocess.run(["sh", str(SCRIPT), *args], cwd=ROOT, check=check,
                          capture_output=True, text=True)


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def main():
    result = run("--verify-only")
    print(result.stdout.strip(), flush=True)
    version = subprocess.check_output(
        ["node", "-e", 'process.stdout.write(JSON.parse(require("fs").readFileSync("package.json","utf8")).version)'],
        cwd=ROOT, text=True).strip()
    arch = subprocess.check_output(["dpkg", "--print-architecture"], text=True).strip()
    name = f"application-proxy_{version}_{arch}.deb"
    source = ROOT / "target/linux"
    with tempfile.TemporaryDirectory(prefix="ap-linux-tamper-") as folder:
        copy = Path(folder)
        for suffix in ("", ".sha256"):
            shutil.copyfile(source / (name + suffix), copy / (name + suffix))
        deb = copy / name
        deb.write_bytes(deb.read_bytes() + b"changed")
        failed = run("--verify-only", "--package-dir", str(copy), check=False)
        if failed.returncode == 0 or "deb SHA256 mismatch" not in failed.stderr:
            raise AssertionError(f"Modified deb was not rejected: {failed.stderr}")
        print("Modified deb rejected by digest", flush=True)

        # Repack a modified executable and update the digest: payload check must fail.
        unpacked = copy / "unpacked"
        unpacked.mkdir()
        subprocess.run(["dpkg-deb", "-R", str(source / name), str(unpacked)], check=True)
        binary = unpacked / "usr/bin/application-proxy"
        binary.write_bytes(binary.read_bytes() + b"changed")
        binary.chmod(0o755)
        repacked = copy / "repacked.deb"
        subprocess.run(["dpkg-deb", "--build", str(unpacked), str(repacked)], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        shutil.copyfile(repacked, deb)
        digest = sha256(deb)
        (copy / (name + ".sha256")).write_text(digest + "\n")
        failed = run("--verify-only", "--package-dir", str(copy), check=False)
        if failed.returncode == 0 or "embedded executable differs" not in failed.stderr:
            raise AssertionError(f"Modified payload was not rejected: {failed.stderr}")
        print("Modified payload rejected by payload comparison", flush=True)

        # Missing packaged component must be rejected even with a matching digest.
        shutil.rmtree(unpacked)
        unpacked.mkdir()
        subprocess.run(["dpkg-deb", "-R", str(source / name), str(unpacked)], check=True)
        (unpacked / "usr/share/applications/Application Proxy.desktop").unlink()
        repacked = copy / "missing.deb"
        subprocess.run(["dpkg-deb", "--build", str(unpacked), str(repacked)], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        shutil.copyfile(repacked, deb)
        (copy / (name + ".sha256")).write_text(sha256(deb) + "\n")
        failed = run("--verify-only", "--package-dir", str(copy), check=False)
        if failed.returncode == 0 or "missing desktop entry" not in failed.stderr:
            raise AssertionError(f"Missing component was not rejected: {failed.stderr}")
        print("Missing desktop entry rejected", flush=True)

        # A signature member is not expected in this unsigned deliverable.
        shutil.copyfile(source / name, deb)
        signature = copy / "_gpgorigin"
        signature.write_bytes(b"unexpected")
        subprocess.run(["ar", "r", str(deb), str(signature)], check=True,
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        (copy / (name + ".sha256")).write_text(sha256(deb) + "\n")
        failed = run("--verify-only", "--package-dir", str(copy), check=False)
        if failed.returncode == 0 or "unexpected signature member" not in failed.stderr:
            raise AssertionError(f"Unexpected signature member was not rejected: {failed.stderr}")
        print("Unexpected signature member rejected", flush=True)


if __name__ == "__main__":
    main()
