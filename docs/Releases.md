# Release Fjordcut from main

Merge changes as they are ready. Pull requests and pushes to `main` run [Checks](../.github/workflows/checks.yml). Only a manual run of [Release Fjordcut](../.github/workflows/release.yml) publishes an update.

## Ship a batch of changes

1. Open [Actions → Release Fjordcut](https://github.com/perrness/fjordcut/actions/workflows/release.yml) and choose **Run workflow** on **main**.
2. Enter the next stable version, for example `0.2.0`. Use three numbers without a `v` prefix. No version bump commit or local build is needed.
3. Leave **Test the build only** off to publish directly after the checks. Turn it on to rehearse the build without the production secret, tag or release.
4. Leave **Compile all codecs from source** off for a normal release. Turn it on to exercise both codec builds or prepare a new set of verified codecs.
5. Start the run. The selected commit stays fixed even if another change lands on `main` during the build. Once the run succeeds, check [Latest](https://github.com/perrness/fjordcut/releases/latest) and try **Check for Updates** from the previous version with a disposable project.

GitHub generates release notes from the changes. Give merged pull requests useful titles. Use a higher version for a correction. Installed clients ignore downgrades.

## One-time setup on the publishing Mac

In [repository settings](https://github.com/perrness/fjordcut/settings/environments) create a GitHub environment named `release`. Under **Deployment branches and tags**, choose **Selected branches and tags** and allow only the **branch** `main`. Keep write access to `main` limited to trusted maintainers and review changes to the workflow and signing scripts. A required reviewer adds another approval before signing if desired.

The environment needs exactly one update secret, `SPARKLE_PRIVATE_KEY`. Use the existing key for the Sparkle account `no.fjordcut.editor`. Generating a new key breaks installed apps. Keep the original Keychain entry and a secure backup. Never paste the private key into a workflow input, a ticket or a commit.

After configuring the environment, run this once in a trusted checkout with GitHub CLI authenticated as a repository administrator. It checks the public key first, transfers the existing export through standard input and removes the temporary copy on exit.

~~~sh
(
  set -eu
  umask 077
  sparkle="$(scripts/setup-sparkle.sh)"
  account=no.fjordcut.editor
  expected="$(plutil -extract SUPublicEDKey raw -o - assets/Info.plist)"
  test "$("$sparkle/bin/generate_keys" --account "$account" -p)" = "$expected"
  dir="$(mktemp -d)"
  trap 'rm -f "$dir/key" && rmdir "$dir"' EXIT
  "$sparkle/bin/generate_keys" --account "$account" -x "$dir/key"
  gh secret set SPARKLE_PRIVATE_KEY --repo perrness/fjordcut --env release < "$dir/key"
)
~~~

The protected signer takes the key from the environment and pipes it into the pinned Sparkle tools. Only the publishing job gets `contents: write` through GitHub's built-in token. No personal access token is required for the workflow. The update signature is independent of Apple Developer ID, notarization and Windows Authenticode.

## What ships

The runner reads the last published Mac appcast, increments the integer Sparkle build and stamps the chosen version into Cargo.toml, Cargo.lock, Info.plist and packaged notices. The release tag points to the original `main` commit. To reproduce the version metadata in a disposable checkout of that tag, run `python3 scripts/release.py stamp 0.2.0 8` with the actual version and the value of `sparkle:version` in that release's appcast. Then follow [the local build instructions](Development.md).

The Mac and Windows builders run in parallel from the same commit, version and build number. Both use the same Mac FFmpeg to generate the editable example. The Windows builder cross-compiles with LLVM-MinGW, checks its binaries and runs the Windows updater tests with Wine. A Windows runner then opens the packaged example through the CLI and tests export. Signing waits for both platforms and publishing uses the exact archives passed to the signer.

If Windows sources are missing, restore them on `main` before publishing. A partial Windows build setup fails both modes. With all Windows build and updater files absent, a Mac-only rehearsal can still run with a warning.

| Platform | Assets for version `X.Y.Z` |
| --- | --- |
| Apple Silicon | `Fjordcut-X.Y.Z-macOS-arm64.zip`, `Fjordcut-X.Y.Z-codec-sources.tar`, signed `appcast.xml` |
| Windows x64 | `Fjordcut-X.Y.Z-Windows-x64.zip`, `Fjordcut-X.Y.Z-Windows-codec-sources.tar`, signed `Fjordcut-X.Y.Z-Windows-x64.json` |
| All | `SHA256SUMS.txt` covering every other asset |

The appcast points at the exact versioned Mac ZIP. The Windows record signs the product, version, size and digest of its ZIP with the same key. The workflow checks the remote draft's target commit, exact file list, upload states, lengths and SHA-256 digests before publishing it as the latest stable release. Never rename, repack or replace a published file.

## Reusing codec builds

[release_codecs.py](../scripts/release_codecs.py) pins the SHA-256 of the release ZIP and matching codec source archive for each platform. It checks both files before extracting FFmpeg, Windows FFprobe, upstream sources and license files. The builders compile the editor and speech helpers and generate new packages, notices and checksums on every run.

Changing a codec script or the release tool setup triggers a source build for the affected platform. A failed download also falls back to a source build. A checksum mismatch stops the run. Investigate the mismatch before retrying.

To refresh the pins, publish a release with **Compile all codecs from source** enabled. In a separate change, update the commit, version, script hashes and four asset hashes together. Check the hashes against that release's `SHA256SUMS.txt` and run **Test the build only** with codec reuse enabled to verify both packages.

## Recover from an interrupted run

- If a check fails before upload, correct it and start a fresh run. If the latest build changed, choose a version newer than all stable releases.
- If **Latest** points to an older stable version, the workflow stops to avoid reusing a Sparkle build number. Check the published versions and appcasts before restoring **Latest** to the highest stable version.
- A failed upload can leave a draft. Inspect the tag, commit and files in [Releases](https://github.com/perrness/fjordcut/releases). Discard only a confirmed failed draft before retrying its version. The workflow refuses existing drafts and tags and never overwrites a release.
- If a run fails during the final publish request, check GitHub first. If the release is already public, keep the published files and use a new higher version for any fix.
- A signing-key mismatch stops the run. Check the environment secret against the publisher's original Keychain entry. Do not change the embedded public key to silence the error.
