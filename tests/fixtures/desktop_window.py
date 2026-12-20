"""Drive only the disposable Linux desktop in tests/fixtures/desktop.py."""
import contextlib
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time
from urllib.request import urlopen

import pyatspi
from gi.repository import GLib


@contextlib.contextmanager
def launch(*command):
    process = subprocess.Popen(command, start_new_session=True)
    try:
        yield process
    finally:
        if process.poll() is None:
            os.killpg(process.pid, signal.SIGTERM)
            process.wait(timeout=15)


def wait(process, label, probe, timeout=8):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"Exited before {label}: {process.returncode}")
        try:
            result = probe()
        except GLib.Error:  # A dialog was removed while traversing the accessibility tree.
            result = None
        if result:
            return result
        time.sleep(0.15)
    raise TimeoutError(label)


def web():
    try:
        with urlopen("http://127.0.0.1:1420/", timeout=1) as response:
            return b'id="root"' in response.read()
    except OSError:
        return False


def elements():
    return pyatspi.findAllDescendants(pyatspi.Registry.getDesktop(0), lambda x: True)


def content(obj):
    if obj.name:
        return obj.name
    try:
        return obj.queryText().getText(0, -1) or ""
    except NotImplementedError:
        return ""


def find(process, name, role, timeout=12):
    roles = (role,) if isinstance(role, str) else role

    def search():
        for obj in elements():
            if obj.getRoleName() in roles and name in content(obj):
                return obj
        return None
    try:
        return wait(process, name, search, timeout)
    except TimeoutError:
        print("Available controls:", [(obj.getRoleName(), content(obj)[:36]) for obj in elements()][:45], flush=True)
        raise


def click(process, name, role=("push button", "toggle button")):
    element = find(process, name, role)
    if not element.queryAction().doAction(0):
        raise AssertionError(f"Action rejected: {name}")


def type_into(process, label, value):
    field = find(process, label, ("spin button", "entry", "text"))
    field.queryComponent().grabFocus()
    subprocess.run(["xdotool", "type", "--delay", "10", value], check=True)


def quit_app(process):
    click(process, "设置")
    click(process, "退出应用")
    click(process, "取消")
    click(process, "设置")
    click(process, "退出应用")
    click(process, "确认退出")
    if process.wait(timeout=20):
        raise RuntimeError("The desktop process did not exit cleanly")


def exercise(folder):
    # Use the public scan command on real .desktop files. Never start the targets.
    apps = folder / "share/applications"
    apps.mkdir(parents=True)
    for label, exe in (("Fixture Alpha", "true"), ("Fixture Beta", "false")):
        (apps / f"{exe}.desktop").write_text(
            f"[Desktop Entry]\nType=Application\nName={label}\nExec=/usr/bin/{exe}\n")
    config = folder / "config/dev.application-proxy.desktop/config.json"
    with launch("mise", "run", "web") as server:
        wait(server, "Vite", web, 45)
        print("Linux web ready", flush=True)
    with launch("mise", "run", "dev") as app:
        find(app, "快速启动", "page tab", timeout=300)
        click(app, "应用规则", "page tab")
        find(app, "添加代理", "push button")
        subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "^Application Proxy$",
                        "windowfocus", "--sync"], check=True)
        click(app, "设置")
        autostart = folder / "config/autostart/dev.application-proxy.desktop"
        tray_marker = folder / "config/dev.application-proxy.desktop/close-to-tray"
        click(app, "开机启动", ("switch", "toggle button", "check box"))
        wait(app, "autostart entry", lambda: autostart.is_file(), 8)
        entry = autostart.read_text()
        assert "--login" in entry and 'Exec="/' in entry
        click(app, "开机启动", ("switch", "toggle button", "check box"))
        wait(app, "autostart removal", lambda: not autostart.exists(), 8)
        click(app, "后台常驻", ("switch", "toggle button", "check box"))
        wait(app, "tray marker", lambda: tray_marker.is_file(), 8)
        click(app, "后台常驻", ("switch", "toggle button", "check box"))
        wait(app, "tray removal", lambda: not tray_marker.exists(), 8)
        click(app, "关于", "page tab")
        find(app, "复制 GitHub 地址", "push button")
        subprocess.run(["xdotool", "key", "Escape"], check=True)
        click(app, "添加代理")
        type_into(app, "代理名称", "Office")
        type_into(app, "主机地址", "127.0.0.1")
        type_into(app, "端口", "8080")
        click(app, "保存")
        click(app, "添加规则")
        click(app, "Fixture Alpha", "check box")
        click(app, "Fixture Beta", "check box")
        click(app, "已选 2 个应用")
        for name in ("Fixture Alpha", "Fixture Beta"):
            selected = find(app, name, "check box")
            assert selected.getState().contains(pyatspi.STATE_CHECKED)
        click(app, "保存 2 条规则")
        find(app, "编辑规则 true", "push button")
        find(app, "编辑规则 false", "push button")
        saved = json.loads(config.read_bytes())
        assert len(saved["proxies"]) == 1 and len(saved["rules"]) == 2
        assert all(r["proxyId"] == saved["proxies"][0]["id"] for r in saved["rules"])
        quit_app(app)
        print("Linux dev: native scan, multiple selection, save and exit OK", flush=True)
    with launch("target/release/application-proxy") as app:
        click(app, "应用规则", "page tab")
        find(app, "编辑规则 true", "push button")
        find(app, "编辑规则 false", "push button")
        assert json.loads(config.read_bytes()) == saved
        quit_app(app)
        print("Linux release: persisted selection and exit OK", flush=True)


if __name__ == "__main__":
    if not Path("/run/.containerenv").is_file() or os.getuid() == 0 or not os.getenv("DISPLAY"):
        raise SystemExit("Requires the disposable desktop test container")
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        os.environ.update(XDG_CONFIG_HOME=str(root / "config"), XDG_DATA_HOME=str(root / "share"),
                          XDG_CACHE_HOME=str(root / "cache"), XDG_RUNTIME_DIR=tmp,
                          NO_AT_BRIDGE="0", GTK_A11Y="1")
        exercise(root)
