#!/bin/bash
# Pin both the framework built into the app and the tools used by the publisher.
set -euo pipefail
cd "$(dirname "$0")/.."
version=2.11.1
sha=d1ab0b72bb04127d1bc3c530a65521a69399149c772d18937e4b5a18a73ade98
base="${CARGO_TARGET_DIR:-target}/fjord-sparkle"
mkdir -p "$base"
base="$(cd "$base" && pwd)"
archive="$base/Sparkle-$version.tar.xz"
tmp="$(mktemp -d "$base/.setup.XXXXXXXX")"
trap 'rm -rf "$tmp"' EXIT
if [[ ! -f "$archive" ]]; then
    /usr/bin/curl -q -fsSL --proto '=https' --proto-redir '=https' --retry 2 \
        "https://github.com/sparkle-project/Sparkle/releases/download/$version/Sparkle-$version.tar.xz" \
        -o "$tmp/download"
    printf '%s  %s\n' "$sha" "$tmp/download" | shasum -a 256 --check >&2
    mv "$tmp/download" "$archive"
fi
printf '%s  %s\n' "$sha" "$archive" | shasum -a 256 --check >&2
mkdir "$tmp/files"
tar -xf "$archive" -C "$tmp/files" Sparkle.framework bin LICENSE
if [[ -d "$base/$version" ]]; then
    diff -qr "$tmp/files" "$base/$version" >&2
else
    mv "$tmp/files" "$base/$version"
fi
/usr/bin/codesign --verify --deep --strict --all-architectures "$base/$version/Sparkle.framework"
echo "$base/$version"
