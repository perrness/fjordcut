"""Package only the explicitly selected binaries, resources, sources and notices."""
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile

import notices
from windows_signing import sha256

TRIPLE = "x86_64-pc-windows-gnullvm"
DLLS = set("""
    advapi32 bcrypt bcryptprimitives combase dwmapi gdi32 imm32 kernel32
    ntdll ole32 oleaut32 shell32 shlwapi user32 userenv uxtheme
""".split())


def check_binary(path):
    data = subprocess.check_output(["llvm-objdump", "-p", path], text=True)
    if "coff-x86-64" not in data:
        raise ValueError(f"Not an x64 PE file: {path.name}")
    imports = re.findall(r"DLL Name:\s+(\S+)", data)
    if not imports:
        raise ValueError(f"No import table in {path.name}")
    for name in imports:
        if not name.lower().startswith("api-ms-win-") and name.lower().removesuffix(".dll") not in DLLS:
            raise ValueError(f"Unexpected import in {path.name}: {name}")


def copy(path, dest):
    if not path.is_file() or path.is_symlink() or path.stat().st_size == 0:
        raise ValueError(f"Invalid input: {path}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    if dest.suffix == ".exe":
        check_binary(path)
    shutil.copyfile(path, dest)


def pack_zip(root, archive):
    with zipfile.ZipFile(archive, "x", compression=zipfile.ZIP_DEFLATED, compresslevel=5) as out:
        for path in sorted(root.rglob("*")):
            if path.is_file():
                out.write(path, path.relative_to(root.parent).as_posix())
    with zipfile.ZipFile(archive) as result:
        broken = result.testzip()
        if broken:
            raise ValueError(f"Bad ZIP entry: {broken}")


def codec_sources(codecs, root, license_dir, archive):
    script = Path("scripts/build-windows-codecs.sh")
    copy(script, root / script.name)
    (root / script.name).chmod(0o755)
    packages = re.findall(r"^source_package \S+ ([0-9a-f]{64}) https://\S+/([^/\s]+)$",
                          script.read_text(), re.MULTILINE)
    if len(packages) != 9:
        raise ValueError("Unexpected set of codec sources")
    for expected, name in packages:
        source = codecs / "sources" / name
        if sha256(source) != expected:
            raise ValueError(f"Wrong SHA-256 for {name}")
        copy(source, root / "sources" / name)
    for path in sorted(license_dir.iterdir()):
        if path.name not in ("Crates.txt", "Rust-library.html") and not path.name.startswith(
                ("Whisper-", "whisper.cpp-", "Silero-", "NotoSans")):
            copy(path, root / "licenses" / path.name)
    copy(Path("THIRD_PARTY.md"), root / "THIRD_PARTY.md")
    copy(Path("docs/Windows.md"), root / "Windows.md")
    with tarfile.open(archive, "x") as out:
        for path in sorted(root.rglob("*")):
            if path.is_file():
                info = out.gettarinfo(str(path), path.relative_to(root.parent).as_posix())
                info.uid = info.gid = 0
                info.uname = info.gname = ""
                info.mode = 0o755 if path.name == script.name else 0o644
                with path.open("rb") as f:
                    out.addfile(info, f)


def package(target, codecs, base, work):
    app = work / "Fjordcut"
    speech = target / "fjord-speech"
    llvm = Path(shutil.which("x86_64-w64-mingw32-clang")).parent.parent
    resources = app / "Resources"
    licenses = app / "Licenses"
    exe = target / TRIPLE / "release" / "fjordcut.exe"
    version = re.search(r'^version = "([0-9.]+)"', Path("Cargo.toml").read_text(), re.MULTILINE)[1]
    prefix = f"Fjordcut-{version}-Windows"
    actual = subprocess.check_output(["wine", exe, "--version"], text=True, timeout=90).strip()
    if actual != f"Fjordcut {version}":
        raise ValueError(f"Wrong binary version: {actual}")
    copy(exe, app / "Fjordcut.exe")
    font = "NotoSansCJKsc-Regular.otf"
    copy(target / "windows-fonts" / font, resources / "Fonts" / font)
    copy(target / "windows-fonts/NotoSansCJK-LICENSE.txt", licenses / "NotoSansCJK-LICENSE.txt")
    for filename in ("ffmpeg.exe", "ffprobe.exe"):
        copy(codecs / filename, app / "bin" / filename)
    for filename in ("whisper-cli.exe", "whisper-avx2.exe"):
        copy(speech / filename, app / "bin" / filename)
    for filename in ("ggml-large-v3-turbo-q5_0.bin", "ggml-silero-v6.2.0.bin"):
        copy(speech / filename, resources / "Speech" / filename)
    for filename in ("Sognefjorden.mp4", "Elva.mp4", "Naustet.mp4", "Fossen.mp4",
                     "Utsikten.mp4", "Etterglod.mp3", "Fossefall.mp3"):
        copy(target / "fjord-example" / filename, resources / "Example" / filename)
    for name in ("Whisper", "whisper.cpp", "Silero"):
        copy(speech / f"{name}-LICENSE.txt", licenses / f"{name}-LICENSE.txt")
    for name in ("FFmpeg-GPL-2.txt", "FFmpeg-LGPL-2.1.txt", "FFmpeg-LICENSE.md",
                 "LAME-COPYING.txt", "LAME-LICENSE.txt", "Opus-COPYING.txt",
                 "SVT-AV1-LICENSE-BSD2.md", "SVT-AV1-LICENSE.md", "SVT-AV1-PATENTS.md",
                 "dav1d-COPYING.txt", "libvpx-LICENSE.txt", "libvpx-PATENTS.txt",
                 "x264-COPYING.txt", "x265-COPYING.txt", "zlib-LICENSE.txt"):
        copy(codecs / "licenses" / name, licenses / name)
    copy(llvm / "LICENSE.TXT", licenses / "LLVM.txt")
    for name in ("COPYING.MinGW-w64-runtime.txt", "COPYING.MinGW-w64.txt", "COPYING.winpthreads.txt"):
        copy(llvm / "x86_64-w64-mingw32/share/mingw32" / name, licenses / name)
    config = subprocess.check_output(["wine", codecs / "ffmpeg.exe", "-L"],
                                     stderr=subprocess.STDOUT, timeout=90)
    for flag in (b"ffmpeg version 9.1 ", b"--enable-libx264", b"--enable-libx265",
                 b"--disable-nonfree", b"--disable-network", b"--enable-gpl"):
        if flag not in config:
            raise ValueError(f"Missing FFmpeg option {flag}")
    hevc = subprocess.check_output(["wine", codecs / "ffmpeg.exe", "-hide_banner", "-h", "encoder=libx265"],
                                   stderr=subprocess.STDOUT, timeout=90)
    if b"yuv420p10le" not in hevc:
        raise ValueError("HEVC Main 10 encoder missing")
    (licenses / "FFmpeg.txt").write_bytes(config)
    notices.main(licenses, TRIPLE)
    for filename in ("LICENSE", "THIRD_PARTY.md"):
        copy(Path(filename), app / filename)
    copy(Path("docs/Windows-Readme.txt"), app / "README.txt")
    # The updater may replace these exact files. Preserve unrelated files
    # in the portable folder and refuse to overwrite locally modified ones.
    inventory = {f.relative_to(app).as_posix(): sha256(f)
                 for f in sorted(app.rglob("*")) if f.is_file()}
    (app / "Fjordcut.files.json").write_text(json.dumps(inventory, sort_keys=True),
                                             encoding="utf-8")
    zip_path = work / f"{prefix}-x64.zip"
    tar_path = work / f"{prefix}-codec-sources.tar"
    codec_sources(codecs, work / tar_path.stem, licenses, tar_path)
    pack_zip(app, zip_path)
    sums = work / f"{prefix}-SHA256SUMS.txt"
    sums.write_text("".join(f"{sha256(path)}  {path.name}\n" for path in (zip_path, tar_path)))
    # A new ZIP invalidates any prior record, even at the same version.
    (base / zip_path.with_suffix(".json").name).unlink(missing_ok=True)
    for path in (zip_path, tar_path, sums):
        os.replace(path, base / path.name)
    print((base / sums.name).read_text(), end="")


if __name__ == "__main__":
    dest = Path("dist/release")
    dest.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=dest) as work:
        package(Path(sys.argv[1]), Path(sys.argv[2]), dest, Path(work))
