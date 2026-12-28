#!/bin/bash
# Build the separate offline FFmpeg program shipped with the Mac release.
# All archives are unmodified upstream releases. The release source archive
# contains this script next to sources/ so a rebuild needs no network.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
if [[ -d "$here/sources" ]]; then
    base="$here"
else
    base="$here/../target/distribute"
fi
mkdir -p "$base/sources" "$base/licenses"
cd "$base"
base="$PWD"
[[ "$(uname -m)" = arm64 && "$(uname -s)" = Darwin ]]
for tool in cmake pkg-config meson ninja clang make shasum; do command -v "$tool"; done
jobs="${JOBS:-4}"
work="$(mktemp -d /private/tmp/fjord-media-build.XXXXXXXX)"
echo "Work directory $work"
if [[ "${KEEP_BUILD:-0}" != 1 ]]; then
    trap 'rm -rf "$work"' EXIT
fi
export MACOSX_DEPLOYMENT_TARGET=13.0
prefix="$work/local"
export CC=clang CXX=clang++
export CFLAGS="-O3 -mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET -ffile-prefix-map=$work=."
export CXXFLAGS="$CFLAGS"
export PKG_CONFIG_PATH="" PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
export PATH="$prefix/bin:$PATH"
source_package() {
    local name="$1" sha="$2" url="$3" file="$base/sources/${3##*/}"
    if [[ ! -f "$file" ]]; then
        curl -fsSL --proto '=https' --retry 2 -o "$file.tmp" "$url"
        mv "$file.tmp" "$file"
    fi
    printf "%s  %s\n" "$sha" "$file" | shasum -a 256 --check
    mkdir "$work/$name"
    tar -xf "$file" -C "$work/$name" --strip-components=1
}
source_package ffmpeg 1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433 https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz
source_package opus 6ffcb593207be92584df15b32466ed64bbec99109f007c82205f0194572411a1 https://ftp.osuosl.org/pub/xiph/releases/opus/opus-1.6.1.tar.gz
source_package lame 9e429838b6f7d222c1c8b13aba22adf51a3dbb5e85ef835a1a9dc3d17967bb11 https://downloads.sourceforge.net/project/lame/lame/4.1/lame-4.1.tar.gz
source_package dav1d 5df52713ac44bb3465aa423ff6000974a783ff09d6b0bff4099488ea30bdc061 https://code.videolan.org/videolan/dav1d/-/archive/1.6.0/dav1d-1.6.0.tar.bz2
source_package libvpx 1020f184046187baa2985dbde38e0691f49c44088bca7a1842b0236c6081dc0a https://github.com/webmproject/libvpx/archive/refs/tags/v1.17.0.tar.gz
source_package svt-av1 9223ce06e6172ad41357ed23b3b00f036e03794b86b0e20ea9ccb3f648b8955d https://gitlab.com/AOMediaCodec/SVT-AV1/-/archive/v4.3.0/SVT-AV1-v4.3.0.tar.bz2

source_package x264 6eeb82934e69fd51e043bd8c5b0d152839638d1ce7aa4eea65a3fedcf83ff224 https://code.videolan.org/videolan/x264/-/archive/b35605ace3ddf7c1a5d67a2eb553f034aef41d55/x264-b35605ace3ddf7c1a5d67a2eb553f034aef41d55.tar.bz2
source_package x265 b33b181351b004994cc02a92b4d24f389c2d666caf5edb8a96a43422e0989aee https://github.com/Multicorewareinc/x265/releases/download/4.4/x265_4.4.tar.gz
cd "$work"
cp x264/COPYING "$base/licenses/x264-COPYING.txt"
cp x265/COPYING "$base/licenses/x265-COPYING.txt"
cp ffmpeg/COPYING.GPLv2 "$base/licenses/FFmpeg-GPL-2.txt"
cp ffmpeg/COPYING.LGPLv2.1 "$base/licenses/FFmpeg-LGPL-2.1.txt"
cp ffmpeg/LICENSE.md "$base/licenses/FFmpeg-LICENSE.md"
cp lame/COPYING "$base/licenses/LAME-COPYING.txt"
cp lame/LICENSE "$base/licenses/LAME-LICENSE.txt"
cp opus/COPYING "$base/licenses/Opus-COPYING.txt"
cp dav1d/COPYING "$base/licenses/dav1d-COPYING.txt"
cp libvpx/LICENSE "$base/licenses/libvpx-LICENSE.txt"
cp libvpx/PATENTS "$base/licenses/libvpx-PATENTS.txt"
for f in LICENSE.md LICENSE-BSD2.md PATENTS.md; do cp "svt-av1/$f" "$base/licenses/SVT-AV1-$f";done
(
    cd opus
    ./configure --prefix="$prefix" --enable-static --disable-shared --disable-doc --disable-extra-programs
    make -j"$jobs"
    make install
)
(
    cd lame
    ./configure --prefix="$prefix" --enable-static --disable-shared --disable-frontend --disable-decoder --disable-analyzer-hooks --disable-nls
    make -j"$jobs"
    make install
)
meson setup dav1d-out dav1d --prefix="$prefix" --libdir=lib --buildtype=release --default-library=static --wrap-mode=nodownload \
    -Denable_tools=false -Denable_tests=false -Denable_examples=false -Denable_docs=false
ninja -j "$jobs" -C dav1d-out install
(
    cd libvpx
    ./configure --prefix="$prefix" --target=arm64-darwin22-gcc \
        --enable-vp9-highbitdepth --disable-shared --disable-examples --disable-tools --disable-docs --disable-unit-tests
    make -j"$jobs"
    make install
)
cmake -S svt-av1 -B svt-out -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$prefix" \
    -DCMAKE_INSTALL_LIBDIR=lib -DCMAKE_OSX_DEPLOYMENT_TARGET=13.0 -DBUILD_SHARED_LIBS=OFF \
    -DBUILD_APPS=OFF -DBUILD_TESTING=OFF
cmake --build svt-out --target install --parallel "$jobs"
(
    cd x264
    ./configure --prefix="$prefix" --enable-static --enable-pic --disable-cli --disable-opencl --bit-depth=all
    make -j"$jobs"
    make install
)
# Use x265's multilib arrangement for the Main, Main 10 and Main 12 profiles.
x265_build() {
    local dir="$1"
    shift
    cmake -S x265/source -B "$dir" -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$prefix" \
        -DCMAKE_OSX_DEPLOYMENT_TARGET=13.0 -DENABLE_SHARED=OFF -DENABLE_CLI=OFF -DENABLE_PIC=ON \
        -DENABLE_LIBNUMA=OFF -DENABLE_LIBVMAF=OFF "$@"
    cmake --build "$dir" --parallel "$jobs"
}
x265_build x265-12 -DHIGH_BIT_DEPTH=ON -DMAIN12=ON -DEXPORT_C_API=OFF
x265_build x265-10 -DHIGH_BIT_DEPTH=ON -DEXPORT_C_API=OFF
x265_build x265-8 -DMAIN12=OFF -DLINKED_10BIT=ON -DLINKED_12BIT=ON -DEXTRA_LIB="x265_main10.a;x265_main12.a" -DEXTRA_LINK_FLAGS=-L.
cmake --install x265-8
/usr/bin/libtool -static -o "$prefix/lib/libx265.a" x265-8/libx265.a x265-10/libx265.a x265-12/libx265.a
cd ffmpeg
./configure --arch=arm64 --cc=clang --disable-autodetect --disable-debug --enable-gpl --enable-libx264 --enable-libx265 --disable-version3 \
    --disable-nonfree --disable-doc --disable-shared --enable-static --disable-ffplay --disable-ffprobe \
    --disable-network --disable-indevs --disable-outdevs --enable-indev=lavfi --enable-zlib --enable-bzlib \
    --enable-audiotoolbox --enable-videotoolbox --enable-libdav1d --enable-libvpx --enable-libsvtav1 \
    --enable-libopus --enable-libmp3lame --pkg-config-flags=--static \
    --extra-cflags="-I$prefix/include -mmacosx-version-min=13.0" --extra-ldflags="-L$prefix/lib -mmacosx-version-min=13.0"
make -j"$jobs" ffmpeg
./ffmpeg -L > "$base/licenses/FFmpeg.txt" 2>&1
grep -F 'GNU General Public License' "$base/licenses/FFmpeg.txt"
./ffmpeg -hide_banner -encoders > "$work/encoders"
for encoder in libx264 libx265 libsvtav1 libvpx-vp9 libopus libmp3lame hevc_videotoolbox h264_videotoolbox; do
    grep -F " $encoder " "$work/encoders"
done
lipo ffmpeg -verify_arch arm64
otool -L ffmpeg
otool -L ffmpeg | awk 'NR > 1 && $1 !~ "^/(usr/lib|System/Library)/" {exit 1}'
install -m 755 ffmpeg "$base/ffmpeg"
echo "Ready $base/ffmpeg"
