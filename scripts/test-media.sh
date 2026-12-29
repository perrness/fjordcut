#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
if [[ -n "${FJORDCUT_BUNDLE:-}" ]]; then
    bin="$FJORDCUT_BUNDLE/Contents/MacOS/fjordcut"
    export FFMPEG="$FJORDCUT_BUNDLE/Contents/MacOS/ffmpeg"
    unset FJORDCUT_FFMPEG
else
    if [[ -z "${FFMPEG:-}" ]]; then
        scripts/setup-media.sh
        export FFMPEG="$target/fjord-media/ffmpeg"
    fi
    cargo build --release --locked
    bin="$target/release/fjordcut"
fi
export FFMPEG="$(python3 -c 'import os,shutil,sys;print(os.path.realpath(shutil.which(sys.argv[1])))' "$FFMPEG")"
if [[ -z "${FJORDCUT_BUNDLE:-}" ]]; then
    export FJORDCUT_FFMPEG="$FFMPEG"
    scripts/build-example.sh
fi
dir="$(mktemp -d "${TMPDIR:-/tmp}/fjordcut.XXXXXXXX")"
trap 'rm -rf "$dir"' EXIT
export FJORDCUT_CACHE_DIR="$dir/.cache" FJORDCUT_STATE_DIR="$dir/.state"
python3 tests/fixtures.py "$dir"
if [[ -n "${FJORDCUT_TEST_LUT:-}" ]]; then
    cp "$FJORDCUT_TEST_LUT" "$dir/pocket4.cube"
fi
FJORDCUT_FFMPEG="$FFMPEG" FJORDCUT_FIXTURES="$dir" cargo test --release --locked --test render -- --ignored
mkdir "$dir/out"
python3 tests/workflow.py "$bin" "$dir" out
python3 tests/layers.py "$bin" "$dir"
python3 tests/feedback.py "$bin" "$dir"
python3 tests/audition.py "$bin" "$dir"
python3 tests/music.py "$bin"
if [[ "${SPEECH_TEST:-0}" = 1 ]]; then
    if [[ -z "${FJORDCUT_BUNDLE:-}" ]]; then scripts/build-speech.sh; fi
    python3 tests/subtitles.py "$bin" "$dir"
fi
python3 tests/formats.py "$bin" "$dir" out/Reise.fjord

python3 tests/example.py "$bin" "$dir"
if [[ "${SDK_TEST:-0}" = 1 ]]; then
    python3 tests/sdk.py "$bin" "$dir"
fi
if [[ "${UI_TEST:-0}" = 1 ]]; then
    cargo build --locked --release --features ui-test
    FJORDCUT_FFMPEG="$FFMPEG" python3 tests/catalog.py "$target/release/fjordcut" "$dir"
    FJORDCUT_FFMPEG="$FFMPEG" python3 tests/agents.py "$target/release/fjordcut" "$dir"
    if [[ "${SPEECH_TEST:-0}" = 1 ]]; then
        scripts/build-speech.sh
        FJORDCUT_FFMPEG="$FFMPEG" python3 tests/subtitles.py "$target/release/fjordcut" "$dir" --ui
    fi
    FJORDCUT_FFMPEG="$FFMPEG" python3 tests/desktop.py "$target/release/fjordcut" "$dir" all "${RUNS:-1}"
fi
if [[ "${VLOG_TEST:-0}" = 1 || "${VLOG_EXPORT:-0}" = 1 ]]; then
    python3 tests/vlog.py "$bin" "$dir"
fi
