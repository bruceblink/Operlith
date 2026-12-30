# 端点地址切换与迟到列表复验

本实验只用于 macOS ARM64 的本机 Docker Desktop。两个私有代理访问同一 Engine 上不同的专属容器。测试保持配置 ID，变更地址并创建新会话。结果不代表两个独立引擎或真实授权策略变化。

## 准备

在专用 zsh 中按 [C0 准备专用服务](../../2026-12-29-container-c0/lab/stream-test.md#准备专用服务)新建 A。保留 `REPO_DIR`、`LAB_DIR`、`STREAM_ID` 和 `TMP_DIR`。不触发日志。若项目已有资源、上下文不是本机 socket 或身份不匹配，停止操作。

下面只启动 B 的 `api` 服务。先确认 B 项目没有容器、网络和卷。

~~~zsh
setopt pipefail
PROXY_LAB="$REPO_DIR/docs/testing/2026-12-29-container-workbench/lab"
c2_docker() { docker --context desktop-linux "$@"; }
[[ "$(uname -s)" == Darwin && "$(uname -m)" == arm64 ]] || exit 1
[[ "$(docker context inspect desktop-linux --format '{{.Endpoints.docker.Host}}')" == "unix://$HOME/.docker/run/docker.sock" ]] || exit 1
for KIND in container network volume; do
  if [[ "$KIND" == container ]]; then FLAG=-aq; else FLAG=-q; fi
  FOUND=$(c2_docker "$KIND" ls "$FLAG" --filter 'label=com.docker.compose.project=operlith-c0-5372d56d') || exit 1
  [[ -z "$FOUND" ]] || exit 1
done
FOUND=$(c2_docker container ls -aq --filter 'name=operlith-c0-5372d56d-api-1') || exit 1
[[ -z "$FOUND" ]] || exit 1
FOUND=$(c2_docker network ls -q --filter 'name=operlith-c0-5372d56d_default') || exit 1
[[ -z "$FOUND" ]] || exit 1
c2_docker compose -f "$LAB_DIR/compose.yaml" up -d --wait api || exit 1
SHORT_ID=$(c2_docker compose -f "$LAB_DIR/compose.yaml" ps -q api) || exit 1
SECOND_ID=$(c2_docker container inspect --format '{{.Id}}' "$SHORT_ID") || exit 1
[[ ${#SECOND_ID} -eq 64 && "$SECOND_ID" != *[!0-9a-f]* && "$SECOND_ID" != "$STREAM_ID" ]] || exit 1
c2_docker container inspect "$SECOND_ID" | python3 -B -c '
import json, sys
items = json.load(sys.stdin)
if len(items) != 1:
    raise SystemExit("容器数量不匹配")
c = items[0]
labels = c["Config"]["Labels"]
host = c["HostConfig"]
if not (c["Id"] == sys.argv[1] and c["Name"] == "/operlith-c0-5372d56d-api-1"
        and c["Config"]["Image"] == "alpine:3.20" and c["State"]["Running"]
        and labels.get("com.docker.compose.project") == "operlith-c0-5372d56d"
        and labels.get("com.docker.compose.service") == "api"
        and not host.get("PortBindings") and not host.get("PublishAllPorts")
        and not host.get("Privileged") and not c["Mounts"]):
    raise SystemExit("B 容器身份或配置不匹配")
' "$SECOND_ID" || exit 1
(cd "$PROXY_LAB" && python3 -B -m unittest -q test_endpoint_hold test_network_event_proxy test_event_proxy test_resource_proxy) || exit 1
TMP_ROOT=$(cd /tmp && pwd -P)
RUN_DIR=$(mktemp -d "$TMP_ROOT/operlith-c2-events.XXXXXXXX") || exit 1
chmod 700 "$RUN_DIR"
python3 -B "$PROXY_LAB/endpoint_proxy.py" "$RUN_DIR" "$STREAM_ID" >/dev/null 2>&1 &
A_PID=$!
python3 -B "$REPO_DIR/docs/testing/2026-12-29-container-c0/lab/readonly_socket.py" "$RUN_DIR/engine-b.sock" >/dev/null 2>&1 &
B_PID=$!
for n in {1..50}; do
  kill -0 "$A_PID" && kill -0 "$B_PID" || exit 1
  [[ -S "$RUN_DIR/engine.sock" && -S "$RUN_DIR/engine-b.sock" ]] && break
  sleep 0.1
done
[[ -S "$RUN_DIR/engine.sock" && -S "$RUN_DIR/engine-b.sock" ]] || exit 1
print -r -- "$RUN_DIR $STREAM_ID $SECOND_ID"
~~~

## 运行

在第二终端输入本轮私有目录和两个完整 ID。测试先读取 A，再延迟一次已核对的真实列表响应。B 草稿测试成功后采用 B，读取并选中 B。释放 A 后检查旧结果未覆盖 B。代理最多等待 12 秒。外层进程限时 180 秒。

~~~zsh
read "REPO_DIR?请输入仓库绝对路径 "
read "RUN_DIR?请输入本轮私有目录 "
read "STREAM_ID?请输入 A 完整 ID "
read "SECOND_ID?请输入 B 完整 ID "
TMP_ROOT=$(cd /tmp && pwd -P)
[[ -f "$REPO_DIR/Cargo.toml" && "${RUN_DIR:h}" == "$TMP_ROOT" && "${RUN_DIR:t}" == operlith-c2-events.* ]] || exit 1
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
[[ ${#SECOND_ID} -eq 64 && "$SECOND_ID" != *[!0-9a-f]* && "$SECOND_ID" != "$STREAM_ID" ]] || exit 1
cd "$REPO_DIR" || exit 1
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-tool-container --lib --no-run || exit 1
DOCKER_HOST="unix://$RUN_DIR/engine.sock" OPERLITH_TEST_STREAM_ID="$STREAM_ID" \
  OPERLITH_TEST_SECOND_CONTAINER_ID="$SECOND_ID" python3 -B - <<'PY'
import os, signal, subprocess, sys

command = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-tool-container",
           "--lib", "view::endpoint_switch_live_tests::real_endpoint_switch_rejects_delayed_list",
           "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"]
process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                           start_new_session=True, text=True)
try:
    output, _ = process.communicate(timeout=180)
except subprocess.TimeoutExpired:
    os.killpg(process.pid, signal.SIGKILL)
    process.communicate()
    raise SystemExit("测试超过 180 秒，已终止本次进程组")
print(output, end="")
if process.returncode or "test result: ok. 1 passed; 0 failed; 0 ignored;" not in output:
    sys.exit(1)
PY
TEST_EXIT=$?
print -r -- "测试退出码=$TEST_EXIT"
~~~

必须实际运行并通过 1 项。核对代理 `held=1`、`hold_attempts=1`、`hold_sent + hold_cancelled = 1`、`hold_expired=0`，并确认 `event_active=0`。发送成功只表示代理写入 socket。测试检查旧会话读取归零、B 列表与详情仍对应 B。超时、身份不符或测试失败时停止，不扩大访问范围。

## 清理

在第一终端停止本次启动的两个代理进程并等待退出。确认两个 socket 已消失。核对私有目录归属、权限和文件清单后，仅删除本轮 `mode` 和 `stats.json`，再移除空目录。参见[事件实验清理](01-event-recovery.md#清理)。目录含其他文件时停止。

清理 B 前重新核对完整 ID、名称、项目和服务标签。核对该项目仅含本轮容器及其默认网络，网络无其他容器，且没有项目卷。核对不通过时停止。随后执行：

~~~zsh
FOUND=$(c2_docker ps -aq --no-trunc --filter 'label=com.docker.compose.project=operlith-c0-5372d56d') || exit 1
[[ "$FOUND" == "$SECOND_ID" ]] || exit 1
IDENTITY=$(c2_docker inspect --format '{{.Name}} {{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}}' "$SECOND_ID") || exit 1
[[ "$IDENTITY" == "/operlith-c0-5372d56d-api-1 operlith-c0-5372d56d api" ]] || exit 1
NETWORK=$(c2_docker network ls -q --no-trunc --filter 'label=com.docker.compose.project=operlith-c0-5372d56d') || exit 1
[[ -n "$NETWORK" && "$NETWORK" != *$'\n'* ]] || exit 1
c2_docker network inspect "$NETWORK" | python3 -B -c '
import json, sys
items = json.load(sys.stdin)
if len(items) != 1:
    raise SystemExit("网络数量不匹配")
n = items[0]
if not (n["Name"] == "operlith-c0-5372d56d_default"
        and n["Labels"].get("com.docker.compose.project") == "operlith-c0-5372d56d"
        and set(n.get("Containers") or {}) == {sys.argv[1]}):
    raise SystemExit("网络身份或关联不匹配")
' "$SECOND_ID" || exit 1
FOUND=$(c2_docker volume ls -q --filter 'label=com.docker.compose.project=operlith-c0-5372d56d') || exit 1
[[ -z "$FOUND" ]] || exit 1
c2_docker compose -f "$LAB_DIR/compose.yaml" down || exit 1
for KIND in container network volume; do
  if [[ "$KIND" == container ]]; then FLAG=-aq; else FLAG=-q; fi
  FOUND=$(c2_docker "$KIND" ls "$FLAG" --filter 'label=com.docker.compose.project=operlith-c0-5372d56d') || exit 1
  [[ -z "$FOUND" ]] || exit 1
done
~~~

最后按 [C0 清理](../../2026-12-29-container-c0/lab/stream-test.md#清理)核对并清理 A 和 `TMP_DIR`。测试不写入其他资源。测试未通过时保留匿名计数与退出码。
