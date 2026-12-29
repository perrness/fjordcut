#!/bin/bash
# Bundle a fallback for machines without the optional CJK font packs.
set -euo pipefail
cd "$(dirname "$0")/.."
fonts="${CARGO_TARGET_DIR:-target}/windows-fonts"
mkdir -p "$fonts"
base=https://raw.githubusercontent.com/notofonts/noto-cjk/f8d157532fbfaeda587e826d4cd5b21a49186f7c/Sans
# Git Bash on Windows provides sha256sum. macOS ships shasum.
check=(shasum -a 256 --check)
if ! command -v shasum >/dev/null; then
    check=(sha256sum -c -)
fi
fetch() {
    local name="$1" path="$2" sha="$3"
    if [[ ! -f "$fonts/$name" ]]; then
        curl -fsSL --proto '=https' --retry 2 "$base/$path" -o "$fonts/$name.tmp"
        printf '%s  %s\n' "$sha" "$fonts/$name.tmp" | "${check[@]}"
        mv "$fonts/$name.tmp" "$fonts/$name"
    fi
    printf '%s  %s\n' "$sha" "$fonts/$name" | "${check[@]}"
}
fetch NotoSansCJKsc-Regular.otf OTF/SimplifiedChinese/NotoSansCJKsc-Regular.otf \
    2c76254f6fc379fddfce0a7e84fb5385bb135d3e399294f6eeb6680d0365b74b
fetch NotoSansCJK-LICENSE.txt LICENSE \
    6a73f9541c2de74158c0e7cf6b0a58ef774f5a780bf191f2d7ec9cc53efe2bf2
