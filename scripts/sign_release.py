"""Sign verified packages with Sparkle. Never run any of the packaged programs here."""
import argparse
import base64
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import stat
import subprocess
import tempfile
import zipfile

from release import (BUNDLE, RELEASES, checksums, packages, read_feed, release_files,
                     require, sha256, version)


def check_identity(info):
    require(info["CFBundleIdentifier"] == BUNDLE
            and info["SUFeedURL"] == f"{RELEASES}/latest/download/appcast.xml"
            and info["SURequireSignedFeed"] and info["SURequireFeedBundleIdentifier"]
            and info["SUVerifyUpdateBeforeExtraction"] and not info["SUAllowsKeyRotationBeforeExtraction"],
            "The packaged update settings changed")


def signer(sparkle, public_key, secret):
    # A successful --verify using the same secret alone would accept the wrong key.
    if secret is None:
        args = ["--account", BUNDLE]
        key = subprocess.check_output([sparkle / "bin/generate_keys", *args, "-p"], text=True)
        require(key.strip() == public_key, "The publisher's Keychain does not match SUPublicEDKey")
    else:
        require(secret and len(base64.b64decode(secret, validate=True)) in (32, 96),
                "Set SPARKLE_PRIVATE_KEY in the release environment to the existing Sparkle export")
        args = ["--ed-key-file", "-"]

    def run(tool, *options):
        return subprocess.check_output([sparkle / "bin" / tool, *args, *options],
                                       input=secret, text=True).strip()

    if secret is not None:
        # Verify a short challenge with the embedded public key, also for legacy Sparkle exports.
        with tempfile.TemporaryDirectory() as tmp:
            probe = Path(tmp) / "key-check.bin"
            probe.write_bytes(b"Fjordcut update signing key check")
            signature = run("sign_update", "-p", probe)
            subprocess.run(["swift", "-e", """
                import CryptoKit
                import Foundation
                let args = CommandLine.arguments
                let key = try Curve25519.Signing.PublicKey(rawRepresentation: Data(base64Encoded: args[1])!)
                let message = try Data(contentsOf: URL(fileURLWithPath: args[3]))
                guard key.isValidSignature(Data(base64Encoded: args[2])!, for: message) else {
                    print("SPARKLE_PRIVATE_KEY does not match SUPublicEDKey")
                    exit(1)
                }
            """, public_key, signature, probe], check=True)
    return run


def valid_windows_name(name):
    if len(name) > 180:
        return False
    if name in {"Fjordcut.exe", "LICENSE", "README.txt", "THIRD_PARTY.md"}:
        return True
    if not name.startswith(("bin/", "Resources/", "Licenses/")):
        return False
    for part in name.split("/"):
        if not re.fullmatch(r"[a-zA-Z0-9_-][a-zA-Z0-9_.-]*", part) or part.endswith("."):
            return False
        if re.fullmatch(r"NUL|CON|PRN|AUX|COM[0-9]|LPT[0-9]", part.split(".")[0].upper()):
            return False
    return True


def check_windows_package(archive):
    # Mirror the portable updater's file requirements before signing the archive.
    require(0 < archive.stat().st_size <= 2 * 1024**3, "Windows ZIP exceeds the updater limit")
    required = {"Fjordcut.exe", "bin/ffmpeg.exe", "bin/ffprobe.exe", "bin/whisper-cli.exe",
                "bin/whisper-avx2.exe", "Resources/Fonts/NotoSansCJKsc-Regular.otf",
                "Resources/Speech/ggml-large-v3-turbo-q5_0.bin", "Resources/Speech/ggml-silero-v6.2.0.bin"}
    with zipfile.ZipFile(archive) as package:
        files = package.infolist()
        index = "Fjordcut/Fjordcut.files.json"
        require(1 <= len(files) <= 512 and sum(f.file_size for f in files) <= 4 * 1024**3
                and len({f.filename.lower() for f in files}) == len(files)
                and all(f.file_size > 0 and not stat.S_ISLNK(f.external_attr >> 16) for f in files),
                "Invalid Windows update archive")
        require(index in package.namelist() and package.getinfo(index).file_size <= 256 * 1024,
                "Missing or oversized Windows update inventory")
        inventory = json.loads(package.read(index))
        require(required <= inventory.keys() and "Fjordcut.files.json" not in inventory
                and len(files) == len(inventory) + 1, "Incomplete Windows update inventory")
        for name, digest in inventory.items():
            require(valid_windows_name(name), "Invalid Windows inventory path")
            with package.open(f"Fjordcut/{name}") as entry:
                require(hashlib.file_digest(entry, "sha256").hexdigest() == digest,
                        f"Windows inventory mismatch: {name}")


def sign_windows(tool, archive, v, scratch):
    check_windows_package(archive)
    payload = json.dumps(dict(product=f"{BUNDLE}/windows-x64/v1", version=v,
                              bytes=archive.stat().st_size, sha256=sha256(archive)),
                         sort_keys=True, separators=(",", ":"))
    record = scratch / "windows-release.bin"
    record.write_bytes(payload.encode("utf-8"))
    signature = tool("sign_update", "-p", record)
    tool("sign_update", "--verify", record, signature)
    require(record.read_bytes() == payload.encode("utf-8"), "Windows record changed during signing")
    archive.with_suffix(".json").write_text(json.dumps(dict(signed=payload, signature=signature)) + "\n")


def sign(folder, info, sparkle, windows, secret):
    check_identity(info)
    v = info["CFBundleShortVersionString"]
    version(v)
    names = packages(v, windows)
    if secret is not None:
        require({p.name for p in folder.iterdir()} == set(names), "Unexpected or missing candidate files")
    for name in names:
        path = folder / name
        require(path.is_file() and not path.is_symlink() and path.stat().st_size > 0, f"Invalid {name}")
    archive = folder / names[0]
    with zipfile.ZipFile(archive) as package:
        require(plistlib.loads(package.read("Fjordcut.app/Contents/Info.plist")) == info,
                "Archived Info.plist differs from the release checkout")
    tool = signer(sparkle, info["SUPublicEDKey"], secret)
    # Scan a fresh directory containing only this Mac ZIP. Never sign stale local releases.
    with tempfile.TemporaryDirectory(dir=folder) as work:
        scratch = Path(work)
        os.link(archive, scratch / archive.name)
        tool("generate_appcast", "--maximum-deltas", "0", "--download-url-prefix",
             f"{RELEASES}/download/v{v}/", scratch)
        feed = scratch / "appcast.xml"
        tool("sign_update", "--verify", feed)
        build, signature = read_feed(feed.read_bytes(), v, archive.stat().st_size)
        require(str(build) == info["CFBundleVersion"], "Appcast build differs from the bundle")
        tool("sign_update", "--verify", archive, signature)
        if windows:
            sign_windows(tool, folder / names[2], v, scratch)
        feed.rename(folder / "appcast.xml")
    (folder / "SHA256SUMS.txt").write_text(checksums(folder, release_files(v, windows)))
    print(f"Signed and verified Fjordcut {v} (Mac build {build}, Windows: {windows})")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--keychain", action="store_true", help="Use the local publisher's Keychain")
    parser.add_argument("--windows", action="store_true")
    parser.add_argument("sparkle", type=Path)
    parser.add_argument("folder", type=Path)
    parser.add_argument("plist", type=Path)
    args = parser.parse_args()
    key = os.environ.pop("SPARKLE_PRIVATE_KEY", "").strip()
    sign(args.folder, plistlib.loads(args.plist.read_bytes()), args.sparkle, args.windows,
         None if args.keychain else key)
