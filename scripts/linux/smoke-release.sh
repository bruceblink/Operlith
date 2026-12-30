#!/usr/bin/env bash
# 在独立 CI 会话中安装本轮 deb，启动 deb 与 AppImage，再清理安装。
set -euo pipefail

fail() {
    echo "$1" >&2
    exit 1
}

active_pid=""
stop_process() {
    [[ -n "$active_pid" ]] || return 0
    kill -TERM -- "-$active_pid" 2>/dev/null || true
    for _ in {1..25}; do
        kill -0 -- "-$active_pid" 2>/dev/null || break
        sleep 0.2
    done
    kill -KILL -- "-$active_pid" 2>/dev/null || true
    for _ in {1..25}; do
        kill -0 "$active_pid" 2>/dev/null || break
        sleep 0.2
    done
    if kill -0 "$active_pid" 2>/dev/null; then
        echo "Test process did not stop" >&2
        return 1
    fi
    wait "$active_pid" 2>/dev/null || true
    active_pid=""
}

package_installed() {
    local status
    # dpkg-query 负责展开此格式字段。
    # shellcheck disable=SC2016
    status="$(dpkg-query -W -f='${Status}' operlith 2>/dev/null || true)"
    [[ "$status" == "install ok installed" ]]
}

diagnose_startup() {
    local log="$1"
    # 仅输出固定格式的操作名与 panic 计数，避免输出日志正文。
    sed -nE 's/.*operation="?([a-zA-Z0-9_]+)"?.*/operation=\1/p' "$log" |
        grep -E 'operation=(application_|storage_|tool_registry_)' | tail -12 || true
    echo "panic lines: $(grep -ic panic "$log" || true)" >&2
}

smoke_binary() {
    local executable="$1" label="$2" log="$3" deadline
    setsid "$executable" >"$log" 2>&1 &
    active_pid=$!
    deadline=$((SECONDS + 60))
    while kill -0 "$active_pid" 2>/dev/null && (( SECONDS < deadline )); do
        if grep -q 'application_window_opened' "$log" && grep -q 'storage_open' "$log"; then
            stop_process
            echo "$label: storage and main window initialized"
            return 0
        fi
        sleep 1
    done
    diagnose_startup "$log"
    stop_process
    fail "$label: main window or storage initialization failed"
}

if [[ "${1:-}" == --session ]]; then
    [[ $# == 3 ]] || fail "Expected installed binary and AppImage"
    trap stop_process EXIT
    trap 'exit 143' TERM
    keyring_password="$(head -c 32 /dev/urandom | base64)"
    printf '%s\n' "$keyring_password" | gnome-keyring-daemon --components=secrets --daemonize --unlock
    unset keyring_password
    export RUST_LOG=info WGPU_BACKEND=gl LIBGL_ALWAYS_SOFTWARE=1 GALLIUM_DRIVER=llvmpipe
    unset WAYLAND_DISPLAY
    smoke_binary "$2" deb "$XDG_DATA_HOME/deb.log"
    export APPIMAGE_EXTRACT_AND_RUN=1
    smoke_binary "$3" "AppImage (extracted runtime)" "$XDG_DATA_HOME/appimage.log"
    exit 0
fi

[[ $# == 2 && "${GITHUB_ACTIONS:-}" == true && "$(uname -m)" == x86_64 ]] ||
    fail "Run with a deb and AppImage on the Linux x86_64 CI runner"
deb="$(realpath "$1")"
appimage="$(realpath "$2")"
[[ -f "$deb" && -x "$appimage" ]] || fail "Release packages are missing"
if package_installed; then
    fail "Operlith is already installed"
fi
work_dir="$(mktemp -d "${RUNNER_TEMP:?}/operlith-smoke.XXXXXXXX")"
install_attempted=false
cleanup() {
    local status=$?
    if [[ "$install_attempted" == true ]]; then
        sudo dpkg --remove operlith || status=1
        if package_installed; then
            status=1
        fi
    fi
    rm -rf "$work_dir"
    exit "$status"
}
trap cleanup EXIT
mkdir -m 700 "$work_dir/data" "$work_dir/config" "$work_dir/runtime" "$work_dir/cache"
export XDG_DATA_HOME="$work_dir/data" XDG_CONFIG_HOME="$work_dir/config"
export XDG_RUNTIME_DIR="$work_dir/runtime" XDG_CACHE_HOME="$work_dir/cache"
install_attempted=true
sudo dpkg --install "$deb"
[[ -x /usr/bin/operlith ]] || fail "Installed executable is missing"
dbus-run-session -- xvfb-run --auto-servernum --server-args='-screen 0 1600x1000x24' \
    timeout --kill-after=5s 150s bash "$0" --session /usr/bin/operlith "$appimage"
