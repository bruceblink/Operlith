# C0 原生界面隔离测试

本目录提供合成资源和本地只读适配器。仅在获准的本地测试环境运行。固定项目名为 `operlith-c0-5372d56d`。适配器固定连接 `~/.docker/run/docker.sock`。

## 范围

- `compose.yaml` 创建 `api` 和 `registry`。API 输出固定中文日志并保持运行。Registry 随机映射到回环端口，数据使用临时文件系统。镜像缺失时拒绝拉取。
- 适配器仅使用固定本地 socket 的 GET。允许真实 `/version` 和按项目及服务标签过滤的 `/containers/json`。详情、最多 500 行历史日志和单次指标只接受当前测试 API 的完整 ID。每次请求重新核对标签。持续日志和其他路径均拒绝。
- `/info` 使用最小合成数据。镜像、网络和数据卷返回空列表。概览计数仅用于隔离界面。Registry 使用独立的回环地址，不通过适配器转发。
- 适配器不转发客户端请求头、路径或查询参数。只构造允许的本地请求。非 GET 请求不执行引擎操作。适配器仅用于当前本地测试。

## 启动准备

在专用 zsh 会话中进入本目录，执行以下命令。输入 Operlith 仓库的绝对路径。后续任一步失败时停止，保留输出并核对原因。

```zsh
LAB_DIR=$(pwd -P)
read "REPO_DIR?请输入 Operlith 仓库绝对路径 "
function c0_docker() {
  (unset DOCKER_HOST DOCKER_CONTEXT; command docker --host "unix://$HOME/.docker/run/docker.sock" "$@")
}
c0_docker image inspect alpine:3.20 registry:2 --format '{{.Id}}'
c0_docker ps -a --filter 'label=com.docker.compose.project=operlith-c0-5372d56d' --format '{{.ID}} {{.Names}}'
c0_docker network ls --filter 'label=com.docker.compose.project=operlith-c0-5372d56d' --format '{{.ID}} {{.Name}}'
c0_docker volume ls --filter 'label=com.docker.compose.project=operlith-c0-5372d56d' --format '{{.Name}}'
```

镜像检查必须成功。若发现已有项目资源，停止并核对归属。确认无冲突后创建专用目录并启动。

```zsh
RUN_DIR=$(python3 -c 'import os, pathlib, tempfile; p=pathlib.Path(os.path.realpath(tempfile.mkdtemp(prefix="operlith-c0-"))); (p/".c0-lab").write_text("operlith-c0-lab-v1\n"); (p/"registry").mkdir(); print(p)')
print -r -- "$RUN_DIR"
c0_docker compose -f "$LAB_DIR/compose.yaml" config --quiet
c0_docker compose -f "$LAB_DIR/compose.yaml" up -d
c0_docker compose -f "$LAB_DIR/compose.yaml" ps
REGISTRY_ADDRESS=$(c0_docker compose -f "$LAB_DIR/compose.yaml" port registry 5000)
[[ "$REGISTRY_ADDRESS" == 127.0.0.1:<-> ]] || { print 'Registry 地址不是本机回环地址'; exit 1; }
REGISTRY_ENDPOINT="http://$REGISTRY_ADDRESS"
```

核对 `api` 健康状态及 Registry 的回环地址。下面的准备步骤只向该专属 Registry 写入合成数据。使用 `curl -q --noproxy '*'` 禁用用户 curl 配置和代理。命令不跟随重定向。

## 准备合成清单

```zsh
REGISTRY_REPOSITORY=operlith/c0
CONFIG_DIGEST=$(python3 - "$REGISTRY_ENDPOINT" "$RUN_DIR/registry/config.json" <<'PY'
import hashlib, http.client, pathlib, re, sys
from urllib.parse import urlencode, urljoin, urlsplit

try:
    endpoint = urlsplit(sys.argv[1])
    if (endpoint.scheme != "http" or endpoint.hostname != "127.0.0.1"
            or not endpoint.port or endpoint.username is not None
            or endpoint.path or endpoint.query or endpoint.fragment):
        raise ValueError
    data = b'{"architecture":"arm64","os":"linux","rootfs":{"type":"layers","diff_ids":[]},"config":{}}'
    pathlib.Path(sys.argv[2]).write_bytes(data)
    digest = "sha256:" + hashlib.sha256(data).hexdigest()
    start = "/v2/operlith/c0/blobs/uploads/"
    connection = http.client.HTTPConnection("127.0.0.1", endpoint.port, timeout=10)
    try:
        connection.request("POST", start)
        response = connection.getresponse()
        location = response.getheader("Location")
        response.read(4096)
        if response.status != 202 or not location:
            raise ValueError
    finally:
        connection.close()
    target = urlsplit(urljoin(sys.argv[1] + start, location))
    if (target.scheme != "http" or target.netloc != endpoint.netloc
            or target.username is not None or target.fragment
            or not re.fullmatch(r"/v2/operlith/c0/blobs/uploads/[a-zA-Z0-9-]+", target.path)):
        raise ValueError
    query = (target.query + "&" if target.query else "") + urlencode({"digest": digest})
    connection = http.client.HTTPConnection("127.0.0.1", endpoint.port, timeout=10)
    try:
        connection.request("PUT", target.path + "?" + query, body=data,
                           headers={"Content-Type": "application/octet-stream"})
        response = connection.getresponse()
        response.read(4096)
        if response.status != 201:
            raise ValueError
    finally:
        connection.close()
    print(digest)
except (OSError, ValueError, http.client.HTTPException):
    raise SystemExit("合成配置上传失败，请核对本地 Registry") from None
PY
) || exit 1
CONFIG_SIZE=$(wc -c < "$RUN_DIR/registry/config.json" | tr -d ' ')
```

Python 使用直连回环地址的 HTTP 连接。上传地址只保留在子进程内存中。脚本核对协议、主机、端口和路径，保留查询参数后上传固定合成配置。脚本仅输出配置的 SHA-256 摘要。检查失败时停止。

```zsh
MANIFEST=$(jq -nc --arg mediaType 'application/vnd.docker.distribution.manifest.v2+json' \
  --arg configType 'application/vnd.docker.container.image.v1+json' \
  --argjson size "$CONFIG_SIZE" --arg digest "$CONFIG_DIGEST" \
  '{schemaVersion:2,mediaType:$mediaType,config:{mediaType:$configType,size:$size,digest:$digest},layers:[]}')
printf %s "$MANIFEST" > "$RUN_DIR/registry/manifest.json"
MANIFEST_DIGEST="sha256:$(shasum -a 256 "$RUN_DIR/registry/manifest.json" | awk '{print $1}')"
STATUS=$(curl -q --noproxy '*' --fail --silent --show-error -X PUT \
  -H 'Content-Type: application/vnd.docker.distribution.manifest.v2+json' \
  --data-binary "@$RUN_DIR/registry/manifest.json" -o /dev/null -w '%{http_code}' \
  "$REGISTRY_ENDPOINT/v2/$REGISTRY_REPOSITORY/manifests/stable")
[[ "$STATUS" == 201 ]] || { print '清单上传失败'; exit 1; }
```

## 运行两个 ignored Registry 测试

在仓库根目录使用 stable 工具链。清单测试核对清单摘要，连接测试执行只读查询。四个变量仅传给测试进程。

```zsh
(cd "$REPO_DIR" && rustup run stable rustc -Vv && \
  OPERLITH_TEST_REGISTRY_ENDPOINT="$REGISTRY_ENDPOINT" \
  OPERLITH_TEST_REGISTRY_REPOSITORY="$REGISTRY_REPOSITORY" \
  OPERLITH_TEST_REGISTRY_REFERENCE=stable \
  OPERLITH_TEST_REGISTRY_DIGEST="$MANIFEST_DIGEST" \
  cargo +stable test --locked -p operlith-infra-container-registry --lib -- --ignored --test-threads=1)
```

## 原生界面

在原终端前台启动适配器。确认显示启动成功。保留此终端，退出应用后按 Ctrl+C 停止适配器。

```zsh
python3 "$LAB_DIR/readonly_socket.py" "$RUN_DIR/docker.sock"
```

在第二个终端输入第一终端显示的专属目录和仓库路径。正式 Debug 入口须已构建。测试目录由应用创建并写入测试标记。此变量仅适用于 Debug 构建。

```zsh
read "RUN_DIR?请输入专属目录绝对路径 "
read "REPO_DIR?请输入 Operlith 仓库绝对路径 "
(cd "$REPO_DIR" && OPERLITH_UI_TEST_DATA_DIR="$RUN_DIR/ui-data" \
  DOCKER_HOST="unix://$RUN_DIR/docker.sock" ./target/debug/operlith)
```

核对端点、容器详情、历史日志筛选、指标和返回。持续日志会被拒绝，不能据此验收持续读取。适配器不提供 Compose CLI 观察。镜像仓库使用 `REGISTRY_ENDPOINT` 的本机地址，连接测试与引擎测试分别记录。

## 清理

先退出应用，在第一终端按 Ctrl+C 停止前台适配器。核对本次项目身份后停止并移除本次项目资源。清理命令不删除其他项目。

```zsh
c0_docker compose -f "$LAB_DIR/compose.yaml" ps
c0_docker compose -f "$LAB_DIR/compose.yaml" down
c0_docker ps -a --filter 'label=com.docker.compose.project=operlith-c0-5372d56d' --format '{{.ID}} {{.Names}}'
c0_docker network ls --filter 'label=com.docker.compose.project=operlith-c0-5372d56d' --format '{{.ID}} {{.Name}}'
```

确认项目已清理后，核对专用目录标记及内容。以下命令只删除带标记的本次目录。出现未知内容或标记不符时停止并检查。

```zsh
python3 - "$RUN_DIR" <<'PY'
import pathlib, shutil, sys
p = pathlib.Path(sys.argv[1])
assert p.is_absolute() and p == p.resolve() and p.name.startswith("operlith-c0-")
assert not p.is_symlink() and (p/".c0-lab").read_text() == "operlith-c0-lab-v1\n"
assert {x.name for x in p.iterdir()} <= {".c0-lab", "registry", "ui-data"}
assert not any(x.is_symlink() for x in p.iterdir())
registry = p/"registry"
if registry.exists():
    assert {x.name for x in registry.iterdir()} <= {"config.json", "manifest.json"}
    assert all(x.is_file() and not x.is_symlink() for x in registry.iterdir())
ui = p/"ui-data"
if ui.exists():
    assert (ui/".operlith-ui-test-v1").read_bytes() == b"operlith-ui-test-v1\n"
    shutil.rmtree(ui)
if registry.exists():
    shutil.rmtree(registry)
(p/".c0-lab").unlink()
p.rmdir()
PY
```

若目录包含其他文件或适配器异常退出留下 socket，保留目录并先核对来源。不要使用全局清理命令。
