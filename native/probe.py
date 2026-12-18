"""Build and run the host's read-only capability probe, without installing components."""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def windows_build(source, work, *, stdout=None):
    vswhere = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    root = subprocess.check_output([
        vswhere, "-latest", "-products", "*", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
        "-property", "installationPath", "-utf8",
    ], encoding="utf8").strip()
    if not root:
        raise SystemExit("Visual Studio C++ Build Tools unavailable")
    setup = Path(root) / "Common7/Tools/VsDevCmd.bat"
    # Use a fixed command. Pass paths via the environment, never user arguments.
    env = dict(os.environ, AP_VSDEV=str(setup), AP_PROBE=str(source))
    command = ('call "%AP_VSDEV%" -no_logo -arch=x64 && '
               'cl.exe /nologo /std:c++17 /W4 /WX /EHsc /Fe:probe.exe "%AP_PROBE%" fwpuclnt.lib')
    script = Path(work) / "build.cmd"
    script.write_text("@echo off\n" + command + "\n", encoding="ascii")
    subprocess.run([os.environ["ComSpec"], "/d", "/c", "build.cmd"], env=env, cwd=work,
                   stdout=stdout, check=True)


def windows_fixture(work):
    windows_build(ROOT / "native/windows/fixture.cpp", work)
    binary = work / "A.exe"
    subprocess.run(["rustc", "--edition=2024", "-Dwarnings", ROOT / "tests/fixtures/actor.rs",
                    "-o", binary], check=True)
    for label in "BCDE":
        shutil.copyfile(binary, work / f"{label}.exe")
    env = dict(os.environ, AP_WINDOWS_FIXTURE=str(work))
    subprocess.run(["cargo", "test", "--locked", "-p", "application-proxy", "--lib",
                    "--", "--ignored", "--exact", "forward_tests::paths::windows::loopback_owners",
                    "--nocapture"], cwd=ROOT, env=env, check=True, timeout=240)
    if not (work / "owners-passed").is_file():
        raise RuntimeError("Fixture was not executed")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--windows-fixture", action="store_true")
    options = parser.parse_args()
    system = platform.system()
    with tempfile.TemporaryDirectory(prefix="app-proxy-probe-") as tmp:
        if options.windows_fixture:
            if system != "Windows":
                raise SystemExit("This test needs Windows and the Windows SDK")
            return windows_fixture(Path(tmp))
        exe = Path(tmp) / ("probe.exe" if system == "Windows" else "probe")
        if system == "Windows":
            windows_build(ROOT / "native/windows/probe.cpp", tmp)
        elif system == "Linux":
            subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                            ROOT / "native/linux/probe.c", "-o", exe], check=True)
        elif system == "Darwin":
            subprocess.run(["xcrun", "swiftc", ROOT / "native/macos/Probe.swift",
                            "-framework", "NetworkExtension", "-o", exe], check=True)
        else:
            raise SystemExit("Unsupported probe host")
        result = json.loads(subprocess.check_output([exe], timeout=20))
        if result.get("ready") is not False:
            raise RuntimeError("Preflight cannot authorize routing")
        print(json.dumps(result))


if __name__ == "__main__":
    main()
