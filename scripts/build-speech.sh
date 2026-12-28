#!/bin/bash
# Build the standalone recognizer and verify both offline models. No downloads
# at app launch, when opening a project or when an MCP client connects.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -sm)" == "Darwin arm64" ]]
windows="${1:-}"
[[ -z "$windows" || "$windows" == --windows ]]
base="${CARGO_TARGET_DIR:-target}/fjord-speech"
mkdir -p "$base"
base="$(cd "$base" && pwd)"
work="$(mktemp -d "$base/.build.XXXXXXXX")"
trap 'rm -rf "$work"' EXIT

fetch() {
    local name="$1" sha="$2" url="$3" file="$base/$1"
    if [[ ! -f "$file" ]]; then
        curl -fsSL --proto '=https' --retry 2 "$url" -o "$work/$name"
        file="$work/$name"
    fi
    printf '%s  %s\n' "$sha" "$file" | shasum -a 256 --check
    if [[ "$file" != "$base/$name" ]]; then mv "$file" "$base/$name"; fi
}

fetch ggml-large-v3-turbo-q5_0.bin 394221709cd5ad1f40c46e6031ca61bce88931e6e088c188294c6d5a55ffa7e2 \
    https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-large-v3-turbo-q5_0.bin
fetch ggml-silero-v6.2.0.bin 2aa269b785eeb53a82983a20501ddf7c1d9c48e33ab63a41391ac6c9f7fb6987 \
    https://huggingface.co/ggml-org/whisper-vad/resolve/main/ggml-silero-v6.2.0.bin
fetch Whisper-LICENSE.txt b5d65a59060e68c4ff940e1eddfa6f94b2d68fdf58ed7f4dd57721c997e35e9d \
    https://raw.githubusercontent.com/openai/whisper/main/LICENSE
fetch Silero-LICENSE.txt 2e63e9a38b6e8fc0c7bc37ce174caca1862870856c6daf5697cfb785e925520b \
    https://raw.githubusercontent.com/snakers4/silero-vad/master/LICENSE
fetch whisper.cpp-1.9.6.tar.gz 7ab15dc88022d2425ad94dcffd8abbf1b6d7018089b4e48d6b40780738e0b445 \
    https://github.com/ggml-org/whisper.cpp/archive/refs/tags/v1.9.6.tar.gz

name=whisper-cli
if [[ $windows ]]; then name=whisper-cli.exe; fi
if [[ -x "$base/$name" && "$base/$name" -nt "$0" && -s "$base/whisper.cpp-LICENSE.txt" ]] &&
   [[ ! "$windows" || ( -x "$base/whisper-avx2.exe" && "$base/whisper-avx2.exe" -nt "$0" ) ]]; then
    exit 0
fi
tar -xf "$base/whisper.cpp-1.9.6.tar.gz" -C "$work"
src="$work/whisper.cpp-1.9.6"
export GIT_CEILING_DIRECTORIES="$work"
# The optional Apple BLAS backend calls the macOS 13.3+ ILP64 interface
# unconditionally. Keep the regular Accelerate CPU kernels and Metal on 13.0.
export CFLAGS="-ffile-prefix-map=$work=. -Werror=unguarded-availability-new"
export CXXFLAGS="$CFLAGS"
platform=(-DCMAKE_OSX_DEPLOYMENT_TARGET=13.0 -DGGML_METAL=ON -DGGML_METAL_EMBED_LIBRARY=ON)
if [[ $windows ]]; then
    platform=(-G Ninja -DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=x86_64
        -DCMAKE_C_COMPILER=x86_64-w64-mingw32-clang -DCMAKE_CXX_COMPILER=x86_64-w64-mingw32-clang++
        -DCMAKE_RC_COMPILER=x86_64-w64-mingw32-windres -DCMAKE_EXE_LINKER_FLAGS=-static
        -DGGML_METAL=OFF -DGGML_AVX=OFF -DGGML_AVX2=OFF -DGGML_FMA=OFF -DGGML_F16C=OFF
        -DGGML_SSE42=OFF -DGGML_BMI2=OFF)
fi
build_recognizer() {
    local dest="$1" build="$work/$1-build"
    shift
    cmake -S "$src" -B "$build" -DCMAKE_BUILD_TYPE=Release \
        "${platform[@]}" -DBUILD_SHARED_LIBS=OFF \
        -DWHISPER_BUILD_TESTS=OFF -DWHISPER_BUILD_SERVER=OFF -DGGML_NATIVE=OFF \
        -DGGML_BLAS=OFF -DGGML_ACCELERATE=ON \
        -DGGML_OPENMP=OFF -DGGML_CCACHE=OFF "$@"
    cmake --build "$build" --target whisper-cli --parallel "${JOBS:-4}"
    if [[ $windows ]]; then
        x86_64-w64-mingw32-strip "$build/bin/$name"
    else
        /usr/bin/codesign --verify --strict "$build/bin/$name"
    fi
    mv "$build/bin/$name" "$base/$dest"
}
build_recognizer "$name"
if [[ $windows ]]; then
    # Keep the generic x64 program for older CPUs and virtual machines.
    build_recognizer whisper-avx2.exe -DGGML_SSE42=ON -DGGML_AVX=ON \
        -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON
fi
{
    cat "$src/LICENSE"
    echo "RoPE · Copyright (c) 2023 Jeffrey Quesnelle and Bowen Peng (MIT)"
    sed -n '/^This software is available under 2 licenses/,$p' "$src/examples/stb_vorbis.c"
    sed -n '/^This software is available as a choice of the following licenses/,$p' "$src/examples/miniaudio.h"
} > "$base/whisper.cpp-LICENSE.txt"
