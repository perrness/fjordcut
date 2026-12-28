"""Test a signed Windows release against a disposable older editor.

python tests/windows_updater.py <Fjordcut-…-Windows-x64.zip> <ui-test.exe>
The matching .json must be alongside the ZIP. No publishing key is required.
"""
import argparse
import ctypes
from ctypes import wintypes
import hashlib
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import threading
import time
import zipfile


def sha(path):
    with path.open("rb") as src:
        return hashlib.file_digest(src, "sha256").hexdigest()


class Release(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_GET(self):
        case, archive = self.server.case, self.server.archive
        sig = archive.with_suffix(".json")
        self.server.requests.append(self.path)
        if self.path == "/" + sig.name:
            data = json.loads(sig.read_bytes())
            if case == "bad-signature":
                old = data["signature"]
                data["signature"] = ("A" if old[0] != "A" else "B") + old[1:]
            payload = json.dumps(data).encode()
            self.send_response(200)
            self.send_header("Content-Length", str(len(payload)))
            self.end_headers()
            self.wfile.write(payload)
        elif self.path == "/" + archive.name:
            self.send_response(200)
            self.send_header("Content-Length", str(archive.stat().st_size))
            self.end_headers()
            with archive.open("rb") as src:
                try:
                    if case == "bad-zip":
                        self.wfile.write(bytes([src.read(1)[0] ^ 1]))
                    while block := src.read(256 * 1024):
                        self.wfile.write(block)
                        if case == "cancel":
                            time.sleep(0.05)
                except (ConnectionResetError, ConnectionAbortedError, BrokenPipeError):
                    pass  # Cancellation closes the connection.
        else:
            self.send_error(404)


def check_relaunch(exe, restart):
    """Observe only the production process in our private installation."""
    user = ctypes.windll.user32
    kernel = ctypes.windll.kernel32
    kernel.OpenProcess.restype = wintypes.HANDLE
    callback = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    seen = []

    @callback
    def find(window, _):
        hwnd = wintypes.HWND(window)
        if not user.IsWindowVisible(hwnd):
            return True
        title = ctypes.create_unicode_buffer(256)
        user.GetWindowTextW(hwnd, title, len(title))
        if "Fjordcut" not in title.value:
            return True
        pid = wintypes.DWORD()
        user.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        process = kernel.OpenProcess(0x101000, False, pid.value)  # query + synchronize
        if process:
            handle = wintypes.HANDLE(process)
            buf = ctypes.create_unicode_buffer(32768)
            size = wintypes.DWORD(len(buf))
            if (kernel.QueryFullProcessImageNameW(handle, 0, buf, ctypes.byref(size))
                    and Path(buf.value) == exe and (not restart or "Vestlandet" in title.value)):
                seen.append((hwnd, handle))
                return False
            kernel.CloseHandle(handle)
        return True

    deadline = time.monotonic() + (50 if restart else 5)
    while not seen and time.monotonic() < deadline:
        user.EnumWindows(find, 0)
        time.sleep(0.2)
    if seen:
        hwnd, handle = seen[0]
        try:
            time.sleep(3)
            assert user.PostMessageW(hwnd, 0x0010, 0, 0)  # WM_CLOSE
            assert kernel.WaitForSingleObject(handle, 30000) == 0
        finally:
            kernel.CloseHandle(handle)
    assert bool(seen) == restart, ("Unexpected restart behavior", restart, seen)


def exercise(root, archive, ui_test, case):
    app = root / "Fjordcut"
    exe = app / "Fjordcut.exe"
    readme = app / "README.txt"
    inventory = app / "Fjordcut.files.json"
    before = inventory.read_bytes()
    hashes = json.loads(before)
    sig = archive.with_suffix(".json")
    target = json.loads(json.loads(sig.read_bytes())["signed"])
    project_folder = root / "Prosjekt æøå"
    project_folder.mkdir()
    state = root / "state"
    state.mkdir()
    (state / "preferences.json").write_text('{"english":true,"automatic_updates":false}')
    env = dict(os.environ, FJORDCUT_STATE_DIR=str(state),
               FJORDCUT_CACHE_DIR=str(root / "cache"), FJORDCUT_SMOKE_DIR=str(root))
    subprocess.run([exe, "example", project_folder], env=env, check=True, timeout=60)
    project, = project_folder.glob("*/Vestlandet.fjord")
    original = project.read_bytes()
    user_data = app / "Egen film.fjord"
    user_data.write_bytes(b"untouched")
    shutil.copyfile(ui_test, exe)
    readme.write_bytes(b"old")
    hashes["Fjordcut.exe"] = sha(exe)
    hashes["README.txt"] = sha(readme)
    inventory.write_text(json.dumps(hashes))
    old_list = inventory.read_bytes()
    (root / "update-case").write_text(case)
    assets = [dict(name=f.name, size=f.stat().st_size, state="uploaded") for f in (archive, sig)]
    release = dict(tag_name="v" + target["version"], draft=False, prerelease=False, assets=assets)
    (root / "release.json").write_text(json.dumps([release]))
    with ThreadingHTTPServer(("127.0.0.1", 0), Release) as server:
        server.case = case
        server.archive = archive
        server.requests = []
        (root / "port").write_text(str(server.server_port))
        threading.Thread(target=server.serve_forever, daemon=True).start()
        log = root / "output.log"
        try:
            with log.open("wb") as output:
                proc = subprocess.run([exe, project], stdout=output, stderr=output,
                                      env=env, timeout=240)
            done = root / "done"
            assert proc.returncode == 0 and done.exists() and done.read_text() == case, (
                case, proc.returncode, server.requests, log.read_text(errors="replace")[:1200])
        finally:
            server.shutdown()
        expected = ["/" + sig.name]
        if case != "bad-signature":
            expected.append("/" + archive.name)
        assert server.requests == expected, server.requests
    if case in ("restart", "quit"):
        assert inventory.read_bytes() == before and sha(exe) == json.loads(before)["Fjordcut.exe"]
        check_relaunch(exe, case == "restart")
        for name, digest in json.loads(before).items():
            assert sha(app / name) == digest, name
        data = json.loads(project.read_bytes())
        assert data["revision"] == 2 and "Lagret før oppdatering" in str(data["project"]["markers"])
        positions = json.loads((state / "positions.json").read_bytes())
        assert positions[0]["head"] == 1234 and positions[0]["revision"] == 2, positions
        if case == "restart":
            assert not list(app.glob(".fjordcut-previous-*"))
    else:
        assert project.read_bytes() == original and inventory.read_bytes() == old_list
        assert readme.read_bytes() == b"old" and sha(exe) == hashes["Fjordcut.exe"]
    assert not list(app.glob(".fjordcut-update*"))
    assert user_data.read_bytes() == b"untouched"
    print("Pass:", case, flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("ui_test", type=Path)
    args = parser.parse_args()
    if os.name != "nt" or not __debug__:
        parser.error("Run on Windows with Python assertions enabled")
    with zipfile.ZipFile(args.archive) as archive:
        for case in ("bad-signature", "cancel", "bad-zip", "quit", "restart"):
            with tempfile.TemporaryDirectory(prefix="Fjordcut 日本 ") as folder:
                root = Path(folder).resolve()
                archive.extractall(root)
                exercise(root, args.archive, args.ui_test, case)


if __name__ == "__main__":
    main()
