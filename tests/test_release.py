"""Offline checks for the manual release workflow. No GitHub writes or real keys."""
from contextlib import chdir, redirect_stdout
import hashlib
import io
import json
import os
from pathlib import Path
import plistlib
import subprocess
import sys
import tarfile
import tempfile
import unittest
import zipfile
from unittest import mock

from release_signing import windows_fixture

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import release
import release_codecs
import sign_release


class VersionTests(unittest.TestCase):
    def test_only_stable_versions(self):
        self.assertGreater(release.version("0.10.0"), release.version("0.9.12"))
        for value in ("01.2.3", "1.2", "v1.2.3", "1.2.3-beta", "1.2.3+dev",
                      "1.2.3\nbuild=99", "1.2.3; echo unsafe", "1.2.65536"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                release.version(value)

    def test_stamp_changes_only_fjordcut_and_preserves_the_update_identity(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "assets").mkdir()
            original = plistlib.loads((ROOT / "assets/Info.plist").read_bytes())
            old = original["CFBundleShortVersionString"]
            for name in ("Cargo.toml", "Cargo.lock", "assets/Info.plist", "THIRD_PARTY.md"):
                (root / name).write_bytes((ROOT / name).read_bytes())
            (root / "docs").mkdir()
            windows = root / "docs/Windows.md"
            windows.write_text(
                (ROOT / "docs/Windows.md").read_text() + "\n"
                "From 0.1.6, choose Update available.\n"
                "https://github.com/perrness/fjordcut/releases/download/v0.1.6/"
                "Fjordcut-0.1.6-Windows-codec-sources.tar\n")
            other = f'\n[[package]]\nname = "other"\nversion = "{old}"\n'
            with (root / "Cargo.lock").open("a") as lock:
                lock.write(other)
            build = int(original["CFBundleVersion"]) + 1
            release.stamp(root, "65535.65535.65535", build)
            for name in ("Cargo.toml", "Cargo.lock"):
                self.assertIn('name = "fjordcut"\nversion = "65535.65535.65535"', (root / name).read_text())
            self.assertTrue((root / "Cargo.lock").read_text().endswith(other))
            expected = dict(original, CFBundleShortVersionString="65535.65535.65535", CFBundleVersion=str(build))
            self.assertEqual(plistlib.loads((root / "assets/Info.plist").read_bytes()), expected)
            self.assertIn("Fjordcut-65535.65535.65535-codec-sources.tar", (root / "THIRD_PARTY.md").read_text())
            self.assertIn("releases/tag/v65535.65535.65535", (root / "THIRD_PARTY.md").read_text())
            notice = windows.read_text()
            self.assertIn("github.com/perrness/fjordcut/tree/v65535.65535.65535", notice)
            self.assertIn(f"scripts/release.py stamp 65535.65535.65535 {build}", notice)
            self.assertNotIn("For the original Windows packages", notice)
            self.assertEqual(notice.count("scripts/release.py stamp "), 1)
            self.assertIn("From 0.1.6, choose Update available.", notice)
            self.assertIn("v65535.65535.65535/Fjordcut-65535.65535.65535-Windows-codec-sources.tar", notice)
            release.stamp(root, "65535.65535.65535", build)
            self.assertEqual(windows.read_text(), notice)


def feed(v="0.1.5", build=6, size=11):
    return f"""<rss xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
    <channel><sparkle:bundleIdentifier>no.fjordcut.editor</sparkle:bundleIdentifier>
    <item><sparkle:shortVersionString>{v}</sparkle:shortVersionString>
    <sparkle:version>{build}</sparkle:version>
    <enclosure length="{size}" sparkle:edSignature="test"
       url="https://github.com/perrness/fjordcut/releases/download/v{v}/Fjordcut-{v}-macOS-arm64.zip"/>
    </item></channel></rss>""".encode()


def asset(name, data):
    return dict(name=name, state="uploaded", size=len(data),
                digest="sha256:" + hashlib.sha256(data).hexdigest())


class PlanTests(unittest.TestCase):
    def setUp(self):
        self.latest = dict(tag_name="v0.1.5", draft=False, prerelease=False, assets=[
            dict(asset("appcast.xml", feed()), id=123), asset("Fjordcut-0.1.5-macOS-arm64.zip", b"a" * 11)])

    def test_build_number_follows_the_published_feed_across_version_jumps(self):
        self.assertEqual(release.next_build("0.3.0", self.latest, [self.latest], feed()), 7)
        for v in ("0.1.4", "0.1.5"):
            with self.assertRaises(ValueError):
                release.next_build(v, self.latest, [self.latest], feed())

    def test_reject_later_stable_release_and_colliding_draft(self):
        for other in (dict(tag_name="v0.4.0", draft=False, prerelease=False),
                      dict(tag_name="v0.3.0", draft=True, prerelease=False)):
            with self.assertRaises(ValueError):
                release.next_build("0.3.0", self.latest, [other], feed())

    def test_latest_rollback_cannot_reuse_a_published_sparkle_build(self):
        newer = dict(tag_name="v0.1.6", draft=False, prerelease=False,
                     assets=[asset("appcast.xml", feed("0.1.6", 7))])
        # v0.1.5 is still marked Latest with build 6. Build 7 has already shipped.
        with self.assertRaisesRegex(ValueError, "Latest"):
            release.next_build("0.1.7", self.latest, [newer, self.latest], feed())
        for release_type in (dict(draft=True), dict(prerelease=True)):
            self.assertEqual(release.next_build("0.1.7", self.latest,
                             [dict(newer, **release_type), self.latest], feed()), 7)

    def test_feed_and_asset_must_describe_the_same_update(self):
        for xml in (feed("0.1.4"), feed(size=10), feed().replace(b"/v0.1.5/", b"/latest/"),
                    feed().replace(b"no.fjordcut.editor", b"other"), feed(build=0)):
            with self.subTest(xml=xml), self.assertRaises(ValueError):
                release.read_feed(xml, "0.1.5", 11)

    def test_wrong_event_branch_repo_or_checkout_cannot_use_github(self):
        valid = dict(GITHUB_REPOSITORY="perrness/fjordcut", GITHUB_EVENT_NAME="workflow_dispatch",
                     GITHUB_REF="refs/heads/main", GITHUB_SHA="a" * 40)
        for field, bad in (("GITHUB_REPOSITORY", "other/fjordcut"), ("GITHUB_EVENT_NAME", "push"),
                           ("GITHUB_REF", "refs/heads/feature"), ("GITHUB_SHA", "b" * 40)):
            with self.subTest(field=field), mock.patch.dict(os.environ, {**valid, field: bad}), \
                    mock.patch("subprocess.check_output", return_value="a" * 40), \
                    mock.patch.object(release, "api") as api, self.assertRaises(ValueError):
                release.plan("0.3.0")
            api.assert_not_called()

    def test_windows_rollout_never_silently_drops_a_signed_platform(self):
        env = dict(GITHUB_REPOSITORY="perrness/fjordcut", GITHUB_EVENT_NAME="workflow_dispatch",
                   GITHUB_REF="refs/heads/main", GITHUB_SHA="a" * 40)
        port = ["build-windows.sh", "package-windows.py", "windows_updates.rs", "windows_package.rs"]
        for signed, present, expected in ((False, [], False), (False, port[:1], None), (False, port, True),
                                          (True, [], None), (True, port[:1], None), (True, port, True)):
            previous = dict(tag_name="v0.1.4", draft=False, prerelease=False,
                            assets=[asset("Fjordcut-0.1.4-Windows-x64." + ("json" if signed else "zip"), b"data")])
            with self.subTest(signed=signed, present=present), mock.patch.dict(os.environ, env), \
                    mock.patch("subprocess.check_output", side_effect=["a" * 40, feed()]), \
                    mock.patch.object(release, "api", side_effect=[[], self.latest, [[self.latest, previous]],
                                                                  dict(status="ahead")]), \
                    mock.patch.object(Path, "exists", autospec=True, side_effect=lambda p: p.name in present), \
                    mock.patch.object(Path, "is_file", autospec=True, side_effect=lambda p: p.name in present):
                if expected is not None:
                    self.assertEqual(release.plan("0.3.0"), (7, expected))
                else:
                    with self.assertRaisesRegex(ValueError, "Windows"):
                        release.plan("0.3.0")

    def test_dry_run_can_rehearse_mac_without_hiding_a_partial_windows_port(self):
        self.latest["assets"].append(asset("Fjordcut-0.1.5-Windows-x64.json", b"signed"))
        with tempfile.TemporaryDirectory() as tmp, chdir(tmp):
            output = Path("output")
            summary = Path("summary")
            env = dict(GITHUB_REPOSITORY="perrness/fjordcut", GITHUB_EVENT_NAME="workflow_dispatch",
                       GITHUB_REF="refs/heads/main", GITHUB_SHA="a" * 40,
                       GITHUB_OUTPUT=str(output), GITHUB_STEP_SUMMARY=str(summary))
            for partial in (False, True):
                if partial:
                    Path("scripts").mkdir()
                    Path("scripts/build-windows.sh").touch()
                with self.subTest(partial=partial), mock.patch.dict(os.environ, env), \
                        mock.patch.object(sys, "argv", ["release.py", "plan", "0.2.0", "--dry-run"]), \
                        mock.patch("subprocess.check_output", side_effect=["a" * 40, feed()]), \
                        mock.patch.object(release, "api", side_effect=[[], self.latest, [[self.latest]],
                                                                     dict(status="ahead")]), \
                        redirect_stdout(io.StringIO()) as log:
                    if partial:
                        with self.assertRaisesRegex(ValueError, "Windows"):
                            release.main()
                    else:
                        release.main()
                        self.assertIn("windows=false", output.read_text())
                        self.assertIn("Publishing is blocked", summary.read_text())
                        self.assertIn("::warning::", log.getvalue())

    def test_an_old_dispatch_cannot_replace_newer_code(self):
        env = dict(GITHUB_REPOSITORY="perrness/fjordcut", GITHUB_EVENT_NAME="workflow_dispatch",
                   GITHUB_REF="refs/heads/main", GITHUB_SHA="a" * 40)
        with mock.patch.dict(os.environ, env), mock.patch("subprocess.check_output",
                side_effect=["a" * 40, feed()]), mock.patch.object(release, "api",
                side_effect=[[], self.latest, [[self.latest]], dict(status="behind")]):
            with self.assertRaisesRegex(ValueError, "latest release"):
                release.plan("0.3.0")


class CodecTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(chdir(self.enterContext(tempfile.TemporaryDirectory())))
        self.enterContext(redirect_stdout(io.StringIO()))
        Path("scripts").mkdir()
        inputs = self.enterContext(mock.patch.dict(release_codecs.INPUTS))
        for script in inputs:
            path = Path("scripts", script)
            path.write_text(f"test build for {script}")
            inputs[script] = release.sha256(path)

    def test_changed_build_inputs_or_unavailable_release_use_source_build(self):
        with mock.patch("subprocess.run", side_effect=subprocess.TimeoutExpired("gh", 5)) as fetch:
            self.assertFalse(release_codecs.restore(False))
            fetch.assert_called_once()
            fetch.side_effect = None
            self.assertFalse(release_codecs.restore(True))
            fetch.reset_mock()
            Path("scripts/build-codecs.sh").write_text("new FFmpeg flags")
            self.assertFalse(release_codecs.restore(False))
            Path("scripts/setup-release-tools.sh").write_text("new toolchain")
            self.assertFalse(release_codecs.restore(True))
            fetch.assert_not_called()
            self.assertFalse(Path("target/distribute").exists())
            self.assertFalse(Path("target/distribute-windows").exists())

    def test_only_verified_helpers_sources_and_licenses_are_reused(self):
        for windows in (False, True):
            script = "build-windows-codecs.sh" if windows else "build-codecs.sh"
            archive, sources = release.packages(release_codecs.VERSION, windows)[-2:]
            binaries = ["ffmpeg.exe", "ffprobe.exe"] if windows else ["ffmpeg"]
            prefix = "Fjordcut/bin/" if windows else "Fjordcut.app/Contents/MacOS/"
            with zipfile.ZipFile(archive, "w") as package:
                for name in binaries + ["old-editor"]:
                    package.writestr(prefix + name, name)
            with tarfile.open(sources, "w") as bundle:
                root = Path(sources).stem
                bundle.add(Path("scripts", script), f"{root}/{script}")
                for name in ("sources/codec.tar.gz", "licenses/FFmpeg-GPL-2.txt", "THIRD_PARTY.md"):
                    bundle.add(Path("scripts", script), f"{root}/{name}")
            pins = {name: release.sha256(Path(name)) for name in (archive, sources)}
            dest = Path("target/distribute-windows" if windows else "target/distribute")

            def download(args, **kwargs):
                folder = Path(args[args.index("--dir") + 1])
                for name in pins:
                    (folder / name).write_bytes(Path(name).read_bytes())

            with self.subTest(windows=windows), mock.patch("subprocess.run", side_effect=download), \
                    mock.patch.dict(release_codecs.DIGESTS, pins):
                for name in pins:
                    with mock.patch.dict(release_codecs.DIGESTS, {name: "bad"}), \
                            self.assertRaisesRegex(ValueError, "SHA-256"):
                        release_codecs.restore(windows)
                    self.assertFalse(dest.exists())
                self.assertTrue(release_codecs.restore(windows))
                self.assertEqual({p.relative_to(dest).as_posix() for p in dest.rglob("*") if p.is_file()},
                                 {*binaries, "sources/codec.tar.gz", "licenses/FFmpeg-GPL-2.txt"})
                for name in binaries:
                    self.assertTrue(os.access(dest / name, os.X_OK))
                    self.assertEqual((dest / name).read_text(), name)


class PublishTests(unittest.TestCase):
    """The only network boundary here is mocked, including the release creation command."""

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.folder = Path(tmp.name)
        self.v = "0.3.0"
        self.sha = "a" * 40
        names = ["Fjordcut-0.3.0-macOS-arm64.zip", "Fjordcut-0.3.0-codec-sources.tar",
                 "Fjordcut-0.3.0-Windows-x64.zip", "Fjordcut-0.3.0-Windows-codec-sources.tar",
                 "appcast.xml", "Fjordcut-0.3.0-Windows-x64.json"]
        for name in names:
            (self.folder / name).write_bytes(feed(self.v, 7) if name == "appcast.xml" else b"a" * 11)
        (self.folder / "SHA256SUMS.txt").write_text(release.checksums(self.folder, names))
        self.draft = dict(id=17, tag_name="v0.3.0", target_commitish=self.sha, draft=True,
                          prerelease=False, assets=[asset(p.name, p.read_bytes()) for p in self.folder.iterdir()])
        self.env = mock.patch.dict(os.environ, GITHUB_SHA=self.sha)
        self.env.start()
        self.addCleanup(self.env.stop)
        self.plan = self.enterContext(mock.patch.object(release, "plan", return_value=(7, True)))
        self.create = self.enterContext(mock.patch("subprocess.run"))
        self.enterContext(mock.patch("subprocess.check_output", return_value="17"))
        self.api = self.enterContext(mock.patch.object(release, "api", side_effect=[
            self.draft, dict(self.draft, draft=False), dict(id=17)]))

    def test_create_draft_at_dispatch_sha_then_promote_the_complete_upload(self):
        with mock.patch.object(release, "report"):
            release.publish(self.folder, self.v, 7)
        args = self.create.call_args.args[0]
        self.assertEqual(args[:4], ["gh", "release", "create", "v0.3.0"])
        self.assertIn("--draft", args)
        self.assertIn("--generate-notes", args)
        self.assertEqual(args[args.index("--target") + 1], self.sha)
        self.assertEqual({p for p in args if isinstance(p, Path)}, set(self.folder.iterdir()))
        self.assertEqual(self.api.call_args_list, [
            mock.call("releases/17"),
            mock.call("releases/17", "--method", "PATCH", "-F", "draft=false", "-f", "make_latest=true"),
            mock.call("releases/latest")])

    def test_incomplete_or_altered_upload_never_becomes_latest(self):
        for mutate in (lambda r: r["assets"].pop(),
                       lambda r: r["assets"][0].update(state="starter"),
                       lambda r: r["assets"][1].update(digest="sha256:other"),
                       lambda r: r["assets"][2].update(size=1),
                       lambda r: r.update(target_commitish="main"),
                       lambda r: r.update(draft=False)):
            data = json.loads(json.dumps(self.draft))
            mutate(data)
            with self.subTest(data=data), mock.patch.object(release, "api", return_value=data) as api:
                with self.assertRaises(ValueError):
                    release.publish(self.folder, self.v, 7)
                api.assert_called_once_with("releases/17")

    def test_missing_signed_windows_record_or_changed_bytes_block_the_draft(self):
        record = self.folder / "Fjordcut-0.3.0-Windows-x64.json"
        record.unlink()
        with self.assertRaises(ValueError):
            release.publish(self.folder, self.v, 7)
        record.write_text("altered")
        with self.assertRaises(ValueError):
            release.publish(self.folder, self.v, 7)
        self.create.assert_not_called()

    def test_upload_error_and_retry_cannot_overwrite_a_draft(self):
        self.create.side_effect = subprocess.CalledProcessError(1, "gh")
        with self.assertRaises(subprocess.CalledProcessError):
            release.publish(self.folder, self.v, 7)
        self.plan.side_effect = ValueError("Release or draft v0.3.0 already exists")
        with self.assertRaises(ValueError):
            release.publish(self.folder, self.v, 7)
        self.create.assert_called_once()
        self.api.assert_not_called()

    def test_stale_build_is_not_uploaded(self):
        self.plan.return_value = (8, True)
        with self.assertRaises(ValueError):
            release.publish(self.folder, self.v, 7)
        self.create.assert_not_called()

    def test_newer_release_during_upload_leaves_only_a_draft(self):
        self.plan.side_effect = [(7, True), (8, True)]
        with self.assertRaisesRegex(ValueError, "during upload"):
            release.publish(self.folder, self.v, 7)
        self.create.assert_called_once()
        self.api.assert_not_called()


class SigningTests(unittest.TestCase):
    def test_missing_secret_never_falls_back_to_the_local_keychain(self):
        with mock.patch("subprocess.check_output") as run, self.assertRaises(ValueError):
            sign_release.signer(Path("sparkle"), "public key", "")
        run.assert_not_called()

    def test_invalid_local_publisher_key_is_rejected(self):
        with mock.patch("subprocess.check_output", return_value="other key\n"), self.assertRaises(ValueError):
            sign_release.signer(Path("sparkle"), "public key", None)

    def test_local_packaging_only_looks_up_the_existing_key(self):
        with mock.patch("subprocess.check_output", return_value="public key\n") as run:
            tool = sign_release.signer(Path("sparkle"), "public key", None)
            run.assert_called_once_with([Path("sparkle/bin/generate_keys"), "--account",
                                         "no.fjordcut.editor", "-p"], text=True)
            tool("sign_update", "--verify", "appcast.xml")
            run.assert_called_with([Path("sparkle/bin/sign_update"), "--account",
                                    "no.fjordcut.editor", "--verify", "appcast.xml"], input=None, text=True)

    def test_windows_signer_rejects_unsupported_or_corrupt_packages(self):
        with tempfile.TemporaryDirectory() as tmp:
            scratch = Path(tmp)
            archive = scratch / "Fjordcut-0.3.0-Windows-x64.zip"
            for options in (dict(corrupt=True), dict(missing="bin/ffprobe.exe"),
                            dict(extra=("bin/NUL.txt",)), dict(extra=("Resources/../file",))):
                windows_fixture(archive, **options)
                tool = mock.Mock()
                with self.subTest(options=options), self.assertRaisesRegex(ValueError, "inventory"):
                    sign_release.sign_windows(tool, archive, "0.3.0", scratch)
                tool.assert_not_called()

    def test_windows_record_binds_exact_bytes_and_version(self):
        with tempfile.TemporaryDirectory() as tmp:
            scratch = Path(tmp)
            archive = scratch / "Fjordcut-0.3.0-Windows-x64.zip"
            windows_fixture(archive)
            tool = mock.Mock(return_value="test-signature")
            sign_release.sign_windows(tool, archive, "0.3.0", scratch)
            record = json.loads(archive.with_suffix(".json").read_text())
            self.assertEqual(set(record), {"signed", "signature"})
            self.assertEqual(json.loads(record["signed"]), dict(
                product="no.fjordcut.editor/windows-x64/v1", version="0.3.0",
                bytes=archive.stat().st_size, sha256=hashlib.sha256(archive.read_bytes()).hexdigest()))
            self.assertEqual((scratch / "windows-release.bin").read_bytes(), record["signed"].encode())
            tool.assert_called_with("sign_update", "--verify", scratch / "windows-release.bin", record["signature"])


if __name__ == "__main__":
    unittest.main()
