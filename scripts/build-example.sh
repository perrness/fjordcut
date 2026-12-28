#!/bin/bash
# Five still shots with extra source handles for trimming. No network.
set -euo pipefail
cd "$(dirname "$0")/.."
target="${CARGO_TARGET_DIR:-target}"
bin="${FFMPEG:-$target/fjord-media/ffmpeg}"
out="$target/fjord-example"
mkdir -p "$out"
make_shot() {
    local source="$1" file="$out/$2.mp4" view="$3"
    if [[ -s "$file" && "$file" -nt "$source" && "$file" -nt "$0" && "$file" -nt "$bin" ]]; then return; fi
    "$bin" -nostdin -loglevel error -y -framerate 25 -i "$source" \
        -an -vf "$view,setsar=1,format=yuv420p,tpad=stop_mode=clone:stop_duration=5" \
        -t 5 -c:v libx264 -threads 3 -preset fast -tune stillimage -crf 18 -g 125 \
        -color_primaries bt709 -color_trc bt709 -colorspace bt709 -movflags +faststart \
        -f mp4 "$file.tmp"
    mv "$file.tmp" "$file"
}
make_shot assets/fjord.png Sognefjorden "scale=1920:1080"
make_shot assets/coast.png Elva "crop=816:459:10:6,scale=1280:720"
make_shot assets/coast.png Naustet "crop=816:459:846:6,scale=1280:720"
make_shot assets/coast.png Fossen "crop=816:459:10:476,scale=1280:720"
make_shot assets/coast.png Utsikten "crop=816:459:846:476,scale=1280:720"
install -m 644 assets/Etterglod.mp3 assets/Fossefall.mp3 "$out/"
