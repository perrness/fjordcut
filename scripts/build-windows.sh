#!/bin/bash
# Cross-build the portable Windows x64 distribution from an Apple Silicon Mac.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $# -eq 0 || ( $# -eq 1 && "$1" == --sign ) ]] || { echo "Usage: $0 [--sign]" >&2; exit 2; }
target="${CARGO_TARGET_DIR:-target}"
codecs="${FJORDCUT_WINDOWS_CODECS:-$PWD/target/distribute-windows}"
export FJORDCUT_WINDOWS_CODECS="$codecs"
triple=x86_64-pc-windows-gnullvm
for tool in cargo python3 x86_64-w64-mingw32-clang llvm-objdump wine; do
    command -v "$tool"
done
if [[ ! -x "$codecs/ffmpeg.exe" || ! -x "$codecs/ffprobe.exe" || ! -s "$codecs/licenses/FFmpeg-GPL-2.txt" ]]; then
    scripts/build-windows-codecs.sh
fi
scripts/build-speech.sh --windows
scripts/setup-windows-font.sh
# Generate exactly the same editable sample as the macOS package.
if [[ -z "${FFMPEG:-}" ]]; then
    scripts/setup-media.sh
    export FFMPEG="$target/fjord-media/ffmpeg"
fi
scripts/build-example.sh
export CC_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang
export CXX_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-clang++
export AR_x86_64_pc_windows_gnullvm=x86_64-w64-mingw32-ar
export CARGO_TARGET_X86_64_PC_WINDOWS_GNULLVM_RUSTFLAGS="-C target-feature=+crt-static --remap-path-prefix=$HOME=/build"
cargo build --release --locked --target "$triple"
export WINEDEBUG=-all
python3 scripts/package-windows.py "$target" "$codecs"
if [[ "${1:-}" == --sign ]]; then
    sparkle="$(scripts/setup-sparkle.sh)"
    python3 scripts/windows_signing.py "$sparkle"
fi
