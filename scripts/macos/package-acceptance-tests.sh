#!/usr/bin/env bash
# 使用已构建的 ARM64 程序检查验收包，不启动应用。
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "Usage: $0 <arm64-debug-binary>" >&2
    exit 1
fi

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/operlith-package-test.XXXXXX")"
trap 'rm -rf "$WORK_DIR"' EXIT
APP="$WORK_DIR/Operlith Acceptance.app"
PLIST="$APP/Contents/Info.plist"

bash "$SCRIPT_DIR/package-acceptance.sh" "$1" "$WORK_DIR"
for entry in \
    'CFBundleIdentifier:app.likanug.operlith.acceptance' \
    'CFBundleExecutable:Operlith Acceptance' \
    'CFBundleName:Operlith Acceptance' \
    'CFBundleIconFile:operlith.icns'; do
    key="${entry%%:*}"
    expected="${entry#*:}"
    actual="$(/usr/libexec/PlistBuddy -c "Print :$key" "$PLIST")"
    if [[ "$actual" != "$expected" ]]; then
        echo "$key: expected '$expected', got '$actual'." >&2
        exit 1
    fi
done
[[ -s "$APP/Contents/Resources/operlith.icns" ]]
[[ "$(lipo -archs "$APP/Contents/MacOS/Operlith Acceptance")" == "arm64" ]]
codesign --verify --deep --strict "$APP"

if bash "$SCRIPT_DIR/package-acceptance.sh" "$1" "$WORK_DIR" >/dev/null 2>&1; then
    echo "The packager overwrote an existing application." >&2
    exit 1
fi
codesign --verify --deep --strict "$APP"
echo "macOS acceptance packaging tests passed."
