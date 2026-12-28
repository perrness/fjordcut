"""Plan a stable release, stamp a disposable checkout and publish a verified draft."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import subprocess
import xml.etree.ElementTree as ET

REPO = "perrness/fjordcut"
RELEASES = f"https://github.com/{REPO}/releases"
BUNDLE = "no.fjordcut.editor"
SPARKLE = "{http://www.andymatuschak.org/xml-namespaces/sparkle}"
STABLE = r"(?:0|[1-9][0-9]{0,4})"
SEMVER = rf"{STABLE}\.{STABLE}\.{STABLE}"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def version(value):
    require(re.fullmatch(SEMVER, value), "Enter a stable version such as 0.2.0 without a v prefix")
    parts = tuple(map(int, value.split(".")))
    require(max(parts) <= 65535, "Version exceeds Windows version resource limits")
    return parts


def sha256(path):
    digest = hashlib.sha256()
    with path.open("rb") as data:
        for block in iter(lambda: data.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def packages(v, windows):
    names = [f"Fjordcut-{v}-macOS-arm64.zip", f"Fjordcut-{v}-codec-sources.tar"]
    if windows:
        names += [f"Fjordcut-{v}-Windows-x64.zip", f"Fjordcut-{v}-Windows-codec-sources.tar"]
    return names


def release_files(v, windows):
    names = packages(v, windows) + ["appcast.xml"]
    if windows:
        names.append(f"Fjordcut-{v}-Windows-x64.json")
    return names


def checksums(folder, names):
    return "".join(f"{sha256(folder / name)}  {name}\n" for name in names)


def read_feed(xml, v, size):
    channel, = ET.fromstring(xml).findall("channel")
    item, = channel.findall("item")
    enclosure, = item.findall("enclosure")
    build = item.findtext(SPARKLE + "version", "")
    require(channel.findtext(SPARKLE + "bundleIdentifier") == BUNDLE
            and item.findtext(SPARKLE + "shortVersionString") == v
            and re.fullmatch(r"[1-9][0-9]*", build)
            and enclosure.get("url") == f"{RELEASES}/download/v{v}/Fjordcut-{v}-macOS-arm64.zip"
            and enclosure.get("length") == str(size)
            and enclosure.get(SPARKLE + "edSignature"), "Appcast does not match the Mac release")
    return int(build), enclosure.attrib[SPARKLE + "edSignature"]


def uploaded(release, name):
    matches = [a for a in release["assets"] if a["name"] == name]
    require(len(matches) == 1 and matches[0]["state"] == "uploaded" and matches[0]["size"] > 0,
            f"Missing or incomplete release asset: {name}")
    return matches[0]


def next_build(v, latest, releases, xml):
    current = latest["tag_name"].removeprefix("v")
    require(not latest["draft"] and not latest["prerelease"] and latest["tag_name"] == f"v{current}"
            and version(v) > version(current), "Choose a newer version than the latest stable release")
    for other in releases:
        tag = other["tag_name"]
        require(tag != f"v{v}", f"Release or draft {tag} already exists")
        if not other["draft"] and not other["prerelease"] and re.fullmatch("v" + SEMVER, tag):
            # A rollback of Latest must not allow reuse of a higher Sparkle build.
            require(version(current) >= version(tag[1:]),
                    f"GitHub Latest is older than {tag}. Check the stable releases before publishing")
    require(uploaded(latest, "appcast.xml")["digest"] == "sha256:" + hashlib.sha256(xml).hexdigest(),
            "The published feed changed during the release check")
    size = uploaded(latest, f"Fjordcut-{current}-macOS-arm64.zip")["size"]
    build, _ = read_feed(xml, current, size)
    return build + 1


def stamp(root, v, build):
    """Only change version metadata on the runner. The tag points at the dispatch SHA."""
    version(v)
    plist = root / "assets/Info.plist"
    info = plistlib.loads(plist.read_bytes())
    old = info["CFBundleShortVersionString"]
    require(version(v) >= version(old) and build >= int(info["CFBundleVersion"]) > 0,
            "Cannot roll back the version or build in this checkout")
    edits = {}
    # Keep Cargo formatting, other packages and the plist layout read by build.rs intact.
    for name in ("Cargo.toml", "Cargo.lock"):
        path = root / name
        text = path.read_text()
        entry = f'name = "fjordcut"\nversion = "{old}"'
        require(text.count(entry) == 1, f"Expected one Fjordcut {old} entry in {name}")
        edits[path] = text.replace(entry, f'name = "fjordcut"\nversion = "{v}"')
    text = plist.read_text()
    for key, value in (("CFBundleShortVersionString", v), ("CFBundleVersion", str(build))):
        text, n = re.subn(rf"(<key>{key}</key>\s*<string>)[^<]+", rf"\g<1>{value}", text)
        require(n == 1, f"Expected one {key}")
    edits[plist] = text
    for name in ("THIRD_PARTY.md", "docs/Windows.md", "docs/Windows-Readme.txt"):
        path = root / name
        if path.is_file():
            edits[path] = re.sub(rf"(?<=Fjordcut-){SEMVER}(?=-)", v, path.read_text())
            edits[path] = re.sub(rf"(?<=github\.com/{REPO}/)(releases/tag|releases/download|blob)/v{SEMVER}\b",
                                 rf"\1/v{v}", edits[path])
            if name == "docs/Windows.md":
                # The first Windows packages came from separate release branches.
                edits[path] = re.sub(
                    rf"\[Windows release branch\]\(https://github\.com/{REPO}/tree/release/windows-{SEMVER}\)"
                    rf"(?:\. The original v{SEMVER} tag identifies the Mac build)?",
                    f"[release tag](https://github.com/{REPO}/tree/v{v}). "
                    f"Run `python3 scripts/release.py stamp {v} {build}` in a fresh checkout of that tag before building",
                    edits[path])
    require(f"Fjordcut-{v}-codec-sources.tar" in edits[root / "THIRD_PARTY.md"],
            "Missing corresponding source notice")
    for path, contents in edits.items():
        path.write_text(contents)


def api(path, *options):
    return json.loads(subprocess.check_output(["gh", "api", f"repos/{REPO}/{path}", *options]))


def plan(v, draft_id=None, *, dry_run=False):
    version(v)
    sha = os.environ["GITHUB_SHA"]
    require(os.environ["GITHUB_REPOSITORY"] == REPO and os.environ["GITHUB_REF"] == "refs/heads/main"
            and os.environ["GITHUB_EVENT_NAME"] == "workflow_dispatch"
            and sha == subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip(),
            "Run this workflow manually on the main branch of the upstream repository")
    refs = api(f"git/matching-refs/tags/v{v}")
    for ref in refs:
        if ref["ref"] == f"refs/tags/v{v}":
            require(draft_id is not None and ref["object"]["sha"] == sha, f"Tag v{v} already exists")
    latest = api("releases/latest")
    releases = [r for page in api("releases?per_page=100", "--paginate", "--slurp") for r in page
                if draft_id is None or r["id"] != draft_id]
    asset = uploaded(latest, "appcast.xml")
    xml = subprocess.check_output(["gh", "api", f"repos/{REPO}/releases/assets/{asset['id']}",
                                   "-H", "Accept: application/octet-stream"])
    build = next_build(v, latest, releases, xml)
    # Re-running an old dispatch must not undo code already shipped from a newer main.
    comparison = api(f"compare/{latest['tag_name']}...{sha}?per_page=1")
    require(comparison["status"] in ("ahead", "identical"),
            "The selected commit does not include the latest release. Start a fresh run from main")
    # A build-only rehearsal can run on Mac sources while the port is on its own branch.
    # A partial port always fails. Publishing never opts into this exception.
    windows_files = [Path(p) for p in ("scripts/build-windows.sh", "scripts/package-windows.py",
                                       "src/ui/windows_updates.rs", "src/ui/windows_package.rs")]
    windows = any(p.exists() for p in windows_files)
    if windows:
        require(all(p.is_file() for p in windows_files), "Incomplete Windows builder or signed updater on main")
    elif any(a["name"].endswith("-Windows-x64.json") for r in releases
             if not r["draft"] and not r["prerelease"] for a in r["assets"]):
        reason = "Publishing is blocked until the Windows builder and signed updater are merged into main."
        require(dry_run, reason)
        print(f"::warning::Mac-only dry run. {reason}")
        report(f"**Mac-only dry run.** {reason}")
    return build, windows


def verify_upload(data, v, sha, files, draft):
    require(data["tag_name"] == f"v{v}" and data["target_commitish"] == sha
            and data["draft"] == draft and not data["prerelease"], "Unexpected release or target")
    require(len(data["assets"]) == len(files), "Unexpected number of release assets")
    for path in files:
        asset = uploaded(data, path.name)
        require(asset["size"] == path.stat().st_size and asset["digest"] == "sha256:" + sha256(path),
                f"GitHub received different bytes for {path.name}")


def publish(folder, v, build):
    """Only this step has contents: write. No tag or release is overwritten."""
    expected, windows = plan(v)
    require(expected == build, "The latest release changed during the build. Start a fresh run")
    names = release_files(v, windows)
    files = [folder / name for name in names + ["SHA256SUMS.txt"]]
    require(set(folder.iterdir()) == set(files) and all(
        p.is_file() and not p.is_symlink() and p.stat().st_size > 0 for p in files), "Unexpected release files")
    require(files[-1].read_text() == checksums(folder, names), "Files changed after signing")
    actual, _ = read_feed((folder / "appcast.xml").read_bytes(), v, files[0].stat().st_size)
    require(actual == build, "Wrong Sparkle build")
    sha = os.environ["GITHUB_SHA"]
    tag = f"v{v}"
    subprocess.run(["gh", "release", "create", tag, "--repo", REPO, "--draft", "--target", sha,
                    "--generate-notes", "--title", f"Fjordcut {v}", *files], check=True)
    rid = int(subprocess.check_output(["gh", "release", "view", tag, "--repo", REPO,
                                       "--json", "databaseId", "--jq", ".databaseId"], text=True))
    path = f"releases/{rid}"
    # A local publisher could have released while the large ZIPs were uploading.
    require(plan(v, draft_id=rid) == (build, windows), "Release changed during upload. Left a draft")
    verify_upload(api(path), v, sha, files, draft=True)
    published = api(path, "--method", "PATCH", "-F", "draft=false", "-f", "make_latest=true")
    require(published["id"] == rid == api("releases/latest")["id"], "Release is not latest")
    verify_upload(published, v, sha, files, draft=False)
    report(f"Published [Fjordcut {v}]({RELEASES}/tag/{tag}) from {sha} (Mac build {build})")


def report(message):
    print(message)
    if "GITHUB_STEP_SUMMARY" in os.environ:
        with open(os.environ["GITHUB_STEP_SUMMARY"], "a") as summary:
            print(message, file=summary)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("plan", "stamp", "publish"):
        command = commands.add_parser(name)
        command.add_argument("version")
        if name == "plan":
            command.add_argument("--dry-run", action="store_true")
        else:
            command.add_argument("build", type=int)
    args = parser.parse_args()
    if args.command == "plan":
        build, windows = plan(args.version, dry_run=args.dry_run)
        result = f"version={args.version}\nbuild={build}\nwindows={str(windows).lower()}"
        platforms = "macOS arm64 and Windows x64" if windows else "macOS arm64 only"
        report(f"Building Fjordcut {args.version} from {os.environ['GITHUB_SHA']} for {platforms} "
               f"(Mac build {build})")
        if "GITHUB_OUTPUT" in os.environ:
            with open(os.environ["GITHUB_OUTPUT"], "a") as output:
                print(result, file=output)
    elif args.command == "stamp":
        stamp(Path("."), args.version, args.build)
    else:
        publish(Path("dist/release"), args.version, args.build)


if __name__ == "__main__":
    main()
