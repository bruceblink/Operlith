# 容器资源详情断连恢复复现

本实验增加镜像、网络和数据卷详情的独立复验。原有[五轮事件与指标实验](01-event-recovery.md)保持不变。仅在 macOS ARM64、Docker Desktop 的 `desktop-linux` 上运行。代理只转发固定的只读请求，不接触业务资源。

## 准备

在仓库根目录打开专用 zsh。以下命令失败时停止，不删除已有资源。基础配置来自 [C0 服务配置](../../2026-12-29-container-c0/lab/stream.yaml)，附加配置为 [resources.yaml](resources.yaml)。

```zsh
setopt pipefail
REPO_DIR=$(pwd -P)
C0_LAB="$REPO_DIR/docs/testing/2026-12-29-container-c0/lab"
PROXY_LAB="$REPO_DIR/docs/testing/2026-12-29-container-workbench/lab"
PROJECT=operlith-c0-stream-5372d56d
NETWORK_NAME="${PROJECT}_resources-net"
VOLUME_NAME="${PROJECT}_resources-vol"
c2_docker() { docker --context desktop-linux "$@"; }
c2_compose() { c2_docker compose -f "$C0_LAB/stream.yaml" -f "$PROXY_LAB/resources.yaml" "$@"; }
[[ "$(uname -s)" == Darwin && "$(uname -m)" == arm64 && -f "$REPO_DIR/Cargo.toml" ]] || exit 1
[[ "$(docker context inspect desktop-linux --format '{{.Endpoints.docker.Host}}')" == "unix://$HOME/.docker/run/docker.sock" ]] || exit 1
IMAGE_ID=$(c2_docker image inspect alpine:3.20 --format '{{.Id}}') || exit 1
[[ ${#IMAGE_ID} -eq 71 && "$IMAGE_ID" == sha256:* && "${IMAGE_ID#sha256:}" != *[!0-9a-f]* ]] || exit 1
FOUND=$(c2_docker ps -aq --no-trunc --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ -z "$FOUND" ]] || exit 1
FOUND=$(c2_docker ps -aq --no-trunc --filter "name=${PROJECT}-stream-1") || exit 1
[[ -z "$FOUND" ]] || exit 1
FOUND=$(c2_docker network ls -q --no-trunc --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ -z "$FOUND" ]] || exit 1
FOUND=$(c2_docker volume ls -q --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ -z "$FOUND" ]] || exit 1
FOUND=$(c2_docker network ls -q --filter "name=$NETWORK_NAME") || exit 1
[[ -z "$FOUND" ]] || exit 1
FOUND=$(c2_docker volume ls -q --filter "name=$VOLUME_NAME") || exit 1
[[ -z "$FOUND" ]] || exit 1
(cd "$PROXY_LAB" && python3 -B -m unittest -v test_resource_proxy test_event_proxy) || exit 1
```

核对合并后的配置。命令只检查配置，不启动服务。基础配置中的无网络设置应已被替换。测试卷使用只读挂载，并禁止从镜像复制内容。

```zsh
c2_compose config --format json | python3 -B -c '
import json, sys
c = json.load(sys.stdin)
s = c["services"]["stream"]
v = s["volumes"]
ok = (c["name"] == "operlith-c0-stream-5372d56d" and set(c["services"]) == {"stream"}
      and s["image"] == "alpine:3.20" and s["restart"] == "unless-stopped"
      and not s.get("ports") and not s.get("network_mode")
      and set(s["networks"]) == {"resources-net"}
      and c["networks"]["resources-net"]["internal"] is True
      and len(v) == 1 and v[0]["source"] == "resources-vol"
      and v[0]["target"] == "/operlith-c0-empty" and v[0]["read_only"] is True
      and v[0]["volume"]["nocopy"] is True
      and c["networks"]["resources-net"]["labels"]["operlith.c0.resource"] == "network-5372d56d"
      and c["volumes"]["resources-vol"]["labels"]["operlith.c0.resource"] == "volume-5372d56d")
if not ok:
    raise SystemExit("合并配置不符合专属实验要求")
print("合并配置检查通过")
' || exit 1
```

## 启动并核对专属资源

仅在上述检查通过后创建本轮资源。记录完整容器 ID、网络 ID 和卷创建时间。核对失败时停止，不继续启动代理。

```zsh
c2_compose up -d --wait || exit 1
STREAM_SHORT_ID=$(c2_compose ps -q stream) || exit 1
[[ -n "$STREAM_SHORT_ID" ]] || exit 1
STREAM_ID=$(c2_docker inspect --format '{{.Id}}' "$STREAM_SHORT_ID") || exit 1
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
FOUND=$(c2_docker ps -aq --no-trunc --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ "$FOUND" == "$STREAM_ID" ]] || exit 1
NETWORK_ID=$(c2_docker inspect "$STREAM_ID" | python3 -B -c '
import json, sys
c = json.load(sys.stdin)[0]
project, network, volume, image = sys.argv[1:]
labels = c["Config"]["Labels"]
networks = c["NetworkSettings"]["Networks"]
mounts = c["Mounts"]
ok = (c["Name"] == "/" + project + "-stream-1" and c["Image"] == image
      and c["Config"]["Image"] == "alpine:3.20"
      and labels.get("com.docker.compose.project") == project
      and labels.get("com.docker.compose.service") == "stream"
      and labels.get("operlith.c0.fixture") == "stream-5372d56d"
      and c["HostConfig"]["RestartPolicy"]["Name"] == "unless-stopped"
      and not c["HostConfig"].get("PortBindings") and not c["HostConfig"].get("PublishAllPorts")
      and set(networks) == {network} and len(mounts) == 1
      and mounts[0]["Type"] == "volume" and mounts[0]["Name"] == volume
      and mounts[0]["Destination"] == "/operlith-c0-empty" and mounts[0]["RW"] is False)
if not ok:
    raise SystemExit("容器身份或配置不匹配")
print(networks[network]["NetworkID"])
' "$PROJECT" "$NETWORK_NAME" "$VOLUME_NAME" "$IMAGE_ID") || exit 1
[[ ${#NETWORK_ID} -eq 64 && "$NETWORK_ID" != *[!0-9a-f]* ]] || exit 1
FOUND=$(c2_docker network ls -q --no-trunc --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ "$FOUND" == "$NETWORK_ID" ]] || exit 1
FOUND=$(c2_docker volume ls -q --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ "$FOUND" == "$VOLUME_NAME" ]] || exit 1
NET_IDENTITY=$(c2_docker network inspect --format '{{.Name}} {{.Internal}} {{index .Labels "com.docker.compose.project"}} {{index .Labels "operlith.c0.resource"}}' "$NETWORK_ID") || exit 1
[[ "$NET_IDENTITY" == "$NETWORK_NAME true $PROJECT network-5372d56d" ]] || exit 1
VOL_IDENTITY=$(c2_docker volume inspect --format '{{.Name}} {{index .Labels "com.docker.compose.project"}} {{index .Labels "operlith.c0.resource"}}' "$VOLUME_NAME") || exit 1
[[ "$VOL_IDENTITY" == "$VOLUME_NAME $PROJECT volume-5372d56d" ]] || exit 1
VOLUME_CREATED=$(c2_docker volume inspect --format '{{.CreatedAt}}' "$VOLUME_NAME") || exit 1
[[ -n "$VOLUME_CREATED" && "$VOLUME_CREATED" != "<no value>" ]] || exit 1
print -r -- "$STREAM_ID $NETWORK_ID $VOLUME_NAME $VOLUME_CREATED"
```

只在已核对的专属容器内检查只读挂载目录为空。命令只检查目录，不写入数据。

```zsh
c2_compose exec -T stream /bin/sh -c 'test -d /operlith-c0-empty && test -z "$(ls -A /operlith-c0-empty)"' || exit 1
```

## 运行

在第一终端创建私有目录并启动 [事件代理](01-event-recovery.md#启动与运行)。代理自动识别该容器的镜像、网络和卷。它复核容器关联、资源身份及标签。文件权限为 `0600`，目录权限为 `0700`。

代理只返回允许展示的字段。卷的真实宿主挂载点和驱动参数会被清空，不能用本实验验证。镜像的其他别名和非专属标签也不会返回。

```zsh
TMP_ROOT=$(cd /tmp && pwd -P)
RUN_DIR=$(mktemp -d "$TMP_ROOT/operlith-c2-events.XXXXXXXX") || exit 1
chmod 700 "$RUN_DIR"
print -r -- "STREAM_ID=$STREAM_ID RUN_DIR=$RUN_DIR"
python3 -B "$PROXY_LAB/event_proxy.py" "$RUN_DIR" "$STREAM_ID"
```

在第二终端输入本轮路径和 ID。测试通过代理读取三类列表与已选详情，模拟传输断连和恢复。只运行这一项测试。先核对 stable 编译器，再核对输出确实运行并通过 1 项测试。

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
  view::event_recovery_live_tests::real_resource_details_reconcile_after_disconnect \
  -- --ignored --exact --nocapture --test-threads=1
TEST_EXIT=$?
print -r -- "测试退出码=$TEST_EXIT"
```

资源详情回读通过固定资源查询验证。事件订阅只允许专属容器事件。断连后的订阅恢复与当前页回读分别核对，本实验不产生或验证真实镜像、网络或数据卷变更事件。离屏测试不证明原生窗口行为。

## 核对与清理

先核对 [事件实验的统计检查](01-event-recovery.md#启动与运行)所列字段。模式应为 `online`，`event_active` 应为 0。保留退出码和匿名计数。停止测试后在第一终端按 Ctrl+C 停止代理，确认 socket 消失。仅执行 [事件实验的私有目录检查](01-event-recovery.md#清理)中“完成 C0 清理后”的目录核对与删除段。不要执行 01 的基础配置清理步骤。出现其他文件时停止清理。

回到保留变量的第一终端。再次核对容器、网络、卷和创建时间。任一值变化时停止。下面只清理本轮 Compose 项目，不使用 `-v`。

```zsh
FOUND=$(c2_docker ps -aq --no-trunc --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ "$FOUND" == "$STREAM_ID" ]] || exit 1
IDENTITY=$(c2_docker inspect --format '{{.Name}} {{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}} {{index .Config.Labels "operlith.c0.fixture"}}' "$STREAM_ID") || exit 1
[[ "$IDENTITY" == "/$PROJECT-stream-1 $PROJECT stream stream-5372d56d" ]] || exit 1
FOUND=$(c2_docker network ls -q --no-trunc --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ "$FOUND" == "$NETWORK_ID" ]] || exit 1
NET_IDENTITY=$(c2_docker network inspect --format '{{.Name}} {{.Internal}} {{index .Labels "com.docker.compose.project"}} {{index .Labels "operlith.c0.resource"}}' "$NETWORK_ID") || exit 1
[[ "$NET_IDENTITY" == "$NETWORK_NAME true $PROJECT network-5372d56d" ]] || exit 1
FOUND=$(c2_docker volume ls -q --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ "$FOUND" == "$VOLUME_NAME" ]] || exit 1
VOL_IDENTITY=$(c2_docker volume inspect --format '{{.Name}} {{.CreatedAt}} {{index .Labels "com.docker.compose.project"}} {{index .Labels "operlith.c0.resource"}}' "$VOLUME_NAME") || exit 1
[[ "$VOL_IDENTITY" == "$VOLUME_NAME $VOLUME_CREATED $PROJECT volume-5372d56d" ]] || exit 1
c2_compose exec -T stream /bin/sh -c 'test -d /operlith-c0-empty && test -z "$(ls -A /operlith-c0-empty)"' || exit 1
c2_compose down || exit 1
FOUND=$(c2_docker ps -aq --no-trunc --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ -z "$FOUND" ]] || exit 1
FOUND=$(c2_docker network ls -q --no-trunc --filter "label=com.docker.compose.project=$PROJECT") || exit 1
[[ -z "$FOUND" ]] || exit 1
VOL_IDENTITY=$(c2_docker volume inspect --format '{{.Name}} {{.CreatedAt}} {{index .Labels "com.docker.compose.project"}} {{index .Labels "operlith.c0.resource"}}' "$VOLUME_NAME") || exit 1
[[ "$VOL_IDENTITY" == "$VOLUME_NAME $VOLUME_CREATED $PROJECT volume-5372d56d" ]] || exit 1
FOUND=$(c2_docker ps -aq --no-trunc --filter "volume=$VOLUME_NAME") || exit 1
[[ -z "$FOUND" ]] || exit 1
c2_docker volume rm "$VOLUME_NAME" || exit 1
```

最后核对该项目的容器、网络、卷均不存在。若仍有资源，保留名称和身份记录并停止，不扩大清理范围。

```zsh
for FOUND in \
  "$(c2_docker ps -aq --filter "label=com.docker.compose.project=$PROJECT")" \
  "$(c2_docker network ls -q --filter "label=com.docker.compose.project=$PROJECT")" \
  "$(c2_docker volume ls -q --filter "label=com.docker.compose.project=$PROJECT")"; do
  [[ -z "$FOUND" ]] || exit 1
done
```

## 代理队列溢出后自动补读

沿用本文准备、身份校验和清理步骤。使用新的专属资源与空运行目录，不复用旧代理。启动代理时用以下两行代替原来的 event_proxy.py 命令：

```zsh
(umask 077; setopt noclobber; print -r -- idle > "$RUN_DIR/replay") || exit 1
python3 -B "$PROXY_LAB/overflow_proxy.py" "$RUN_DIR" "$STREAM_ID"
```

保留本文测试环境变量，仅把测试名替换为
`view::event_recovery_live_tests::replay_tests::overflow_resource_readback`。
用例先选中运行中的容器。第 4 次列表请求持有暂停快照，代理单帧队列丢弃 20,000 条恢复事件。
释放快照后，核对自动补读的列表和详情，再逐一打开关联镜像、网络和只读卷，与独立 inspect 比较。
2027-01-02 本机离屏样本：请求代次 4 → 8，订阅 1，四类核对耗时 3.812 秒，视图和会话释放耗时 82 毫秒。
不代表手动重试或底层传输溢出验收。

## 代理队列溢出后手动重试

另建一组专属资源，按上一节运行，测试名换为
`view::event_recovery_live_tests::replay_tests::overflow_manual_retry`。
释放旧暂停快照后，第一次补读由代理返回 HTTP 599。界面必须保留旧容器并标记过期，禁止把旧详情当作当前状态。
代理恢复后只触发一次手动刷新，再核对容器、镜像、网络和卷。

2027-01-02 离屏复验：丢弃 20,000 帧，仅 1 个订阅。失败至手动恢复的请求代次为 7 → 9，
手动刷新至容器恢复为 69.37 毫秒，含故障注入的四类核对共 3.889 秒。独立自动组为 3.807 秒。
两组均完成专属资源清理。该实验不覆盖底层传输缓冲溢出。
