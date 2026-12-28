#!/bin/bash
# Static x64 Windows helpers. Rebuild from the adjacent sources/ in a release
# archive, or use target/distribute-windows in a source checkout.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
base="${FJORDCUT_WINDOWS_CODECS:-$here/../target/distribute-windows}"
if [[ -d "$here/sources" ]]; then base="$here"; fi
mkdir -p "$base/sources" "$base/licenses"
base="$(cd "$base" && pwd)"
for tool in x86_64-w64-mingw32-clang nasm cmake meson ninja pkg-config shasum; do
    command -v "$tool"
done
jobs="${JOBS:-4}"
# libvpx embeds its configure prefix. Avoid user-specific paths in the binaries.
work="$(mktemp -d /tmp/fjord-windows.XXXXXXXX)"
echo "Work directory $work"
trap 'rm -rf "$work"' EXIT
cd "$work"
prefix="$work/local"
mkdir -p "$prefix/lib" "$prefix/include"
triplet=x86_64-w64-mingw32
export CC=$triplet-clang CXX=$triplet-clang++ AR=$triplet-ar RANLIB=$triplet-ranlib
export RC=$triplet-windres STRIP=$triplet-strip
export CFLAGS="-O3 -ffile-prefix-map=$work=."
export CXXFLAGS="$CFLAGS"
export LDFLAGS="-static"
export PKG_CONFIG_PATH="" PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig"
export GIT_CEILING_DIRECTORIES="$work"
source_package() {
    local name="$1" sha="$2" url="$3" file="$base/sources/${3##*/}"
    if [[ ! -f "$file" ]]; then
        curl -fsSL --proto '=https' --retry 2 -o "$file.tmp" "$url"
        mv "$file.tmp" "$file"
    fi
    printf "%s  %s\n" "$sha" "$file" | shasum -a 256 --check
    mkdir "$name"
    tar -xf "$file" -C "$name" --strip-components=1
}
source_package ffmpeg 1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433 https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz
source_package opus 6ffcb593207be92584df15b32466ed64bbec99109f007c82205f0194572411a1 https://ftp.osuosl.org/pub/xiph/releases/opus/opus-1.6.1.tar.gz
source_package lame 9e429838b6f7d222c1c8b13aba22adf51a3dbb5e85ef835a1a9dc3d17967bb11 https://downloads.sourceforge.net/project/lame/lame/4.1/lame-4.1.tar.gz
source_package dav1d 5df52713ac44bb3465aa423ff6000974a783ff09d6b0bff4099488ea30bdc061 https://code.videolan.org/videolan/dav1d/-/archive/1.6.0/dav1d-1.6.0.tar.bz2
source_package libvpx 1020f184046187baa2985dbde38e0691f49c44088bca7a1842b0236c6081dc0a https://github.com/webmproject/libvpx/archive/refs/tags/v1.17.0.tar.gz
source_package svt-av1 9223ce06e6172ad41357ed23b3b00f036e03794b86b0e20ea9ccb3f648b8955d https://gitlab.com/AOMediaCodec/SVT-AV1/-/archive/v4.3.0/SVT-AV1-v4.3.0.tar.bz2

source_package x264 6eeb82934e69fd51e043bd8c5b0d152839638d1ce7aa4eea65a3fedcf83ff224 https://code.videolan.org/videolan/x264/-/archive/b35605ace3ddf7c1a5d67a2eb553f034aef41d55/x264-b35605ace3ddf7c1a5d67a2eb553f034aef41d55.tar.bz2
source_package x265 b33b181351b004994cc02a92b4d24f389c2d666caf5edb8a96a43422e0989aee https://github.com/Multicorewareinc/x265/releases/download/4.4/x265_4.4.tar.gz
source_package zlib 02dd159783677a749c04adbdd02b55b8a2bcc7e054f51b76b549199a916ad584 https://zlib.net/zlib-1.4.tar.gz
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
cp zlib/LICENSE "$base/licenses/zlib-LICENSE.txt"
make -C zlib -f win32/Makefile.gcc PREFIX="$triplet-" -j"$jobs" libz.a
cp zlib/libz.a "$prefix/lib/"
cp zlib/{zlib,zconf}.h "$prefix/include/"
(
    cd opus
    ./configure --host="$triplet" --prefix="$prefix" --enable-static --disable-shared --disable-doc --disable-extra-programs
    make -j"$jobs" install
)
(
    cd lame
    ./configure --host="$triplet" --prefix="$prefix" --enable-static --disable-shared --disable-frontend --disable-decoder --disable-analyzer-hooks --disable-nls
    make -j"$jobs" install
)
cat >windows.ini <<INI
[binaries]
c = '$CC'
ar = '$AR'
strip = '$STRIP'
windres = '$RC'
[host_machine]
system = 'windows'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
INI
meson setup dav1d-out dav1d --cross-file windows.ini --prefix="$prefix" --libdir=lib --buildtype=release --default-library=static --wrap-mode=nodownload \
    -Denable_tools=false -Denable_tests=false -Denable_examples=false -Denable_docs=false
ninja -j "$jobs" -C dav1d-out install
(
    cd libvpx
    CROSS="$triplet-" ./configure --prefix="$prefix" --target=x86_64-win64-gcc --as=nasm \
        --enable-vp9-highbitdepth --disable-shared --disable-examples --disable-tools --disable-docs --disable-unit-tests
    make -j"$jobs" install
)
win_cmake() {
    cmake -G Ninja -DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=x86_64 -DCMAKE_RC_COMPILER="$RC" \
        -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_INSTALL_LIBDIR=lib -DBUILD_SHARED_LIBS=OFF "$@"
}
win_cmake -S svt-av1 -B svt-out -DBUILD_APPS=OFF -DBUILD_TESTING=OFF
cmake --build svt-out --target install --parallel "$jobs"
(
    cd x264
    ./configure --host="$triplet" --cross-prefix="$triplet-" --prefix="$prefix" --enable-static --disable-cli --disable-opencl --bit-depth=all
    make -j"$jobs" install
)
x265_build() {
    local dir="$1"
    shift
    win_cmake -S x265/source -B "$dir" -DENABLE_SHARED=OFF -DENABLE_CLI=OFF -DENABLE_LIBNUMA=OFF -DENABLE_LIBVMAF=OFF "$@"
    cmake --build "$dir" --parallel "$jobs"
}
x265_build x265-12 -DHIGH_BIT_DEPTH=ON -DMAIN12=ON -DEXPORT_C_API=OFF
x265_build x265-10 -DHIGH_BIT_DEPTH=ON -DMAIN12=OFF -DEXPORT_C_API=OFF
# x265 only enables bit-depth dispatch when EXTRA_LIB is defined.
# The archive merge below supplies both encoders to the final static link.
x265_build x265-8 -DLINKED_10BIT=ON -DLINKED_12BIT=ON \
    -DEXTRA_LIB="x265_main10.a;x265_main12.a" -DEXTRA_LINK_FLAGS=-L.
cmake --install x265-8
"$AR" -M <<MRI
create local/lib/libx265.a
addlib x265-8/libx265.a
addlib x265-10/libx265.a
addlib x265-12/libx265.a
save
end
MRI
cd ffmpeg
./configure --enable-cross-compile --arch=x86_64 --target-os=mingw32 --cross-prefix="$triplet-" --cc="$CC" --cxx="$CXX" \
    --pkg-config=pkg-config --pkg-config-flags=--static --disable-autodetect --disable-debug --enable-gpl \
    --disable-version3 --disable-nonfree --disable-doc --disable-shared --enable-static --disable-ffplay \
    --disable-network --disable-protocols --enable-protocol=file,pipe,fd --disable-indevs --disable-outdevs --enable-indev=lavfi \
    --enable-zlib --enable-libx264 --enable-libx265 --enable-libdav1d --enable-libvpx --enable-libsvtav1 --enable-libopus --enable-libmp3lame \
    --extra-cflags=-I../local/include --extra-ldflags="-L../local/lib -static" --extra-libs="-lc++ -lwinpthread"
make -j"$jobs" ffmpeg.exe ffprobe.exe
install -m 755 ffmpeg.exe ffprobe.exe "$base/"
echo "Windows codecs ready in $base"
