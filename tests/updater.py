"""Exercise Sparkle on an isolated .app with a disposable key and loopback feed."""
import http.server
import json
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import sys
import tempfile
import threading
import time
import uuid


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


class Feed(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        name = self.path.removeprefix("/")
        if name not in self.server.files:
            return self.send_error(404)
        data = self.server.files[name]
        self.server.requests.append(name)
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        try:
            for start in range(0, len(data), 65536):
                self.wfile.write(data[start:start + 65536])
                time.sleep(0.03)
        except (BrokenPipeError, ConnectionResetError):
            if self.server.cancel_marker and name.endswith(".zip"):
                self.server.cancel_marker.touch()


def exercise(tmp, server, binary, sparkle, cases):
    prefix = f"http://127.0.0.1:{server.server_port}/"
    # This private key only travels through pipes. The test never uses the Keychain.
    keys = subprocess.check_output(["swift", "-e", """
        import CryptoKit
        import Foundation
        let k = Curve25519.Signing.PrivateKey()
        print(k.publicKey.rawRepresentation.base64EncodedString())
        print(k.rawRepresentation.base64EncodedString())
    """]).splitlines()
    info = plistlib.loads(Path("assets/Info.plist").read_bytes())
    info.update(CFBundleIdentifier="no.fjordcut.updatetest." + uuid.uuid4().hex,
                SUFeedURL=prefix + "appcast.xml", SUPublicEDKey=keys[0].decode(),
                NSAppTransportSecurity={"NSAllowsLocalNetworking": True})
    app = tmp/"Fjordcut.app"
    contents = app/"Contents"
    exe = contents/"MacOS"/"fjordcut"
    exe.parent.mkdir(parents=True)
    shutil.copytree(sparkle/"Sparkle.framework", contents/"Frameworks"/"Sparkle.framework", symlinks=True)
    (contents/"Info.plist").write_bytes(plistlib.dumps(info))
    shutil.copy2(binary, exe)
    run("codesign", "--force", "--sign", "-", app)
    installed = exe.read_bytes()  # codesign seals the executable as part of this bundle.

    # Only a real relaunch of the replacement can create the success marker.
    new = tmp/"next"/app.name
    shutil.copytree(app, new, symlinks=True)
    next_exe = new/"Contents"/"MacOS"/"fjordcut"
    run("clang", "-x", "objective-c", "-framework", "Foundation", "-o", next_exe, "-", input=b"""
        #import <Foundation/Foundation.h>
        int main(void) { @autoreleasepool {
            NSBundle *app = NSBundle.mainBundle;
            NSURL *dir = app.bundleURL.URLByDeletingLastPathComponent;
            NSString *version = [app objectForInfoDictionaryKey:@"CFBundleShortVersionString"];
            return ![version writeToURL:[dir URLByAppendingPathComponent:@"relaunched"]
                atomically:YES encoding:NSUTF8StringEncoding error:NULL];
        }}
    """)
    info.update(CFBundleVersion="987", CFBundleShortVersionString="9.8.7")
    (new/"Contents"/"Info.plist").write_bytes(plistlib.dumps(info))
    run("codesign", "--force", "--sign", "-", new)
    web = tmp/"web"
    web.mkdir()
    archive = web/"Fjordcut-9.8.7-macOS-arm64.zip"
    run("ditto", "-c", "-k", "--norsrc", "--keepParent", new, archive)
    run(sparkle/"bin"/"generate_appcast", "--maximum-deltas", "0", "--ed-key-file", "-",
        "--download-url-prefix", prefix, web, input=keys[1] + b"\n")
    feed = web/"appcast.xml"
    files = {f.name: f.read_bytes() for f in (archive, feed)}
    (tmp/"release.json").write_text(json.dumps(dict(tag_name="v9.8.7", draft=False, prerelease=False,
        assets=[dict(name=k, state="uploaded", size=len(v)) for k, v in files.items()])))
    env = dict(os.environ, FJORDCUT_SMOKE_DIR=str(tmp), FJORDCUT_SMOKE_MODE="updates-install",
               FJORDCUT_STATE_DIR=str(tmp/"state"), FJORDCUT_CACHE_DIR=str(tmp/"cache"),
               FJORDCUT_SMOKE_PORT=str(server.server_port))
    for case in cases:
        server.files = files.copy()
        server.requests = []
        server.cancel_marker = tmp/"cancelled" if case == "cancel" else None
        if case == "bad-feed":
            server.files[feed.name] = files[feed.name].replace(b"<title>", b"<title>Edited ", 1)
            assert files[feed.name] != server.files[feed.name]
        if case == "bad-zip":
            data = files[archive.name]
            server.files[archive.name] = data[:-1] + bytes([data[-1] ^ 1])
        attempt = dict(env, FJORDCUT_SMOKE_CASE=case)
        if case == "wrong-url":
            attempt["FJORDCUT_SMOKE_PORT"] = "1"
        run(exe, env=attempt, timeout=45)
        expected = [feed.name] if case in ("bad-feed", "wrong-url") else [feed.name, archive.name]
        if case == "cancel":
            expected *= 2  # Retry in this same process after the server observed cancellation.
        assert server.requests == expected, server.requests
        if case in ("install", "quit"):
            start = time.monotonic()
            while not exe.exists() or exe.read_bytes() != next_exe.read_bytes():
                assert time.monotonic() - start < 25, "App did not update"
                time.sleep(0.1)
            marker = tmp/"state"/"update-restart.json"
            if case == "install":
                while not (tmp/"relaunched").exists():
                    assert time.monotonic() - start < 25, "App did not restart"
                    time.sleep(0.1)
                assert (tmp/"relaunched").read_text() == "9.8.7"
                version, path = json.loads(marker.read_text())
                assert version == "9.8.7" and Path(path).samefile(tmp/"test.fjord")
                assert json.loads(Path(path).read_text())["project"]["name"] == "Saved on restart"
            else:
                assert not (tmp/"relaunched").exists() and not marker.exists()
        else:
            assert exe.read_bytes() == installed and not (tmp/"relaunched").exists()
        run("codesign", "--verify", "--deep", "--strict", app)
        print(f"Pass: {case}", flush=True)


if __name__ == "__main__":
    sparkle = Path(sys.argv[2]).resolve()
    with tempfile.TemporaryDirectory() as work:
        test = Path(work)/"driver"
        run("clang", "-fobjc-arc", "-fblocks", "-Wall", "-Werror", "-DFC_SPARKLE",
            "-F", sparkle, "-framework", "Sparkle", "-framework", "AppKit", "-rpath", sparkle,
            "tests/update_driver.m", "-o", test)
        run(test)
    with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Feed) as server:
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            for cases in [["bad-feed", "wrong-url", "bad-zip", "cancel", "install"], ["quit"]]:
                with tempfile.TemporaryDirectory() as work:
                    exercise(Path(work), server, Path(sys.argv[1]).resolve(), sparkle, cases)
        finally:
            server.shutdown()
