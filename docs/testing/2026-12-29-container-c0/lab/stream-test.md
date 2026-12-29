# C0 持续日志实验复现

本说明使用同目录的 `stream.yaml` 和 `log_probe.rs`。仅适用于 macOS 本机 Docker Desktop 的 `desktop-linux` 上下文。探针直接访问本机 Docker socket，核对完整容器 ID、名称及三个标签后读取日志。不要使用远程上下文或业务容器。

每轮都要新建合成服务。服务触发后会保留日志和触发标记。复用已触发的容器会影响订阅读取。探针的顺序、背压、长行和取消断言可能失败。保留输出和退出码，按失败原因分析。不要修改断言来使实验通过。

## 准备专用服务

在专用 zsh 会话中进入本目录。以下命令使用当前目录的绝对路径。输入 Operlith 仓库绝对路径。任一步失败时停止。

```zsh
LAB_DIR=$(pwd -P)
read "REPO_DIR?请输入 Operlith 仓库绝对路径 "
[[ "$REPO_DIR" == /* && -f "$REPO_DIR/Cargo.toml" ]] || exit 1
docker --context desktop-linux context ls
docker context inspect desktop-linux --format '{{.Endpoints.docker.Host}}'
docker --context desktop-linux image inspect alpine:3.20 --format '{{.Id}}'
docker --context desktop-linux ps -a --filter 'label=com.docker.compose.project=operlith-c0-stream-5372d56d' --format '{{.ID}} {{.Names}}'
docker --context desktop-linux network ls --filter 'label=com.docker.compose.project=operlith-c0-stream-5372d56d' --format '{{.ID}} {{.Name}}'
docker --context desktop-linux volume ls --filter 'label=com.docker.compose.project=operlith-c0-stream-5372d56d' --format '{{.Name}}'
```

核对上下文地址为 `unix://$HOME/.docker/run/docker.sock`。镜像必须已在本地。若存在同名项目资源，先核对其归属并停止本轮操作。不要删除未知资源。确认无冲突后创建专属临时目录并启动。

```zsh
TMP_DIR=$(python3 -c 'import os, tempfile; print(os.path.realpath(tempfile.mkdtemp(prefix="operlith-c0-stream-")))')
print -r -- "$TMP_DIR"
docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" up -d --wait
docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" ps
docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" exec -T stream test -f /tmp/operlith-stream-ready
STREAM_SHORT_ID=$(docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" ps -q stream)
[[ -n "$STREAM_SHORT_ID" ]] || exit 1
STREAM_ID=$(docker --context desktop-linux inspect --format '{{.Id}}' "$STREAM_SHORT_ID")
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
print -r -- "$STREAM_ID"
```

若就绪检查失败，核对服务状态并记录原因。确认完整 ID 对应本次项目的 `stream` 服务，且具有 `operlith.c0.fixture=stream-5372d56d` 标签。

```zsh
docker --context desktop-linux inspect --format '{{.Name}} {{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}} {{index .Config.Labels "operlith.c0.fixture"}}' "$STREAM_ID"
```

## 编译探针

在项目根目录运行。临时目录和实验目录均使用绝对路径。先核对实际 stable 编译器，再构建驱动并收集 Cargo 的产物信息。

```zsh
(cd "$REPO_DIR" && rustup run stable rustc -Vv && \
  cargo build --locked -p operlith-infra-container-docker --message-format=json > "$TMP_DIR/driver-artifacts.jsonl")
```

从所有 `compiler-artifact` 收集每个文件的父目录，包括过程宏产物。从 `build-script-executed` 收集 `linked_paths`。用目标名称找到三个库的 `rlib`。脚本将搜索路径和依赖参数逐项传给 rustc。

```zsh
python3 - "$LAB_DIR" "$TMP_DIR" <<'PY'
import json, pathlib, subprocess, sys

lab, tmp = map(pathlib.Path, sys.argv[1:])
assert lab.is_absolute() and tmp.is_absolute()
parents, linked = set(), set()
libraries = {name: set() for name in (
    "operlith_domain", "operlith_infra_container_docker", "smol"
)}
for line in (tmp / "driver-artifacts.jsonl").read_text().splitlines():
    item = json.loads(line)
    if item.get("reason") == "compiler-artifact":
        files = [pathlib.Path(name) for name in item["filenames"]]
        parents.update(str(path.parent) for path in files)
        name = item["target"]["name"]
        if name in libraries:
            libraries[name].update(str(path) for path in files if path.suffix == ".rlib")
    elif item.get("reason") == "build-script-executed":
        linked.update(item["linked_paths"])

args = ["rustup", "run", "stable", "rustc", "--edition=2024",
        str(lab / "log_probe.rs"), "-D", "warnings", "-o", str(tmp / "c0-probe")]
for path in sorted(parents):
    args.extend(["-L", "dependency=" + path])
for name, files in libraries.items():
    if len(files) != 1:
        raise SystemExit("无法唯一确定库产物：" + name)
    args.extend(["--extern", name + "=" + next(iter(files))])
for path in sorted(linked):
    args.extend(["-L", path])
subprocess.run(args, check=True)
PY
```

## 启动探针与触发

在第一终端执行。外层进程限制为 180 秒。探针输出订阅提示后，保留终端等待结果。订阅提示出现在驱动调用之前，没有单独的订阅就绪回调。

```zsh
python3 - "$TMP_DIR/c0-probe" "$STREAM_ID" <<'PY'
import subprocess, sys
try:
    result = subprocess.run(sys.argv[1:], timeout=180, check=False)
except subprocess.TimeoutExpired:
    print("探针超过 180 秒，进程已终止", file=sys.stderr)
    sys.exit(124)
sys.exit(result.returncode if result.returncode >= 0 else 1)
PY
PROBE_EXIT=$?
print -r -- "探针退出码=$PROBE_EXIT"
```

在第二终端输入第一终端的绝对路径和完整 ID。看到订阅提示后至少等待 3 秒。随后再次核对同一项目和容器，确认尚未触发。等待不能保证订阅已建立。触发过早导致的失败需记录，并用全新服务复验。

```zsh
read "LAB_DIR?请输入实验目录绝对路径 "
read "STREAM_ID?请输入本次完整容器 ID "
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
sleep 3
CURRENT=$(docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" ps -q stream)
[[ -n "$CURRENT" ]] || exit 1
CURRENT=$(docker --context desktop-linux inspect --format '{{.Id}}' "$CURRENT")
[[ "$CURRENT" == "$STREAM_ID" ]] || exit 1
IDENTITY=$(docker --context desktop-linux inspect --format '{{.Name}} {{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}} {{index .Config.Labels "operlith.c0.fixture"}}' "$STREAM_ID")
[[ "$IDENTITY" == "/operlith-c0-stream-5372d56d-stream-1 operlith-c0-stream-5372d56d stream stream-5372d56d" ]] || exit 1
docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" exec -T stream test ! -e /tmp/operlith-stream-trigger || exit 1
docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" exec -T stream touch /tmp/operlith-stream-trigger
```

读取第一终端的退出码、顺序行数、背压重试、长行和历史读取诊断。探针失败时保留原始输出。再次运行前先清理本项目，再新建服务。

## 清理前对照 Docker 帧

探针退出后，在保留 `LAB_DIR` 和 `STREAM_ID` 的第一终端操作。只对已触发的本次合成容器读取日志。先核对项目、服务、完整 ID 和测试标签。核对失败时停止。

```zsh
[[ ${#STREAM_ID} -eq 64 && "$STREAM_ID" != *[!0-9a-f]* ]] || exit 1
CURRENT=$(docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" ps -q stream)
[[ -n "$CURRENT" ]] || exit 1
CURRENT=$(docker --context desktop-linux inspect --format '{{.Id}}' "$CURRENT")
[[ "$CURRENT" == "$STREAM_ID" ]] || exit 1
IDENTITY=$(docker --context desktop-linux inspect --format '{{.Name}} {{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}} {{index .Config.Labels "operlith.c0.fixture"}}' "$STREAM_ID")
[[ "$IDENTITY" == "/operlith-c0-stream-5372d56d-stream-1 operlith-c0-stream-5372d56d stream stream-5372d56d" ]] || exit 1
```

分别读取 `tail=1` 和 `tail=4`。Python 按 Docker 的 `>BxxxI` 帧头解析，统计 stdout 帧。输出仅包含长度、替换字符数量和匹配结果。截断前缀表示末行含结束标记，但缺少完整合成长行。跨帧字符通过逐帧与合并后的 UTF-8 解码结果核对。

```zsh
(
  setopt pipefail
  for n in 1 4; do
    curl -q --noproxy '*' --max-time 10 -fsS --unix-socket "$HOME/.docker/run/docker.sock" \
      "http://localhost/v1.57/containers/$STREAM_ID/logs?stdout=true&stderr=true&timestamps=false&follow=false&tail=$n" |
      python3 -c '
import struct, sys
raw = sys.stdin.buffer.read()
frames = []
offset = 0
while offset < len(raw):
    if len(raw) - offset < 8 or raw[offset+1:offset+4] != b"\0\0\0":
        raise SystemExit("帧头无效")
    stream, size = struct.unpack_from(">BxxxI", raw, offset)
    offset += 8
    if offset + size > len(raw):
        raise SystemExit("帧长度无效")
    if stream == 1:
        frames.append(raw[offset:offset+size])
    offset += size
expected = b"x" * 16383 + "中|END-STREAM".encode()
combined = b"".join(frames)
lines = combined.splitlines()
last = lines[-1] if lines else b""
replacements = [f.decode("utf-8", "replace").count("\ufffd") for f in frames]
try:
    combined.decode("utf-8")
    cross_frame = any(replacements)
except UnicodeDecodeError:
    cross_frame = False
print("tail", sys.argv[1], "frame_lengths", [len(f) for f in frames],
      "replacements_if_decoded_separately", replacements)
print("has_exact_long_line", expected in lines,
      "prefix_cut", last.endswith(b"|END-STREAM") and last != expected,
      "cross_frame_character", cross_frame,
      "combined_line_bytes_excluding_newline", len(last))
' "$n" || exit 1
  done
)
```

再用本机 Docker CLI 读取同一合成容器的日志。核对前 20,000 行序号和最后一行。命令不输出日志正文。

```zsh
(
  setopt pipefail
  docker --context desktop-linux logs "$STREAM_ID" |
    python3 -c '
import sys
lines = sys.stdin.buffer.read().splitlines()
expected = b"x" * 16383 + "中|END-STREAM".encode()
sequence = len(lines) == 20001 and all(
    line == ("SEQ:%05d" % i).encode() for i, line in enumerate(lines[:20000], 1))
last = lines[-1] if lines else b""
matches = last == expected
print("CLI lines", len(lines), "sequence_matches", sequence,
      "last_bytes", len(last), "last_matches", matches)
sys.exit(0 if sequence and matches else 1)
'
)
```

对照记录见[帧与探针结果](../records/stream.txt)。两轮记录支持相同的帧边界观察。帧边界可能随引擎版本和读取方式变化，复验时保留本次版本及输出。

## 清理

确认探针已退出。核对项目和完整 ID 后，仅清理该 Compose 项目。若身份不匹配，停止并检查。

```zsh
docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" ps
docker --context desktop-linux inspect --format '{{.Id}} {{index .Config.Labels "com.docker.compose.project"}} {{index .Config.Labels "com.docker.compose.service"}} {{index .Config.Labels "operlith.c0.fixture"}}' "$STREAM_ID"
docker --context desktop-linux compose -f "$LAB_DIR/stream.yaml" down
docker --context desktop-linux ps -a --filter 'label=com.docker.compose.project=operlith-c0-stream-5372d56d' --format '{{.ID}} {{.Names}}'
```

保留所需实验记录。确认临时目录仅含本轮产物后，删除明确列出的文件并移除空目录。目录含其他内容时停止并核对。

```zsh
[[ "$TMP_DIR" == /*/operlith-c0-stream-* && -d "$TMP_DIR" && ! -L "$TMP_DIR" ]] || exit 1
rm -f -- "$TMP_DIR/c0-probe" "$TMP_DIR/driver-artifacts.jsonl"
rmdir -- "$TMP_DIR"
```
