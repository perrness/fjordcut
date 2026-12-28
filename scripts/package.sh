#!/bin/bash
# Local builds sign with the Keychain. CI hands only the archives to a clean signer.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $# -eq 0 || ( $# -eq 1 && "$1" == --prepare ) ]] || { echo "Usage: $0 [--prepare]" >&2; exit 2; }
root="$PWD"
app="$PWD/dist/Fjordcut.app"
verify_bundle() {
    # A linker signature on a standalone Mach-O does not seal a macOS app.
    # Check the complete bundle again after the consumer ZIP has been unpacked.
    /usr/bin/codesign --verify --deep --strict --all-architectures --verbose=2 "$1"
    test -s "$1/Contents/_CodeSignature/CodeResources"
}
verify_bundle "$app"
sparkle="$(scripts/setup-sparkle.sh)"
plist="$app/Contents/Info.plist"
cmp assets/Info.plist "$plist"
diff -qr "$sparkle/Sparkle.framework" "$app/Contents/Frameworks/Sparkle.framework"
cmp "$sparkle/LICENSE" "$app/Contents/Resources/Licenses/Sparkle.txt"
codecs="${FJORDCUT_CODEC_DIR:-$PWD/target/distribute}"
version="$(plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist")"
release="Fjordcut-$version"
test "$("$app/Contents/MacOS/fjordcut" --version)" = "Fjordcut $version"
grep -q "$release-codec-sources.tar" "$app/Contents/Resources/THIRD_PARTY.md"
cmp "$codecs/ffmpeg" "$app/Contents/MacOS/ffmpeg"
speech="${CARGO_TARGET_DIR:-target}/fjord-speech"
cmp "$speech/whisper-cli" "$app/Contents/MacOS/whisper-cli"
for model in ggml-large-v3-turbo-q5_0.bin ggml-silero-v6.2.0.bin; do
    cmp "$speech/$model" "$app/Contents/Resources/Speech/$model"
done
cmp "$codecs/licenses/FFmpeg.txt" "$app/Contents/Resources/FFmpeg.txt"
export COPYFILE_DISABLE=1
tmp="$(mktemp -d "$PWD/target/package.XXXXXXXX")"
trap 'rm -rf "$tmp"' EXIT
out="$PWD/dist/release"
src="$release-codec-sources"
mkdir -p "$tmp/$src/sources" "$tmp/$src/licenses"
install -m 755 scripts/build-codecs.sh "$tmp/$src/"
install -m 644 THIRD_PARTY.md "$tmp/$src/"
install -m 644 "$codecs/licenses/"* "$tmp/$src/licenses/"
while read -r call _ sha url; do
    if [[ "$call" != source_package ]]; then continue; fi
    file="${url##*/}"
    printf '%s  %s\n' "$sha" "$codecs/sources/$file" | shasum -a 256 --check
    install -m 644 "$codecs/sources/$file" "$tmp/$src/sources/"
done < scripts/build-codecs.sh
sources=("$tmp/$src/sources/"*)
test "${#sources[@]}" -eq 8
cat > "$tmp/$src/README.txt" <<'EOF'
Complete corresponding source for the standalone FFmpeg executable
in the Fjordcut Apple Silicon release.

Use a Mac with arm64 macOS, Apple command line tools, CMake 3.31,
Meson 1.9, Ninja, Python 3, pkg-config and the standard shell tools.
Run the following from this directory.

    JOBS=4 ./build-codecs.sh

The script verifies each included upstream archive and builds ffmpeg
in this directory. No downloads are needed with the supplied sources.
The script contains the exact build options. No patches were applied.
Temporary paths and compiler versions may affect the binary hash.
See licenses/ and THIRD_PARTY.md for license texts and notices.
EOF
cd "$tmp"
tar --uid 0 --gid 0 --uname root --gname wheel --no-xattrs --no-mac-metadata -cf "$src.tar" "$src"
ditto -c -k --norsrc --keepParent "$app" "$release-macOS-arm64.zip"
ditto -x -k "$release-macOS-arm64.zip" check
verify_bundle "$tmp/check/Fjordcut.app"
diff -qr "$app" check/Fjordcut.app
test "$(check/Fjordcut.app/Contents/MacOS/fjordcut --version)" = "Fjordcut $version"
check/Fjordcut.app/Contents/MacOS/ffmpeg -L 2>&1 | cmp - "$codecs/licenses/FFmpeg.txt"
archive="$release-macOS-arm64.zip"
if [[ "${1:-}" == --prepare ]]; then
    mkdir "$root/dist/candidate"
    mv "$archive" "$src.tar" "$root/dist/candidate/"
    exit 0
fi
python3 "$root/scripts/sign_release.py" --keychain "$sparkle" "$tmp" "$plist"
mkdir -p "$out"
mv "$archive" "$src.tar" appcast.xml SHA256SUMS.txt "$out/"
cd "$out"
shasum -a 256 --check SHA256SUMS.txt
echo "$out"
