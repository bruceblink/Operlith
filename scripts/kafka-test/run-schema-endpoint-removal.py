#!/usr/bin/env python3
"""使用专属本机 Compose 服务运行 Schema Registry 端点移除测试。"""

import argparse
import json
import os
from pathlib import Path
import platform
import re
import secrets
import signal
import subprocess
import time
from urllib.error import URLError
from urllib.request import ProxyHandler, build_opener

SOURCE = Path(__file__).resolve().parents[2]
IMAGE = "operlith-api-http-test:python-3.12.11-alpine-3.22"
IMAGE_ID = "sha256:229667bebb0fadc43c20f0928b28a8e98b3cf0bd7608f9a7f6f3152ec03548ac"
TEST = ("tests::visual_live_tests::schema_endpoint_removal_live_tests::"
        "removing_schema_endpoint_rejects_late_http_result_on_live_service")
ENV = {k: v for k, v in os.environ.items()
       if not k.upper().endswith("_PROXY")
       and not k.upper().startswith(("OPERLITH_TEST_", "DOCKER_", "RUST_TEST_"))}


def command(args, data=None, timeout=30):
    result = subprocess.run(args, input=data, capture_output=True, text=True,
                            env=ENV, timeout=timeout)
    if result.returncode:
        raise RuntimeError(f"命令失败，退出码 {result.returncode}")
    return result.stdout.strip()


def docker(*args):
    return command(["docker", "--context", "desktop-linux", *args])


def inspect(kind, name):
    item, = json.loads(docker(kind, "inspect", name))
    return item


def resources(kind, project):
    flags = ["-q"] if kind == "volume" else ["-aq" if kind == "container" else "-q", "--no-trunc"]
    return docker(kind, "ls", *flags, "--filter", "label=com.docker.compose.project=" + project)


def compose(project, config, *args):
    return command(["docker", "--context", "desktop-linux", "compose", "--env-file",
                    "/dev/null", "-p", project, "-f", "-", *args], json.dumps(config), 90)


def preflight(project, server):
    if platform.system() != "Darwin" or platform.machine() != "arm64":
        raise RuntimeError("需要 macOS ARM64")
    host = command(["docker", "context", "inspect", "desktop-linux", "--format",
                    "{{.Endpoints.docker.Host}}"])
    if host != "unix://" + str(Path.home() / ".docker/run/docker.sock"):
        raise RuntimeError("Docker 上下文不是本机 socket")
    image = inspect("image", IMAGE)
    if image["Id"] != IMAGE_ID or image["Architecture"] != "arm64" or image["Os"] != "linux":
        raise RuntimeError("需要本地 ARM64 测试镜像")
    if not server.is_file() or server.resolve() != server:
        raise RuntimeError("服务源码路径无效")
    if any(resources(kind, project) for kind in ("container", "network", "volume")):
        raise RuntimeError("专属项目已存在")
    return image["Id"]


def configuration(token, server):
    labels = {"operlith.test-run": token}
    return {
        "services": {"registry": {
            "image": IMAGE, "restart": "unless-stopped", "labels": labels,
            "ports": [{"target": 8080, "host_ip": "127.0.0.1", "protocol": "tcp"}],
            "volumes": [{"type": "bind", "source": str(server), "target": "/app/server.py",
                         "read_only": True, "bind": {"create_host_path": False}}],
            "healthcheck": {
                "test": ["CMD", "python", "-c",
                         "import urllib.request; urllib.request.build_opener(urllib.request.ProxyHandler({})).open('http://127.0.0.1:8080/health', timeout=2)"],
                "interval": "2s", "timeout": "5s", "retries": 20,
            },
        }},
        "networks": {"default": {"labels": labels}},
    }


def verify(project, token, image, server):
    cid = resources("container", project)
    nid = resources("network", project)
    if not re.fullmatch(r"[0-9a-f]{64}", cid) or not re.fullmatch(r"[0-9a-f]{64}", nid):
        raise RuntimeError("专属容器或网络数量异常")
    if resources("volume", project):
        raise RuntimeError("出现未授权数据卷")
    container, network = inspect("container", cid), inspect("network", nid)
    labels, host = container["Config"]["Labels"], container["HostConfig"]
    if (container["Id"] != cid or container["Name"] != "/" + project + "-registry-1"
            or labels["com.docker.compose.project"] != project
            or labels["com.docker.compose.service"] != "registry"
            or labels["operlith.test-run"] != token or container["Image"] != image
            or container["Config"]["Image"] != IMAGE or host["RestartPolicy"]["Name"] != "unless-stopped"
            or host.get("Privileged") or host.get("PublishAllPorts")):
        raise RuntimeError("专属容器身份不匹配")
    mounts = container["Mounts"]
    if (len(mounts) != 1 or mounts[0]["Type"] != "bind" or mounts[0]["RW"]
            or Path(mounts[0]["Source"]).resolve() != server
            or mounts[0]["Destination"] != "/app/server.py"):
        raise RuntimeError("专属挂载不匹配")
    ports = [(key, binding) for key, bindings in container["NetworkSettings"]["Ports"].items()
             for binding in (bindings or [])]
    if (len(ports) != 1 or ports[0][0] != "8080/tcp" or ports[0][1]["HostIp"] != "127.0.0.1"
            or not ports[0][1]["HostPort"].isdigit()):
        raise RuntimeError("专属回环端口不匹配")
    if (network["Name"] != project + "_default"
            or network["Labels"]["operlith.test-run"] != token
            or network["Labels"]["com.docker.compose.project"] != project
            or set(network.get("Containers") or {}) != {cid}
            or set(container["NetworkSettings"]["Networks"]) != {network["Name"]}):
        raise RuntimeError("专属网络不匹配")
    return cid, nid, "http://127.0.0.1:" + ports[0][1]["HostPort"]


def health(endpoint):
    opener = build_opener(ProxyHandler({}))
    deadline = time.monotonic() + 30
    while time.monotonic() < deadline:
        try:
            with opener.open(endpoint + "/health", timeout=2) as response:
                if response.status == 200 and json.load(response)["status"] == "healthy":
                    return
        except (OSError, URLError):
            time.sleep(0.2)
    raise RuntimeError("专属服务健康检查超时")


def cleanup(project, token, image, server, config):
    cid, nid, volumes = (resources(kind, project) for kind in ("container", "network", "volume"))
    if volumes:
        raise RuntimeError("发现未授权数据卷，保留资源")
    if not cid and not nid:
        return
    if not cid and re.fullmatch(r"[0-9a-f]{64}", nid):
        network = inspect("network", nid)
        labels = network.get("Labels") or {}
        if (network["Id"] != nid or network["Name"] != project + "_default"
                or labels.get("operlith.test-run") != token
                or labels.get("com.docker.compose.project") != project
                or network.get("Containers")):
            raise RuntimeError("部分网络归属不明，保留资源")
        docker("network", "rm", nid)
    else:
        verify(project, token, image, server)
        compose(project, config, "down")
    if any(resources(kind, project) for kind in ("container", "network", "volume")):
        raise RuntimeError("专属资源尚未清理")


def run_test(source, target, endpoint):
    port = endpoint.rsplit(":", 1)[1]
    if endpoint != "http://127.0.0.1:" + port or not 1024 < int(port) < 65536:
        raise RuntimeError("需要专属回环端口")
    env = dict(ENV, CARGO_BUILD_JOBS="3", CARGO_TARGET_DIR=str(target),
               OPERLITH_TEST_SCHEMA_ENDPOINT_REMOVAL_PORT=port)
    args = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-tool-kafka",
            "--lib", TEST, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"]
    process = subprocess.Popen(args, cwd=source, env=env, stdout=subprocess.PIPE,
                               stderr=subprocess.STDOUT, text=True, start_new_session=True)
    try:
        output, _ = process.communicate(timeout=180)
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.communicate()
        raise RuntimeError("测试超时，已终止本轮进程组") from None
    print(output, end="", flush=True)
    results = re.findall(r"(?m)^test result: ok\. 1 passed; 0 failed; 0 ignored;", output)
    if process.returncode or len(results) != 1 or f"test {TEST} ..." not in output:
        raise RuntimeError("精确测试未通过一次")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=SOURCE)
    parser.add_argument("--target-dir", type=Path, required=True)
    args = parser.parse_args()
    source = args.source_root.resolve(strict=True)
    target = args.target_dir.resolve()
    server = source / "scripts/kafka-test/schema-endpoint-removal-server.py"
    print(command(["rustup", "run", "stable", "rustc", "-Vv"]).splitlines()[0], flush=True)
    build_env = dict(ENV, CARGO_BUILD_JOBS="3", CARGO_TARGET_DIR=str(target))
    subprocess.run(["cargo", "+stable", "test", "--offline", "--locked", "-p",
                    "operlith-tool-kafka", "--lib", "--no-run"], cwd=source,
                   env=build_env, check=True, timeout=600)
    token = secrets.token_hex(8)
    project = "operlith-schema-removal-" + token
    image = preflight(project, server)
    config = configuration(token, server)
    try:
        compose(project, config, "up", "-d", "--wait", "--wait-timeout", "60",
                "--no-build", "--pull", "never", "registry")
        identity = verify(project, token, image, server)
        health(identity[2])
        print(f"专属服务身份、回环端口和健康检查通过，镜像 {image}，端点 {identity[2]}", flush=True)
        run_test(source, target, identity[2])
        if verify(project, token, image, server) != identity:
            raise RuntimeError("专属资源身份变化")
    finally:
        # 无法完整核对资源时停止清理，避免影响其他资源。
        cleanup(project, token, image, server, config)
        print("专属容器、网络和卷计数均为 0", flush=True)


if __name__ == "__main__":
    main()
