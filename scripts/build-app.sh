#!/bin/bash
# Build a fresh local arm64 app. No signing identity, notary service or account.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ "$(uname -sm)" == "Darwin arm64" ]]
target="${CARGO_TARGET_DIR:-target}"
codecs="${FJORDCUT_CODEC_DIR:-$PWD/target/distribute}"
if [[ ! -x "$codecs/ffmpeg" || ! -f "$codecs/licenses/FFmpeg-GPL-2.txt" ]]; then
    [[ -z "${FJORDCUT_CODEC_DIR:-}" ]] || { echo "Incomplete FJORDCUT_CODEC_DIR" >&2; exit 1; }
    scripts/build-codecs.sh
fi
scripts/build-speech.sh
speech="$target/fjord-speech"
export MACOSX_DEPLOYMENT_TARGET=13.0
export RUSTFLAGS="${RUSTFLAGS:---remap-path-prefix=$HOME=/build}"
sparkle="$(scripts/setup-sparkle.sh)"
FJORDCUT_SPARKLE_DIR="$sparkle" cargo build --locked --release
mkdir -p dist
dest="$PWD/dist/Fjordcut.app"
tmp="$(mktemp -d "$PWD/dist/.build.XXXXXXXX")"
app="$tmp/Fjordcut.app"
trap 'if [[ -d "$tmp/old" && ! -e "$dest" ]]; then mv "$tmp/old" "$dest"; fi; rm -rf "$tmp"' EXIT
mac="$app/Contents/MacOS"
res="$app/Contents/Resources"
mkdir -p "$mac" "$res/Example" "$res/Licenses" "$res/Speech"
mkdir -p "$app/Contents/Frameworks"
ditto "$sparkle/Sparkle.framework" "$app/Contents/Frameworks/Sparkle.framework"
install -m 644 "$sparkle/LICENSE" "$res/Licenses/Sparkle.txt"
install -m 755 "$target/release/fjordcut" "$mac/fjordcut"
install -m 755 "$codecs/ffmpeg" "$mac/ffmpeg"
install -m 755 "$speech/whisper-cli" "$mac/whisper-cli"
install -m 644 "$speech/ggml-large-v3-turbo-q5_0.bin" "$speech/ggml-silero-v6.2.0.bin" "$res/Speech/"
install -m 644 "$speech/"{Whisper,Silero,whisper.cpp}-LICENSE.txt "$res/Licenses/"
for name in ffmpeg fjordcut whisper-cli; do
    lipo "$mac/$name" -verify_arch arm64
    otool -L "$mac/$name" | awk -v app="$name" '
        NR == 1 || $1 ~ "^/(usr/lib|System/Library)/" { next }
        app == "fjordcut" && $1 == "@rpath/Sparkle.framework/Versions/B/Sparkle" { sparkle=1; next }
        { print; exit 1 }
        END { if (app == "fjordcut" && !sparkle) exit 1 }'
done
"$mac/ffmpeg" -L > "$res/FFmpeg.txt" 2>&1
cmp "$res/FFmpeg.txt" "$codecs/licenses/FFmpeg.txt"
grep -q -- '--enable-libx265' "$res/FFmpeg.txt"
grep -q -- '--enable-libx264' "$res/FFmpeg.txt"
grep -q -- '--disable-nonfree' "$res/FFmpeg.txt"
install -m 644 LICENSE THIRD_PARTY.md "$res/"
install -m 644 "$codecs/licenses/"* "$res/Licenses/"
python3 scripts/notices.py "$res/Licenses"
FFMPEG="$mac/ffmpeg" scripts/build-example.sh
for name in Sognefjorden Elva Naustet Fossen Utsikten; do
    install -m 644 "$target/fjord-example/$name.mp4" "$res/Example/"
done
install -m 644 assets/Etterglod.mp3 assets/Fossefall.mp3 "$res/Example/"
install -m 644 assets/Fjordcut.icns "$res/Fjordcut.icns"
for lang in nb en; do
    mkdir -p "$res/$lang.lproj"
    install -m 644 "assets/$lang.lproj/InfoPlist.strings" "$res/$lang.lproj/InfoPlist.strings"
done
install -m 644 assets/Info.plist "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
version="$(plutil -extract CFBundleShortVersionString raw -o - "$app/Contents/Info.plist")"
# The Apple Silicon linker signs the bare executable before the resources
# exist. Seal the finished bundle locally so macOS can verify its integrity.
# The standalone helper programs have their own Mach-O signatures.
/usr/bin/codesign --verify --strict "$mac/ffmpeg"
/usr/bin/codesign --verify --strict "$mac/whisper-cli"
/usr/bin/codesign --force --sign - --timestamp=none "$app"
/usr/bin/codesign --verify --deep --strict --all-architectures --verbose=2 "$app"
test "$("$mac/fjordcut" --version)" = "Fjordcut $version"
if [[ -e "$dest" ]]; then
    [[ ! -L "$dest" && "$(plutil -extract CFBundleIdentifier raw -o - "$dest/Contents/Info.plist")" = no.fjordcut.editor ]]
    mv "$dest" "$tmp/old"
fi
mv "$app" "$dest"
echo "$dest"
