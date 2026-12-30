# 容器事件断连与恢复复现

本实验只使用 macOS 本机 Docker Desktop 的专属 C0 合成容器。代理只读本机固定 socket，核对完整 ID、名称和三个标签。测试只对该容器执行暂停和恢复。不要复用用户资源，不要停止用户 Engine。

## 准备

在专用 zsh 终端进入 [C0 准备专用服务](../../2026-12-29-container-c0/lab/stream-test.md#准备专用服务) 所在目录，按该节新建服务并核对身份。只执行准备步骤，不触发日志。若项目已有同名资源、镜像缺失或身份不匹配，停止操作。

保留准备步骤中的 `REPO_DIR`、`LAB_DIR`、`STREAM_ID` 和 `TMP_DIR`。在同一终端运行离线代理测试并创建私有目录。

```zsh
C0_LAB="$LAB_DIR"
PROXY_LAB="$REPO_DIR/docs/testing/2026-12-29-container-workbench/lab"
[[ -f "$PROXY_LAB/event_proxy.py" && -f "$PROXY_LAB/test_event_proxy.py" ]] || exit 1
(cd "$PROXY_LAB" && python3 -B -m unittest -v test_event_proxy) || exit 1
TMP_ROOT=$(cd /tmp && pwd -P)
[[ -d "$TMP_ROOT" ]] || exit 1
RUN_DIR=$(mktemp -d "$TMP_ROOT/operlith-c2-events.XXXXXXXX") || exit 1
chmod 700 "$RUN_DIR"
print -r -- "$RUN_DIR"
```

核对上下文仍指向 `unix://$HOME/.docker/run/docker.sock`，并核对本轮容器身份。检查失败时停止。

```zsh
[[ "$(docker context inspect desktop-linux --format '{{.Endpoints.docker.Host}}')" == "unix://$HOME/.docker/run/docker.sock" ]] || exit 1
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
CURRENT=$(docker --context desktop-linux compose -f "$C0_LAB/stream.yaml" ps -q stream)
[[ -n "$CURRENT" ]] || exit 1
CURRENT=$(docker --context desktop-linux inspect --format '{{.Id}}' "$CURRENT")
[[ "$CURRENT" == "$STREAM_ID" ]] || exit 1
IDENTITY=$(docker --context desktop-linux inspect --format '{{.Name}} {{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}} {{index .Config.Labels "operlith.c0.fixture"}}' "$STREAM_ID")
[[ "$IDENTITY" == "/operlith-c0-stream-5372d56d-stream-1 operlith-c0-stream-5372d56d stream stream-5372d56d" ]] || exit 1
```

## 启动与运行

在第一终端启动代理并保持运行。代理创建 `0600` 的 socket 和模式文件，原子更新同权限的统计文件。目录权限必须为 `0700`。代理只允许固定版本、目标容器列表、详情和事件读取。

```zsh
python3 -B "$PROXY_LAB/event_proxy.py" "$RUN_DIR" "$STREAM_ID"
```

两项测试分两轮运行。每轮按[准备专用服务](../../2026-12-29-container-c0/lab/stream-test.md#准备专用服务)新建容器，核对身份并启动新的私有代理。第一轮验证容器列表，第二轮验证已选容器详情。每轮结束后先核对统计并清理，再准备下一轮。不要复用容器或并行运行。

在第二终端输入第一终端的目录和完整 ID。测试自行核对身份，并只暂停和恢复该合成容器。测试通过模式文件模拟断线、事件拒绝和丢失。

```zsh
read "REPO_DIR?请输入仓库绝对路径 "
read "RUN_DIR?请输入本轮私有目录绝对路径 "
read "STREAM_ID?请输入本轮完整容器 ID "
TMP_ROOT=$(cd /tmp && pwd -P)
[[ -f "$REPO_DIR/Cargo.toml" && "${RUN_DIR:h}" == "$TMP_ROOT" && "${RUN_DIR:t}" == operlith-c2-events.* ]] || exit 1
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
cd "$REPO_DIR" || exit 1
rustup run stable rustc -Vv
DOCKER_HOST="unix://$RUN_DIR/engine.sock" OPERLITH_TEST_STREAM_ID="$STREAM_ID" \
  cargo +stable test --locked -p operlith-tool-container --lib \
  view::event_recovery_live_tests::real_stream_disconnect_and_reconcile \
  -- --ignored --exact --nocapture --test-threads=1
TEST_EXIT=$?
print -r -- "测试退出码=$TEST_EXIT"
```

第一轮必须实际运行 1 个测试且 1 个通过。零用例即使退出码为 0 也不算通过。核对统计并完成清理后，重新准备专属容器和代理。第二轮在测试终端输入新目录和新完整 ID，按下列命令运行。

```zsh
read "RUN_DIR?请输入第二轮私有目录绝对路径 "
read "STREAM_ID?请输入第二轮完整容器 ID "
TMP_ROOT=$(cd /tmp && pwd -P)
[[ "${RUN_DIR:h}" == "$TMP_ROOT" && "${RUN_DIR:t}" == operlith-c2-events.* ]] || exit 1
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
cd "$REPO_DIR" || exit 1
rustup run stable rustc -Vv
DOCKER_HOST="unix://$RUN_DIR/engine.sock" OPERLITH_TEST_STREAM_ID="$STREAM_ID" \
  cargo +stable test --locked -p operlith-tool-container --lib \
  view::event_recovery_live_tests::real_selected_detail_reconciles_after_disconnect \
  -- --ignored --exact --nocapture --test-threads=1
TEST_EXIT=$?
print -r -- "测试退出码=$TEST_EXIT"
```

第二轮也必须实际运行 1 个测试且 1 个通过。两轮均执行下方统计核对和清理。

测试退出后核对统计。活动事件流必须归零，模式必须恢复为 `online`。等待超时时保留结果并检查进程，不继续清理未知资源。

```zsh
python3 -B - "$RUN_DIR/stats.json" <<'PY'
import json, os, pathlib, stat, sys, time

path = pathlib.Path(sys.argv[1])
deadline = time.monotonic() + 5
while True:
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) != 0o600:
        raise SystemExit("统计文件权限无效")
    values = json.loads(path.read_text())
    if values["mode"] == "online" and values["event_active"] == 0:
        break
    if time.monotonic() >= deadline:
        raise SystemExit("事件流或模式尚未恢复")
    time.sleep(0.1)
for key in ("mode", "event_subscriptions", "event_active", "forwarded", "dropped",
            "list_requests", "detail_requests", "denied", "offline_requests", "offline_streams"):
    print(key, values[key])
PY
```

## 清理

先停止测试进程，再在第一终端按 Ctrl+C 停止代理。确认 socket 已删除，保留本轮需要的计数和退出码。若测试异常退出，先核对容器状态，按测试说明恢复本次暂停的专属容器。

按 [C0 清理](../../2026-12-29-container-c0/lab/stream-test.md#清理) 核对完整 ID、名称和三个标签后，仅清理本次 Compose 项目。核对失败时停止。私有目录只删除本次代理创建的文件，含其他文件时停止并核对。

```zsh
CURRENT=$(docker --context desktop-linux ps -aq --no-trunc --filter 'label=com.docker.compose.project=operlith-c0-stream-5372d56d')
[[ "$CURRENT" == "$STREAM_ID" ]] || exit 1
IDENTITY=$(docker --context desktop-linux inspect --format '{{.Name}} {{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}} {{index .Config.Labels "operlith.c0.fixture"}}' "$STREAM_ID")
[[ "$IDENTITY" == "/operlith-c0-stream-5372d56d-stream-1 operlith-c0-stream-5372d56d stream stream-5372d56d" ]] || exit 1
STATE=$(docker --context desktop-linux inspect --format '{{.State.Running}} {{.State.Paused}}' "$STREAM_ID")
case "$STATE" in
  "true true") docker --context desktop-linux unpause "$STREAM_ID" || exit 1 ;;
  "true false") ;;
  *) exit 1 ;;
esac
```

完成 C0 清理后，核对专属目录内容。确认仅有本轮文件再执行。

```zsh
TMP_ROOT=$(cd /tmp && pwd -P)
[[ "${RUN_DIR:h}" == "$TMP_ROOT" && "${RUN_DIR:t}" == operlith-c2-events.* && -d "$RUN_DIR" && ! -L "$RUN_DIR" ]] || exit 1
[[ ! -e "$RUN_DIR/engine.sock" ]] || exit 1
python3 -B - "$RUN_DIR" <<'PY' || exit 1
import os, pathlib, re, stat, sys

root = pathlib.Path(sys.argv[1])
info = root.lstat()
if (not re.fullmatch(r"operlith-c2-events\.[A-Za-z0-9]+", root.name)
        or root.parent != pathlib.Path("/tmp").resolve()
        or root.resolve() != root or info.st_uid != os.getuid()
        or stat.S_IMODE(info.st_mode) != 0o700
        or set(os.listdir(root)) - {"mode", "stats.json"}):
    raise SystemExit("目录内容或权限不符，停止清理")
for path in root.iterdir():
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) != 0o600:
        raise SystemExit("文件权限不符，停止清理")
PY
rm -f -- "$RUN_DIR/mode" "$RUN_DIR/stats.json"
rmdir -- "$RUN_DIR"
```

本实验验证专属容器的真实事件、列表和已选容器详情回读。代理模拟传输中断、事件拒绝和事件丢失。离屏结果不证明原生窗口、物理输入或其他资源详情。保留测试退出码和匿名计数，失败时先分析原因再用新容器复验。
