#!/usr/bin/env bash
# 使用已构建的 ARM64 调试程序生成本机验收应用。已有应用保持不变。
set -euo pipefail

if [[ $# != 2 ]]; then
    echo "Usage: $0 <arm64-debug-binary> <output-directory>" >&2
    exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BINARY="$1"
OUTPUT_DIR="$2"
APP="$OUTPUT_DIR/Operlith Acceptance.app"

if [[ ! -f "$BINARY" || ! -x "$BINARY" ]]; then
    echo "Executable not found: $BINARY" >&2
    exit 1
fi
if [[ "$(lipo -archs "$BINARY")" != "arm64" ]]; then
    echo "The acceptance binary must be ARM64." >&2
    exit 1
fi
mkdir -p "$OUTPUT_DIR"
if [[ -e "$APP" || -L "$APP" ]]; then
    echo "Output already exists: $APP" >&2
    exit 1
fi

WORK_DIR="$(mktemp -d "$OUTPUT_DIR/.operlith-acceptance.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT
STAGED_APP="$WORK_DIR/Operlith Acceptance.app"
CONTENTS="$STAGED_APP/Contents"
mkdir -p "$CONTENTS/MacOS" "$CONTENTS/Resources"
cp "$BINARY" "$CONTENTS/MacOS/Operlith Acceptance"
cmp -s "$BINARY" "$CONTENTS/MacOS/Operlith Acceptance"
bash "$SCRIPT_DIR/build-icon.sh" "$CONTENTS/Resources/operlith.icns"

cat > "$CONTENTS/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>Operlith Acceptance</string>
    <key>CFBundleDisplayName</key>
    <string>Operlith Acceptance</string>
    <key>CFBundleIdentifier</key>
    <string>app.likanug.operlith.acceptance</string>
    <key>CFBundleExecutable</key>
    <string>Operlith Acceptance</string>
    <key>CFBundleIconFile</key>
    <string>operlith.icns</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>12.0</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
PLIST

plutil -lint "$CONTENTS/Info.plist" >/dev/null
iconutil -c iconset "$CONTENTS/Resources/operlith.icns" -o "$WORK_DIR/verify.iconset"
codesign --force --sign - "$STAGED_APP"
codesign --verify --deep --strict "$STAGED_APP"
[[ "$(lipo -archs "$CONTENTS/MacOS/Operlith Acceptance")" == "arm64" ]]
mv "$STAGED_APP" "$APP"
echo "Verified acceptance application: $APP"
