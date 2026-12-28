#!/bin/bash
# Use the same native bridge and framework as the release, with disposable bundles.
set -euo pipefail
cd "$(dirname "$0")/.."
sparkle="$(scripts/setup-sparkle.sh)"
FJORDCUT_SPARKLE_DIR="$sparkle" cargo build --locked --release --features ui-test
python3 tests/updater.py "${CARGO_TARGET_DIR:-target}/release/fjordcut" "$sparkle"
