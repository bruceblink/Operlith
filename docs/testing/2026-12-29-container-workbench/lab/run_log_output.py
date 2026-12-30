#!/usr/bin/env python3
"""在专属 Alpine 容器中验证真实日志到 GPUI 输出的路径。"""

import argparse
from collections import Counter
import http.client
from http.server import BaseHTTPRequestHandler
import json
import os
from pathlib import Path
import re
import socket
import socketserver
import subprocess
import sys
import tempfile
import threading
import time
from urllib.parse import parse_qs, urlencode, urlsplit
import uuid

REPO = Path(__file__).resolve().parents[4]
IMAGE = "alpine:3.20"
IMAGE_ID = "sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc"
PLUGIN = Path("/Applications/Docker.app/Contents/Resources/cli-plugins/docker-compose")
TEST = "view::log_live_tests::output_tests::real_container_history_copies_and_writes_redacted_scopes"
SCRIPT = ("printf 'ready-plain\\nchosen stdout\\npassword=synthetic-only\\n'; "
          "printf 'chosen stderr\\ntoken=synthetic-only\\n' >&2; exec sleep 86400")
MAX_RESPONSE = 4 * 1024 * 1024


class EngineConnection(http.client.HTTPConnection):
    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(self.timeout)
        self.sock.connect(str(self.engine))

    def __init__(self, engine):
        super().__init__("localhost", timeout=10)
        self.engine = engine


class ReadHandler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_GET(self):
        category = "other"
        stage = "request"
        try:
            url = urlsplit(self.path)
            if url.scheme or url.netloc or url.fragment:
                raise ValueError
            path = re.sub(r"^/v[0-9]+\.[0-9]+(?=/)", "", url.path)
            if path == "/version" and not url.query:
                category = "version"
                target = "/version"
            elif path == f"/containers/{self.server.container_id}/json" and not url.query:
                category = "inspect"
                target = path
            elif path == f"/containers/{self.server.container_id}/logs":
                category = "logs"
                target = self.log_target(path, url.query)
            else:
                raise ValueError
            stage = "upstream"
            connection = EngineConnection(self.server.engine)
            try:
                connection.request("GET", target)
                response = connection.getresponse()
                data = response.read(MAX_RESPONSE + 1)
                if response.status != 200 or len(data) > MAX_RESPONSE:
                    raise ValueError
                content_type = response.getheader("Content-Type", "application/octet-stream")
            finally:
                connection.close()
            self.send_response(200)
            self.send_header("Content-Type", content_type)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            self.server.record(category, "ok")
        except (ValueError, OSError, http.client.HTTPException):
            self.server.record(category, stage)
            self.send_error(404)

    def log_target(self, path, query):
        values = parse_qs(query, keep_blank_values=True, max_num_fields=10)
        if set(values) - {"stdout", "stderr", "timestamps", "follow", "tail", "since", "until"}:
            raise ValueError
        if any(len(value) != 1 for value in values.values()):
            raise ValueError
        if any(values.get(key, ["0"])[0] != "0" for key in ("since", "until")):
            raise ValueError
        expected = {"stdout": "true", "stderr": "true", "timestamps": "false", "follow": "false"}
        if any(values.get(key, [default])[0].lower() != default for key, default in expected.items()):
            raise ValueError
        tail = values.get("tail", [""])[0]
        if not tail.isascii() or not tail.isdecimal() or not 1 <= int(tail) <= 20000:
            raise ValueError
        return path + "?" + urlencode({**expected, "tail": tail})

    def reject(self):
        self.send_error(405)

    do_POST = do_PUT = do_DELETE = do_PATCH = do_HEAD = do_OPTIONS = do_CONNECT = reject


class ReadServer(socketserver.ThreadingUnixStreamServer):
    daemon_threads = True

    def __init__(self, *args):
        super().__init__(*args)
        self.counts = Counter()
        self.lock = threading.Lock()

    def record(self, category, stage):
        with self.lock:
            self.counts[(category, stage)] += 1


def run(args, env, **kwargs):
    return subprocess.run(args, env=env, check=True, text=True, capture_output=True, **kwargs).stdout.strip()


def docker(args, env, engine):
    return run(["docker", "--host", "unix://" + str(engine), *args], env, timeout=60)


def inspect(kind, name, env, engine):
    result = json.loads(docker([kind, "inspect", name], env, engine))
    if len(result) != 1:
        raise RuntimeError("资源检查数量异常")
    return result[0]


def verify_container(project, cid, env, engine):
    item = inspect("container", cid, env, engine)
    labels = item["Config"]["Labels"]
    if (item["Id"] != cid or item["Name"] != f"/{project}-stream-1"
            or item["Image"] != IMAGE_ID or item["Config"]["Image"] != IMAGE
            or labels.get("com.docker.compose.project") != project
            or labels.get("com.docker.compose.service") != "stream"
            or labels.get("operlith.run") != project
            or item["HostConfig"]["NetworkMode"] != "none"
            or item["HostConfig"]["Privileged"] or not item["HostConfig"]["ReadonlyRootfs"]
            or item["Mounts"] or item["HostConfig"].get("PortBindings")):
        raise RuntimeError("专属容器身份或隔离配置不匹配")
    return item


def resources(project, env, engine):
    label = f"label=com.docker.compose.project={project}"
    return {kind: docker([kind, "ls", *flags, "--filter", label], env, engine).split()
            for kind, flags in (("container", ["-aq", "--no-trunc"]),
                                ("network", ["-q", "--no-trunc"]), ("volume", ["-q"]))}


def compose(root, project, args, env, engine):
    return docker(["compose", "--env-file", "/dev/null", "-p", project,
                   "-f", str(root / "compose.yaml"), *args], env, engine)


def prepare(root, project):
    config = {"services": {"stream": {"image": IMAGE, "pull_policy": "never",
              "restart": "unless-stopped", "network_mode": "none", "read_only": True,
              "cap_drop": ["ALL"], "labels": {"operlith.run": project},
              "command": ["/bin/sh", "-c", SCRIPT]}}}
    (root / "compose.yaml").write_text(json.dumps(config), encoding="utf8")
    (root / "output").mkdir(mode=0o700)


def verify_raw(cid, env, engine):
    deadline = time.monotonic() + 10
    while True:
        result = subprocess.run(["docker", "--host", "unix://" + str(engine), "logs", cid],
                                env=env, check=True, capture_output=True, timeout=15)
        if (result.stdout == b"ready-plain\nchosen stdout\npassword=synthetic-only\n"
                and result.stderr == b"chosen stderr\ntoken=synthetic-only\n"):
            return
        if time.monotonic() >= deadline:
            raise RuntimeError("专属容器原始合成日志不匹配")
        time.sleep(0.1)


def exercise(root, project, env, engine, source, target):
    compose(root, project, ["up", "-d", "--no-build", "--pull", "never"], env, engine)
    found = resources(project, env, engine)
    if len(found["container"]) != 1 or found["network"] or found["volume"]:
        raise RuntimeError("专属资源数量异常")
    cid = found["container"][0]
    item = verify_container(project, cid, env, engine)
    if not item["State"]["Running"]:
        raise RuntimeError("专属容器未运行")
    verify_raw(cid, env, engine)
    with ReadServer(str(root / "engine.sock"), ReadHandler) as server:
        server.engine, server.container_id = engine, cid
        thread = threading.Thread(target=server.serve_forever, daemon=True)
        thread.start()
        try:
            test_env = dict(env, OPERLITH_TEST_LOG_ID=cid,
                            OPERLITH_TEST_LOG_SOCKET=str(root / "engine.sock"),
                            OPERLITH_TEST_LOG_DIR=str(root / "output"),
                            CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS="3")
            cmd = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-tool-container",
                   "--lib", TEST, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"]
            result = subprocess.run(cmd, cwd=source, env=test_env, text=True,
                                    capture_output=True, timeout=600)
            output = result.stdout + "\n" + result.stderr
            log_dir = source / "target" / "container-log-output-evidence"
            log_dir.mkdir(mode=0o700, parents=True, exist_ok=True)
            log = log_dir / f"test-{uuid.uuid4().hex}.log"
            fd = os.open(log, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "w", encoding="utf8") as file:
                file.write(output)
            print(f"只读请求类别与结果 {dict(server.counts)}", flush=True)
            names = re.findall(r"(?m)^test ([\w:]+) \.\.\.", output)
            summaries = re.findall(r"(?m)^test result:[^\r\n]*", output)
            if (result.returncode or names != [TEST] or len(summaries) != 1
                    or not summaries[0].startswith("test result: ok. 1 passed; 0 failed;")):
                raise RuntimeError(f"精确测试失败，日志 {log.name}")
            print(f"{summaries[0]}，日志 {log.name}", flush=True)
        finally:
            server.shutdown()
            thread.join(timeout=5)
    if resources(project, env, engine) != found:
        raise RuntimeError("测试期间专属资源发生变化")
    verify_container(project, cid, env, engine)
    print(f"专属镜像 {IMAGE_ID}，网络 none，原始日志核对通过", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=REPO)
    parser.add_argument("--target-dir", type=Path, required=True)
    args = parser.parse_args()
    source = args.source_root.resolve(strict=True)
    target = args.target_dir.resolve()
    if os.environ.get("DOCKER_HOST") or os.environ.get("DOCKER_CONTEXT"):
        raise RuntimeError("不允许覆盖本机 Docker 端点")
    engine = Path.home() / ".docker/run/docker.sock"
    if not engine.is_socket() or not PLUGIN.is_file():
        raise RuntimeError("本机 Docker socket 或 Compose 插件不可用")
    project = "operlith-log-output-" + uuid.uuid4().hex
    with tempfile.TemporaryDirectory(prefix="operlith-log-output-", dir="/tmp") as temporary:
        root = Path(temporary).resolve()
        config = root / "docker"
        (config / "cli-plugins").mkdir(parents=True, mode=0o700)
        (config / "cli-plugins/docker-compose").symlink_to(PLUGIN.resolve(strict=True))
        env = {key: value for key, value in os.environ.items() if not key.startswith("DOCKER_")}
        env["DOCKER_CONFIG"] = str(config)
        if docker(["info", "--format", "{{.OSType}} {{.Architecture}}"], env, engine) != "linux aarch64":
            raise RuntimeError("需要本机 ARM64 引擎")
        image = inspect("image", IMAGE, env, engine)
        if image["Id"] != IMAGE_ID or image["Architecture"] != "arm64":
            raise RuntimeError("缓存镜像身份不匹配")
        if any(resources(project, env, engine).values()):
            raise RuntimeError("专属项目已存在")
        prepare(root, project)
        compose(root, project, ["config", "--quiet"], env, engine)
        try:
            exercise(root, project, env, engine, source, target)
        finally:
            found = resources(project, env, engine)
            if found["network"] or found["volume"] or len(found["container"]) > 1:
                raise RuntimeError("资源归属异常，保留现场")
            for cid in found["container"]:
                verify_container(project, cid, env, engine)
            if found["container"]:
                compose(root, project, ["down"], env, engine)
            if any(resources(project, env, engine).values()):
                raise RuntimeError("专属资源未清理")
            print("专属容器、网络、卷均已清理", flush=True)


if __name__ == "__main__":
    main()
