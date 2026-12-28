"""Collect notices from the locked, platform-specific crates already on disk."""
import collections
import json
from pathlib import Path
import shutil
import subprocess
import sys


def main(output, platform="aarch64-apple-darwin"):
    data = json.loads(subprocess.check_output([
        "cargo", "metadata", "--offline", "--locked", "--format-version", "1",
        "--filter-platform", platform
    ]))
    names = {node["id"] for node in data["resolve"]["nodes"]}
    supplemental = {
        "https://github.com/emilk/egui", "https://github.com/aclysma/profiling",
        "https://github.com/madsmtm/objc2", "https://github.com/lifthrasiir/hexf",
        "http://github.com/SSheldon/rust-block", "http://github.com/SSheldon/rust-dispatch",
        "https://github.com/SSheldon/malloc_buf",
    }
    # These Windows crates declare the standard license but omit its text
    # from their crate archives. Use the same unmodified text bundled by
    # other locked dependencies, under their original license name.
    standard = {}
    for dep in data["packages"]:
        folder = Path(dep["manifest_path"]).parent
        if dep["name"] == "error-code":
            standard["BSL-1.0"] = folder / "LICENSE"
        if dep["name"] == "anyhow":
            standard["Apache-2.0"] = folder / "LICENSE-APACHE"
    notices = collections.defaultdict(list)
    index = []
    for dep in sorted(data["packages"], key=lambda x: (x["name"], x["version"])):
        if dep["id"] not in names or dep["id"] == data["resolve"]["root"]:
            continue
        name = f'{dep["name"]} {dep["version"]}'
        index.append(f'{name}  {dep["license"]}  {dep["repository"] or ""}')
        folder = Path(dep["manifest_path"]).parent
        files = [p for p in folder.iterdir() if p.is_file() and
                 p.name.lower().startswith(("license", "copying", "copyright", "notice", "unlicense"))]
        if not files and dep["name"] in {
            "clipboard-win", "dasp_sample", "gpu-alloc", "gpu-alloc-types",
            "gpu-descriptor", "gpu-descriptor-types", "spirv",
        }:
            license_id = "BSL-1.0" if dep["name"] == "clipboard-win" else "Apache-2.0"
            if license_id not in dep["license"].split(" OR "):
                raise RuntimeError(f"Unexpected license for {name}")
            text = standard[license_id].read_text("utf-8").strip()
            notices[text].append(f"{name}  {license_id}")
            continue
        if not files and not any((dep["repository"] or "").startswith(url) for url in supplemental):
            raise RuntimeError(f"Check the upstream license text for {name}")
        if dep["name"] == "epaint_default_fonts":
            files.extend((folder / "fonts").glob("*.txt"))
        for f in sorted(files):
            text = f.read_text("utf-8").strip()
            if not text:
                raise RuntimeError(f"Empty notice for {name}")
            notices[text].append(f"{name}  {f.relative_to(folder)}")
    if not index or not notices:
        raise RuntimeError("Missing dependencies")
    output.mkdir(exist_ok=True, parents=True)
    rust = Path(subprocess.check_output(["rustc", "--print", "sysroot"], text=True).strip())
    rust /= "share/doc/rust"
    shutil.copyfile(rust / "COPYRIGHT-library.html", output / "Rust-library.html")
    with (output / "Crates.txt").open("w", encoding="utf-8") as file:
        system = "Windows x64" if "windows" in platform else "Apple Silicon"
        print(f"Fjordcut • Rust dependencies on {system}\n", file=file)
        print(*index, sep="\n", file=file)
        print("\n" + Path("assets/ThirdParty.txt").read_text("utf-8"), file=file)
        for text, origins in notices.items():
            print("\n" + "-" * 72, file=file)
            print(*origins, sep="\n", file=file)
            print("\n" + text, file=file)
    print(f"Collected notices for {len(index)} packages")


if __name__ == "__main__":
    main(Path(sys.argv[1]), *sys.argv[2:])
