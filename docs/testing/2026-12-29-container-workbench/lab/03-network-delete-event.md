# 专属网络删除事件复验

仅在 macOS ARM64 的 Docker Desktop 本机 `desktop-linux` 上使用。测试创建一个无附属容器的内部网络。GPUI 离屏先接收已核对 C0 容器的引导事件，再选择独立网络。删除网络后不手动刷新。测试检查网络事件、列表回读和详情关闭。此实验不使用产品写入入口。

## 准备

在专用 zsh 中按 [C0 准备专用服务](../../2026-12-29-container-c0/lab/stream-test.md#准备专用服务)新建服务，保留 `REPO_DIR`、`LAB_DIR`、`STREAM_ID` 和 `TMP_DIR`。不触发日志。核对完整 ID、名称和三个标签。已有同名资源或身份不匹配时停止。

~~~zsh
setopt pipefail
PROXY_LAB="$REPO_DIR/docs/testing/2026-12-29-container-workbench/lab"
c2_docker() { docker --context desktop-linux "$@"; }
[[ "$(docker context inspect desktop-linux --format '{{.Endpoints.docker.Host}}')" == "unix://$HOME/.docker/run/docker.sock" ]] || exit 1
CURRENT=$(c2_docker compose -f "$LAB_DIR/stream.yaml" ps -q stream) || exit 1
CURRENT=$(c2_docker inspect --format '{{.Id}}' "$CURRENT") || exit 1
[[ "$CURRENT" == "$STREAM_ID" ]] || exit 1
IDENTITY=$(c2_docker inspect --format '{{.Name}} {{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}} {{index .Config.Labels "operlith.c0.fixture"}}' "$STREAM_ID") || exit 1
[[ "$IDENTITY" == "/operlith-c0-stream-5372d56d-stream-1 operlith-c0-stream-5372d56d stream stream-5372d56d" ]] || exit 1
FOUND=$(c2_docker network ls -q --filter 'name=operlith-c0-stream-5372d56d_event-net') || exit 1
[[ -z "$FOUND" ]] || exit 1
(cd "$PROXY_LAB" && python3 -B -m unittest -q test_network_event_proxy test_event_proxy test_resource_proxy) || exit 1
NETWORK_ID=$(c2_docker network create --internal --driver bridge \
  --label operlith.c0.project=operlith-c0-stream-5372d56d \
  --label operlith.c0.resource=event-network-5372d56d \
  operlith-c0-stream-5372d56d_event-net) || exit 1
[[ ${#NETWORK_ID} -eq 64 && "$NETWORK_ID" != *[!0-9a-f]* ]] || exit 1
c2_docker network inspect "$NETWORK_ID" | (cd "$PROXY_LAB" && python3 -B -c '
import json, sys
from network_event_proxy import network_identity
items = json.load(sys.stdin)
if len(items) != 1 or not network_identity(items[0], sys.argv[1]):
    raise SystemExit("网络身份不匹配")
' "$NETWORK_ID") || exit 1
TMP_ROOT=$(cd /tmp && pwd -P)
RUN_DIR=$(mktemp -d "$TMP_ROOT/operlith-c2-events.XXXXXXXX") || exit 1
chmod 700 "$RUN_DIR"
print -r -- "$STREAM_ID $NETWORK_ID $RUN_DIR"
python3 -B "$PROXY_LAB/event_proxy.py" "$RUN_DIR" "$STREAM_ID" --network-id "$NETWORK_ID"
~~~

## 运行

在第二终端输入第一终端的路径和完整 ID。只运行下列测试。它先暂停并恢复已核对的 C0 容器以消费首个事件，再核对独立网络详情。测试重新核对网络身份和空关联后删除该网络。失败时保留退出码，按下节核对清理。

~~~zsh
read "REPO_DIR?请输入仓库绝对路径 "
read "RUN_DIR?请输入本轮私有目录 "
read "STREAM_ID?请输入本轮容器完整 ID "
read "NETWORK_ID?请输入本轮网络完整 ID "
TMP_ROOT=$(cd /tmp && pwd -P)
[[ -f "$REPO_DIR/Cargo.toml" && "${RUN_DIR:h}" == "$TMP_ROOT" && "${RUN_DIR:t}" == operlith-c2-events.* ]] || exit 1
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
[[ ${#NETWORK_ID} -eq 64 && "$NETWORK_ID" != *[!0-9a-f]* ]] || exit 1
[[ "$(uname -s)" == Darwin && "$(uname -m)" == arm64 ]] || exit 1
[[ "$(docker context inspect desktop-linux --format '{{.Endpoints.docker.Host}}')" == "unix://$HOME/.docker/run/docker.sock" ]] || exit 1
PROXY_LAB="$REPO_DIR/docs/testing/2026-12-29-container-workbench/lab"
docker --host "unix://$HOME/.docker/run/docker.sock" network inspect "$NETWORK_ID" |
  (cd "$PROXY_LAB" && python3 -B -c '
import json, sys
from network_event_proxy import network_identity
items = json.load(sys.stdin)
if len(items) != 1 or not network_identity(items[0], sys.argv[1]):
    raise SystemExit("网络身份不匹配")
' "$NETWORK_ID") || exit 1
cd "$REPO_DIR" || exit 1
rustup run stable rustc -Vv
cargo +stable test --offline --locked -p operlith-tool-container --lib --no-run || exit 1
DOCKER_HOST="unix://$RUN_DIR/engine.sock" OPERLITH_TEST_STREAM_ID="$STREAM_ID" \
  OPERLITH_TEST_NETWORK_ID="$NETWORK_ID" python3 -B - <<'PY'
import os, signal, subprocess, sys

command = ["cargo", "+stable", "test", "--offline", "--locked", "-p",
           "operlith-tool-container", "--lib",
           "view::network_event_live_tests::real_network_delete_clears_selected_detail",
           "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"]
process = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                           start_new_session=True, text=True)
try:
    output, _ = process.communicate(timeout=180)
except subprocess.TimeoutExpired:
    os.killpg(process.pid, signal.SIGKILL)
    process.communicate()
    raise SystemExit("测试超过 180 秒，已终止本次测试进程")
print(output, end="")
if process.returncode or "test result: ok. 1 passed; 0 failed; 0 ignored;" not in output:
    sys.exit(1)
PY
TEST_EXIT=$?
print -r -- "测试退出码=$TEST_EXIT"
~~~

必须实际运行并通过 1 项。检查网络事件和列表计数增加、列表为空、详情收起。测试限制在 30 秒周期核对之前完成。关闭后等待两个会话和代理活动流归零。统计文件可按 [事件复验统计](01-event-recovery.md#启动与运行)核对。离屏结果不证明原生窗口行为。

## 清理

在第一终端按 Ctrl+C 停止代理。按 [事件复验清理](01-event-recovery.md#清理)核对并恢复 C0 容器，清理 C0 服务和私有目录。若测试未删除独立网络，仅在下面的完整身份核对通过后删除。网络仍有容器、标签不符或身份不明时停止。

~~~zsh
FOUND=$(c2_docker network ls -q --no-trunc --filter "id=$NETWORK_ID") || exit 1
if [[ -n "$FOUND" ]]; then
  [[ "$FOUND" == "$NETWORK_ID" ]] || exit 1
  c2_docker network inspect "$NETWORK_ID" | (cd "$PROXY_LAB" && python3 -B -c '
import json, sys
from network_event_proxy import network_identity
items = json.load(sys.stdin)
if len(items) != 1 or not network_identity(items[0], sys.argv[1]):
    raise SystemExit("网络身份不匹配")
' "$NETWORK_ID") || exit 1
  c2_docker network rm "$NETWORK_ID" || exit 1
fi
FOUND=$(c2_docker network ls -q --no-trunc --filter "id=$NETWORK_ID") || exit 1
[[ -z "$FOUND" ]] || exit 1
~~~
