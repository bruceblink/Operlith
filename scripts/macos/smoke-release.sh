#!/usr/bin/env bash
# 在一次性 CI 用户会话中安装并启动本轮 DMG 中的应用。
set -euo pipefail

fail() {
    echo "$1" >&2
    exit 1
}

diagnose_startup() {
    local log="$1"
    # 仅输出固定格式的操作名与 panic 计数，避免输出日志正文。
    sed -nE 's/.*operation="?([a-zA-Z0-9_]+)"?.*/operation=\1/p' "$log" |
        grep -E 'operation=(application_|storage_|tool_registry_)' | tail -12 || true
    echo "panic lines: $(grep -ic panic "$log" || true)" >&2
}

stop_process() {
    [[ -n "$pid" ]] || return 0
    kill -TERM "$pid" 2>/dev/null || true
    for _ in {1..25}; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.2
    done
    if kill -0 "$pid" 2>/dev/null; then
        kill -KILL "$pid" 2>/dev/null || true
    fi
    for _ in {1..25}; do
        kill -0 "$pid" 2>/dev/null || break
        sleep 0.2
    done
    if kill -0 "$pid" 2>/dev/null; then
        echo "Test process did not stop" >&2
        return 1
    fi
    wait "$pid" 2>/dev/null || true
    pid=""
}

[[ $# == 1 && "${GITHUB_ACTIONS:-}" == true && "$(uname -m)" == arm64 ]] ||
    fail "Run with a DMG on the macOS ARM64 CI runner"
dmg="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
[[ -f "$dmg" ]] || fail "Release DMG is missing"
data_dir="$HOME/Library/Application Support/app.likanug.operlith"
[[ ! -e "$data_dir" && ! -L "$data_dir" ]] || fail "Operlith data already exists"
if security find-generic-password -s app.likanug.operlith -a master-key >/dev/null 2>&1; then
    fail "Operlith credential already exists"
else
    [[ $? == 44 ]] || fail "Cannot inspect the runner keychain"
fi

work_dir="$(mktemp -d "${RUNNER_TEMP:?}/operlith-smoke.XXXXXXXX")"
mount_dir="$work_dir/mount"
mounted=false
pid=""
started=false
cleanup() {
    local status=$?
    if ! stop_process; then
        echo "Leaving test files in place while the process is running" >&2
        exit 1
    fi
    if [[ "$mounted" == true ]]; then
        if ! hdiutil detach "$mount_dir" -quiet; then
            echo "Failed to detach test DMG: $mount_dir" >&2
            status=1
            mounted=failed
        fi
    fi
    # 只清理预检确认不存在的本轮 CI 数据和凭据。
    if [[ "$started" == true ]]; then
        if [[ -L "$data_dir" ]]; then
            status=1
        else
            rm -rf "$data_dir" || status=1
        fi
        if security find-generic-password -s app.likanug.operlith -a master-key >/dev/null 2>&1; then
            security delete-generic-password -s app.likanug.operlith -a master-key >/dev/null 2>&1 || status=1
        fi
    fi
    if [[ "$mounted" != failed ]]; then
        rm -rf "$work_dir" || status=1
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 143' TERM
mkdir "$mount_dir" "$work_dir/Applications"
hdiutil verify "$dmg" >/dev/null
hdiutil attach "$dmg" -readonly -nobrowse -mountpoint "$mount_dir" >/dev/null
mounted=true
ditto "$mount_dir/Operlith.app" "$work_dir/Applications/Operlith.app"
app="$work_dir/Applications/Operlith.app"
codesign --verify --deep --strict --verbose=2 "$app"
[[ "$(lipo -archs "$app/Contents/MacOS/Operlith")" == arm64 ]] || fail "Unexpected application architecture"
started=true
RUST_LOG=info "$app/Contents/MacOS/Operlith" >"$work_dir/startup.log" 2>&1 &
pid=$!
deadline=$((SECONDS + 60))
while kill -0 "$pid" 2>/dev/null && (( SECONDS < deadline )); do
    if grep -q 'application_window_opened' "$work_dir/startup.log" && grep -q 'storage_open' "$work_dir/startup.log"; then
        echo "DMG application: storage and main window initialized"
        # 成功路径主动清理，异常和信号退出仍由 EXIT trap 清理。
        trap - EXIT
        cleanup
    fi
    sleep 1
done
diagnose_startup "$work_dir/startup.log"
fail "DMG application failed to initialize storage or open its main window"
