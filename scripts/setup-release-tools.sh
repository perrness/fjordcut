#!/bin/bash
# GitHub-hosted Apple Silicon runner. Only the unprivileged build job uses these tools.
set -euo pipefail
[[ "$(uname -sm)" == "Darwin arm64" ]]
tools="${RUNNER_TEMP:?}/fjordcut-tools"
mkdir "$tools"
python3 -m venv "$tools/venv"
"$tools/venv/bin/python" -m pip install --only-binary=:all: --require-hashes -r /dev/stdin <<'EOF'
cmake==3.31.6 --hash=sha256:da9d4fd9abd571fd016ddb27da0428b10277010b23bb21e3678f8b9e96e1686e
meson==1.9.1 --hash=sha256:f824ab770c041a202f532f69e114c971918ed2daff7ea56583d80642564598d0
ninja==1.13.0 --hash=sha256:fa2a8bfc62e31b08f83127d1613d10821775a0eb334197154c4d6067b7068ff1
EOF
echo "$tools/venv/bin" >> "$GITHUB_PATH"
command -v pkg-config
if [[ "${1:-}" != --windows ]]; then exit 0; fi

# The Windows builder cross-compiles on arm64 and tests the x64 PE binaries under Wine.
arch -x86_64 /usr/bin/true
rustup target add x86_64-pc-windows-gnullvm
unpack() {
    local file="$tools/${1##*/}"
    curl -q -fsSL --proto '=https' --proto-redir '=https' --retry 3 -o "$file" "$1"
    printf '%s  %s\n' "$2" "$file" | shasum -a 256 --check
    tar -xf "$file" -C "$tools"
}
unpack https://www.nasm.us/pub/nasm/releasebuilds/3.02/nasm-3.02.tar.xz \
    87336eba53b4acfe917424ab5d500d2b0054d9f5148d35c2273ccf2cfb712f0d
(
    cd "$tools/nasm-3.02"
    ./configure
    make -j"${JOBS:-3}" nasm
    install -m 755 nasm "$tools/venv/bin/nasm"
)
unpack https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/llvm-mingw-20261215-ucrt-macos-universal.tar.xz \
    b4351e7d29b9b0a706802a29e9006b0c617e06608d8d781d521d463c783bf46c
unpack https://github.com/Gcenx/macOS_Wine_builds/releases/download/11.23/wine-devel-11.23-macos-x64.tar.xz \
    65b8b5c9a3efce2c9048e3f1210d2e16800266fd641b4ed608a74332fad23a40
# LLVM-MinGW also ships a plain clang. Keep Apple's toolchain first for all Mac builds.
{
    echo "WINDOWS_BIN=$tools/llvm-mingw-20261215-ucrt-macos-universal/bin:$tools/Wine Devel.app/Contents/Resources/wine/bin"
    echo "WINEPREFIX=$tools/wine-prefix"
    echo "WINEDLLOVERRIDES=mscoree,mshtml="
} >> "$GITHUB_ENV"
