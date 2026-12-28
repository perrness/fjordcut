"""Exercise the protected job with a disposable key and tiny archives on macOS."""
import hashlib
import json
import os
from pathlib import Path
import plistlib
import subprocess
import sys
import tempfile
import zipfile


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def windows_fixture(archive, *, missing=None, corrupt=False, extra=()):
    required = ("Fjordcut.exe", "bin/ffmpeg.exe", "bin/ffprobe.exe", "bin/whisper-cli.exe",
                "bin/whisper-avx2.exe", "Resources/Fonts/NotoSansCJKsc-Regular.otf",
                "Resources/Speech/ggml-large-v3-turbo-q5_0.bin", "Resources/Speech/ggml-silero-v6.2.0.bin")
    with zipfile.ZipFile(archive, "w") as package:
        inventory = {}
        for name in required + extra:
            if name != missing:
                inventory[name] = hashlib.sha256(b"fixture").hexdigest()
                package.writestr("Fjordcut/" + name, b"changed" if corrupt else b"fixture")
        package.writestr("Fjordcut/Fjordcut.files.json", json.dumps(inventory))


def exercise(root, sparkle):
    public, secret, other = subprocess.check_output(["swift", "-e", """
        import CryptoKit
        import Foundation
        let key = Curve25519.Signing.PrivateKey()
        print(key.publicKey.rawRepresentation.base64EncodedString())
        print(key.rawRepresentation.base64EncodedString())
        print(Curve25519.Signing.PrivateKey().rawRepresentation.base64EncodedString())
    """], text=True).splitlines()
    app = root / "Fjordcut.app"
    contents = app / "Contents"
    binary = contents / "MacOS/fjordcut"
    binary.parent.mkdir(parents=True)
    run("clang", "-x", "c", "-o", binary, "-", input=b"int main(void) { return 0; }")
    info = plistlib.loads(Path("assets/Info.plist").read_bytes())
    info.update(SUPublicEDKey=public, CFBundleVersion="42", CFBundleShortVersionString="1.2.3")
    plist = contents / "Info.plist"
    plist.write_bytes(plistlib.dumps(info))
    run("codesign", "--force", "--sign", "-", app)
    folder = root / "release"
    folder.mkdir()
    mac = folder / "Fjordcut-1.2.3-macOS-arm64.zip"
    windows = folder / "Fjordcut-1.2.3-Windows-x64.zip"
    run("ditto", "-c", "-k", "--norsrc", "--keepParent", app, mac)
    windows_fixture(windows)
    for name in ("Fjordcut-1.2.3-codec-sources.tar", "Fjordcut-1.2.3-Windows-codec-sources.tar"):
        (folder / name).write_bytes(b"fixture")
    command = [sys.executable, "scripts/sign_release.py", "--windows", sparkle, folder, plist]
    wrong = subprocess.run(command, env=dict(os.environ, SPARKLE_PRIVATE_KEY=other), capture_output=True)
    assert other.encode() not in wrong.stdout + wrong.stderr
    assert wrong.returncode != 0 and b"does not match SUPublicEDKey" in wrong.stdout
    assert not (folder / "appcast.xml").exists() and not windows.with_suffix(".json").exists()
    env = dict(os.environ, SPARKLE_PRIVATE_KEY=secret)
    result = subprocess.run(command, env=env, capture_output=True)
    assert secret.encode() not in result.stdout + result.stderr
    if result.returncode:
        sys.stderr.buffer.write(result.stderr)
        result.check_returncode()
    run("shasum", "-a", "256", "--check", "SHA256SUMS.txt", cwd=folder)
    assert len((folder / "SHA256SUMS.txt").read_text().splitlines()) == 6
    record = json.loads(windows.with_suffix(".json").read_bytes())
    # Verify the Windows signature with the public key alone, independently of Sparkle.
    run("swift", "-e", """
        import CryptoKit
        import Foundation
        let args = CommandLine.arguments
        let key = try Curve25519.Signing.PublicKey(rawRepresentation: Data(base64Encoded: args[1])!)
        guard key.isValidSignature(Data(base64Encoded: args[2])!, for: Data(args[3].utf8)) else { exit(1) }
    """, public, record["signature"], record["signed"])
    feed = folder / "appcast.xml"
    assert "sparkle-signatures:" in feed.read_text()
    feed.write_bytes(feed.read_bytes().replace(b"1.2.3", b"1.2.4"))
    altered = subprocess.run([sparkle / "bin/sign_update", "--ed-key-file", "-", "--verify", feed],
                             input=secret.encode(), capture_output=True)
    assert altered.returncode != 0
    print("Pass: signed appcast, Mac ZIP, Windows record, checksums and tamper rejection")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as directory:
        exercise(Path(directory), Path(sys.argv[1]).resolve())
