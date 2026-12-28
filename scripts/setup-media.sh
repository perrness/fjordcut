#!/bin/bash
# Developer builds use the same program as the app, or a local override.
set -euo pipefail
cd "$(dirname "$0")/.."
media="${CARGO_TARGET_DIR:-target}/fjord-media"
mkdir -p "$media"
src="${FJORDCUT_FFMPEG:-${FJORDCUT_CODEC_DIR:-$PWD/target/distribute}/ffmpeg}"
if [[ ! -x "$src" ]]; then
    if [[ -n "${FJORDCUT_FFMPEG:-}" || -n "${FJORDCUT_CODEC_DIR:-}" ]]; then
        echo "Cannot find requested FFmpeg program" >&2
        exit 1
    fi
    scripts/build-codecs.sh
fi
lipo "$src" -verify_arch arm64
if ! cmp -s "$src" "$media/ffmpeg"; then
    install -m 755 "$src" "$media/ffmpeg"
fi
