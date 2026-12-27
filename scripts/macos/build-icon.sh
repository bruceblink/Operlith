#!/usr/bin/env bash
# 从应用 SVG 生成 macOS ICNS，供正式打包和本机验收共用。
set -euo pipefail

if [[ $# != 1 || -z "$1" ]]; then
    echo "Usage: $0 <output.icns>" >&2
    exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
SVG="$SCRIPT_DIR/../icons/operlith.svg"
OUTPUT="$1"
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/operlith-icon.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT
ICONSET="$WORK_DIR/operlith.iconset"
mkdir "$ICONSET"

for size in 16 32 128 256 512; do
    sips -s format png -Z "$size" "$SVG" \
        --out "$ICONSET/icon_${size}x${size}.png" >/dev/null
    sips -s format png -Z "$((size * 2))" "$SVG" \
        --out "$ICONSET/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$OUTPUT"
[[ -s "$OUTPUT" ]] || { echo "ICNS generation failed: $OUTPUT" >&2; exit 1; }
