"""Reuse only the standalone codecs and corresponding sources from a pinned release."""
import argparse
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile
import zipfile

from release import REPO, packages, require, sha256


# Built from 1d8cf40312368f190f01c46d28c2f1c0922accab. Update these together
# only after a release built from source. Never trust checksums from the download.
VERSION = "0.2.0"
INPUTS = {
    "setup-release-tools.sh": "0a32dab34bdc9b52efcfa5e2641f4dbe1eef052f76f4c72143ffed8df793f472",
    "build-codecs.sh": "3ab170b691468fd51992b2bf256f26c4cf1da3fa749df5a520e5ddf151cd2761",
    "build-windows-codecs.sh": "98391117ac2fcb4b782fd2656d3ddfbd346ac57626dab08b38138b46ccd8f11d",
}
DIGESTS = {
    "Fjordcut-0.2.0-macOS-arm64.zip": "be35dacb2b84b08a0d70b03b375182bfaeaef85cbad59ca9e42b56fe9f157b5b",
    "Fjordcut-0.2.0-codec-sources.tar": "2e9231a743acdf91b4128a44cb429afa25fe898ff01ec9a728c0148fb8ec1cca",
    "Fjordcut-0.2.0-Windows-x64.zip": "502f992be6a5ae6cb983ca4e9a9b90daab41118706d550eb5d4f614e0ec3a6d6",
    "Fjordcut-0.2.0-Windows-codec-sources.tar": "bcf8577ce311a8515be7a0b19ada09ce8a3b2a1c70e4dcc90279d5377c5c41df",
}


def restore(windows):
    script = "build-windows-codecs.sh" if windows else "build-codecs.sh"
    if any(sha256(Path("scripts", name)) != INPUTS[name] for name in (script, "setup-release-tools.sh")):
        print("Codec build inputs changed. Building from source.")
        return False

    dest = Path("target/distribute-windows" if windows else "target/distribute")
    dest.parent.mkdir(exist_ok=True)
    archive, sources = packages(VERSION, windows)[-2:]
    with tempfile.TemporaryDirectory(dir=dest.parent) as tmp:
        folder = Path(tmp)
        try:
            subprocess.run(["gh", "release", "download", f"v{VERSION}", "--repo", REPO,
                            "--pattern", archive, "--pattern", sources, "--dir", folder],
                           check=True, timeout=180)
        except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
            print("::warning::Pinned codec release unavailable. Building from source.")
            return False
        for name in (archive, sources):
            if not (folder / name).is_file():
                print(f"::warning::Missing {name}. Building from source.")
                return False
            require(sha256(folder / name) == DIGESTS[name], f"Wrong SHA-256 for {name}")

        # Stage both halves before making the directory visible to the builder.
        stage = folder / "codecs"
        stage.mkdir()
        with tarfile.open(folder / sources) as bundle:
            root = Path(sources).stem
            require(bundle.extractfile(f"{root}/{script}").read() == Path("scripts", script).read_bytes(),
                    "Codec source archive does not match the build script")
            for member in bundle:
                parts = Path(member.name).parts
                if member.isfile() and len(parts) == 3 and parts[0] == root and parts[1] in ("sources", "licenses"):
                    path = stage / parts[1] / parts[2]
                    path.parent.mkdir(exist_ok=True)
                    with bundle.extractfile(member) as src, path.open("xb") as out:
                        shutil.copyfileobj(src, out)
        prefix = "Fjordcut/bin/" if windows else "Fjordcut.app/Contents/MacOS/"
        with zipfile.ZipFile(folder / archive) as package:
            for name in (("ffmpeg.exe", "ffprobe.exe") if windows else ("ffmpeg",)):
                with package.open(prefix + name) as src, (stage / name).open("xb") as out:
                    shutil.copyfileobj(src, out)
                (stage / name).chmod(0o755)
        stage.rename(dest)
    print(f"Reused verified codecs from {archive} and {sources}")
    return True


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--windows", action="store_true")
    restore(parser.parse_args().windows)
