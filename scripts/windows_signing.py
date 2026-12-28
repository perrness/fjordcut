"""Sign the Windows release record on the same publishing Mac as Sparkle."""
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import subprocess
import sys
import tempfile


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as src:
        for block in iter(lambda: src.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def sign(sparkle):
    info = plistlib.loads(Path("assets/Info.plist").read_bytes())
    version = re.search(r'^version = "([0-9.]+)"', Path("Cargo.toml").read_text(), re.MULTILINE)[1]
    if version != info["CFBundleShortVersionString"]:
        raise ValueError("Update the package version and Info.plist together")
    account = ["--account", "no.fjordcut.editor"]
    key = subprocess.check_output([sparkle / "bin/generate_keys", *account, "-p"], text=True)
    if key.strip() != info["SUPublicEDKey"]:
        raise ValueError("The publisher's Keychain does not match the embedded update key")
    out = Path("dist/release")
    prefix = f"Fjordcut-{version}-Windows"
    archive = out / f"{prefix}-x64.zip"
    target = archive.with_suffix(".json")
    sources = out / f"{prefix}-codec-sources.tar"
    checksums = out / f"{prefix}-SHA256SUMS.txt"
    sha = sha256(archive)
    base = f"{sha}  {archive.name}\n{sha256(sources)}  {sources.name}\n"
    if not checksums.read_text().startswith(base):
        raise ValueError("The packaged archives changed before signing")
    data = dict(product="no.fjordcut.editor/windows-x64/v1", version=version,
                bytes=archive.stat().st_size, sha256=sha)
    payload = json.dumps(data, separators=(",", ":"), sort_keys=True)
    with tempfile.TemporaryDirectory(dir=out) as scratch:
        record = Path(scratch) / "windows-release.bin"
        record.write_bytes(payload.encode("utf-8"))
        tool = [sparkle / "bin/sign_update", *account]
        signature = subprocess.check_output([*tool, "-p", record], text=True).strip()
        subprocess.run([*tool, "--verify", record, signature], check=True)
        if record.read_bytes() != payload.encode("utf-8"):
            raise ValueError("The signer changed the Windows release record")
        envelope = Path(scratch) / target.name
        envelope.write_text(json.dumps(dict(signed=payload, signature=signature)) + "\n",
                            encoding="utf-8")
        sums = Path(scratch) / checksums.name
        sums.write_text(f"{base}{sha256(envelope)}  {target.name}\n")
        os.replace(envelope, target)
        os.replace(sums, checksums)
    print(f"Signed and verified {target.name}")


if __name__ == "__main__":
    sign(Path(sys.argv[1]))
