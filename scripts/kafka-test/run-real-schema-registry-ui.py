#!/usr/bin/env python3
"""在独占本机 Kafka 和 Schema Registry 上运行离屏版本选择测试。"""

import argparse
import base64
import json
import os
from pathlib import Path
import platform
import re
import secrets
import signal
import socket
import subprocess
import time
from urllib.error import URLError
from urllib.request import ProxyHandler, Request, build_opener

SOURCE = Path(__file__).resolve().parents[2]
IMAGES = {
    "kafka": ("apache/kafka:4.0.0", "sha256:3f7b939115cd4872e9cee9369d80bd69712fde55f9902f46d793f64848dedc75"),
    "registry": ("confluentinc/cp-schema-registry:8.3.1", "sha256:f0cfd047a839c1ace54d93b92e3459f0d03dc3b5c9db1192a2246fd79b4f44c4"),
}
VOLUMES = {
    "kafka-data": "/var/lib/kafka/data",
    "kafka-secrets": "/etc/kafka/secrets",
    "kafka-config": "/mnt/shared/config",
}
REGISTRY_TMPFS = ["/etc/schema-registry/secrets"]
TEST = ("tests::visual_live_tests::real_schema_registry_tests::"
        "real_schema_versions_and_selection_reset_on_live_service")
SCHEMAS = [
    {"type": "object", "properties": {"id": {"type": "integer"}}},
    {"type": "object", "properties": {"id": {"type": "integer"}, "status": {"type": "string"}}},
]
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
    argv = ["docker", "--context", "desktop-linux", "compose", "--env-file",
            "/dev/null", "-p", project, "-f", "-", *args]
    result = subprocess.run(argv, input=json.dumps(config), capture_output=True, text=True,
                            env=ENV, timeout=240)
    if result.returncode:
        for line in result.stderr.splitlines()[-12:]:
            print("Compose:", safe_line(line, project), flush=True)
        raise RuntimeError(f"Compose 操作失败，退出码 {result.returncode}")
    return result.stdout.strip()


def safe_line(line, project):
    if re.search(r"password|secret|credential|authorization|access.key|token", line, re.I):
        return "[已隐藏敏感行]"
    line = line.replace(project, "<test-project>").replace(str(Path.home()), "<home>")
    return re.sub(r"\b[0-9a-f]{64}\b", "<id>", line)[:240]


def preflight(project):
    if platform.system() != "Darwin" or platform.machine() != "arm64":
        raise RuntimeError("需要 macOS ARM64")
    host = command(["docker", "context", "inspect", "desktop-linux", "--format",
                    "{{.Endpoints.docker.Host}}"])
    if host != "unix://" + str(Path.home() / ".docker/run/docker.sock"):
        raise RuntimeError("Docker 上下文不是本机 socket")
    for image, image_id in IMAGES.values():
        item = inspect("image", image)
        if (item["Id"], item["Os"], item["Architecture"]) != (image_id, "linux", "arm64"):
            raise RuntimeError("缓存镜像身份或平台不匹配")
    if any(resources(kind, project) for kind in ("container", "network", "volume")):
        raise RuntimeError("专属项目已存在")


def available_port():
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        return listener.getsockname()[1]


def configuration(token, broker_port):
    labels = {"operlith.test-run": token}
    cluster_id = base64.urlsafe_b64encode(secrets.token_bytes(16)).decode().rstrip("=")
    kafka = {
        "image": IMAGES["kafka"][0], "hostname": "kafka", "restart": "unless-stopped",
        "labels": labels,
        "volumes": [f"{name}:{path}" for name, path in VOLUMES.items()],
        "ports": [{"target": broker_port, "published": str(broker_port),
                   "host_ip": "127.0.0.1", "protocol": "tcp"}],
        "environment": {
            "CLUSTER_ID": cluster_id, "KAFKA_NODE_ID": "1",
            "KAFKA_PROCESS_ROLES": "broker,controller",
            "KAFKA_CONTROLLER_QUORUM_VOTERS": "1@kafka:29093",
            "KAFKA_LISTENERS": f"INTERNAL://0.0.0.0:9092,EXTERNAL://0.0.0.0:{broker_port},CONTROLLER://0.0.0.0:29093",
            "KAFKA_ADVERTISED_LISTENERS": f"INTERNAL://kafka:9092,EXTERNAL://127.0.0.1:{broker_port}",
            "KAFKA_LISTENER_SECURITY_PROTOCOL_MAP": "INTERNAL:PLAINTEXT,EXTERNAL:PLAINTEXT,CONTROLLER:PLAINTEXT",
            "KAFKA_INTER_BROKER_LISTENER_NAME": "INTERNAL",
            "KAFKA_CONTROLLER_LISTENER_NAMES": "CONTROLLER",
            "KAFKA_LOG_DIRS": "/var/lib/kafka/data", "KAFKA_AUTO_CREATE_TOPICS_ENABLE": "false",
            "KAFKA_OFFSETS_TOPIC_REPLICATION_FACTOR": "1", "KAFKA_OFFSETS_TOPIC_NUM_PARTITIONS": "1",
            "KAFKA_TRANSACTION_STATE_LOG_REPLICATION_FACTOR": "1",
            "KAFKA_TRANSACTION_STATE_LOG_MIN_ISR": "1", "KAFKA_GROUP_INITIAL_REBALANCE_DELAY_MS": "0",
            "KAFKA_NUM_PARTITIONS": "3",
        },
        "healthcheck": {
            "test": ["CMD-SHELL", f"/opt/kafka/bin/kafka-broker-api-versions.sh --bootstrap-server 127.0.0.1:{broker_port} >/dev/null 2>&1"],
            "interval": "5s", "timeout": "10s", "retries": 30, "start_period": "20s",
        },
    }
    registry = {
        "image": IMAGES["registry"][0], "hostname": "schema-registry", "restart": "unless-stopped",
        "labels": labels, "tmpfs": REGISTRY_TMPFS, "depends_on": {"kafka": {"condition": "service_healthy"}},
        "ports": [{"target": 8081, "host_ip": "127.0.0.1", "protocol": "tcp"}],
        "environment": {
            "SCHEMA_REGISTRY_HOST_NAME": "schema-registry",
            "SCHEMA_REGISTRY_LISTENERS": "http://0.0.0.0:8081",
            "SCHEMA_REGISTRY_KAFKASTORE_BOOTSTRAP_SERVERS": "PLAINTEXT://kafka:9092",
            "SCHEMA_REGISTRY_KAFKASTORE_TOPIC": "_schemas",
            "SCHEMA_REGISTRY_KAFKASTORE_TOPIC_REPLICATION_FACTOR": "1",
        },
        "healthcheck": {
            "test": ["CMD", "/bin/bash", "-c",
                     "exec 3<>/dev/tcp/127.0.0.1/8081; printf 'GET /subjects HTTP/1.1\\r\\nHost: localhost\\r\\nConnection: close\\r\\n\\r\\n' >&3; grep -q '\\[' <&3"],
            "interval": "5s", "timeout": "10s", "retries": 60, "start_period": "30s",
        },
    }
    return {"services": {"kafka": kafka, "registry": registry},
            "networks": {"default": {"labels": labels}},
            "volumes": {name: {"labels": labels} for name in VOLUMES}}


def verify_container(item, project, token, service, broker_port, complete):
    labels, host = item["Config"]["Labels"], item["HostConfig"]
    image, image_id = IMAGES[service]
    if (item["Name"] != f"/{project}-{service}-1" or item["Image"] != image_id
            or item["Config"]["Image"] != image or labels.get("operlith.test-run") != token
            or labels.get("com.docker.compose.project") != project
            or labels.get("com.docker.compose.service") != service
            or host.get("Privileged") or host.get("PublishAllPorts")
            or host["RestartPolicy"]["Name"] != "unless-stopped"):
        raise RuntimeError("容器归属或配置不匹配")
    if set(host.get("Tmpfs") or {}) != (set(REGISTRY_TMPFS) if service == "registry" else set()):
        raise RuntimeError("临时内存挂载不匹配")
    mounts = [mount for mount in item["Mounts"] if mount["Type"] != "tmpfs"]
    expected = {(project + "_" + name, path) for name, path in VOLUMES.items()} if service == "kafka" else set()
    if (any(mount["Type"] != "volume" for mount in mounts)
            or {(mount.get("Name"), mount["Destination"]) for mount in mounts} != expected):
        raise RuntimeError("发现未授权持久挂载")
    ports = [(key, binding) for key, bindings in (item["NetworkSettings"]["Ports"] or {}).items()
             for binding in (bindings or [])]
    if not complete:
        return None
    if not item["State"]["Running"] or item["State"].get("Health", {}).get("Status") != "healthy":
        raise RuntimeError("专属服务尚未健康")
    if service == "kafka":
        if (len(ports) != 1 or ports[0][0] != f"{broker_port}/tcp"
                or ports[0][1]["HostIp"] != "127.0.0.1"
                or ports[0][1]["HostPort"] != str(broker_port)):
            raise RuntimeError("Kafka 回环端口不匹配")
    if service == "registry":
        if (len(ports) != 1 or ports[0][0] != "8081/tcp" or ports[0][1]["HostIp"] != "127.0.0.1"
                or not ports[0][1]["HostPort"].isdigit()):
            raise RuntimeError("Registry 回环端口不匹配")
        return "http://127.0.0.1:" + ports[0][1]["HostPort"]
    return None


def verify(project, token, broker_port, complete=False):
    ids = resources("container", project).splitlines()
    networks = resources("network", project).splitlines()
    volumes = resources("volume", project).splitlines()
    expected_volumes = {project + "_" + name: name for name in VOLUMES}
    if (len(ids) > 2 or len(networks) > 1 or len(volumes) > len(VOLUMES)
            or not set(volumes).issubset(expected_volumes)):
        raise RuntimeError("专属资源数量异常")
    if complete and (len(ids) != 2 or len(networks) != 1 or len(volumes) != len(VOLUMES)):
        raise RuntimeError("缺少专属服务")
    for name in volumes:
        volume = inspect("volume", name)
        labels = volume.get("Labels") or {}
        if (volume["Name"] != name or labels.get("operlith.test-run") != token
                or labels.get("com.docker.compose.project") != project
                or labels.get("com.docker.compose.volume") != expected_volumes[name]):
            raise RuntimeError("专属卷归属不匹配")
        users = docker("container", "ls", "-aq", "--no-trunc", "--filter", "volume=" + name).splitlines()
        if not set(users).issubset(set(ids)):
            raise RuntimeError("专属卷被其他容器使用")
    endpoint = None
    services = set()
    for cid in ids:
        if not re.fullmatch(r"[0-9a-f]{64}", cid):
            raise RuntimeError("容器 ID 无效")
        item = inspect("container", cid)
        service = item["Config"]["Labels"].get("com.docker.compose.service")
        if service not in IMAGES or service in services or item["Id"] != cid:
            raise RuntimeError("服务身份重复或无效")
        services.add(service)
        endpoint = verify_container(item, project, token, service, broker_port, complete) or endpoint
    for nid in networks:
        if not re.fullmatch(r"[0-9a-f]{64}", nid):
            raise RuntimeError("网络 ID 无效")
        net = inspect("network", nid)
        labels = net.get("Labels") or {}
        if (net["Id"] != nid or net["Name"] != project + "_default" or net["Internal"]
                or net["Driver"] != "bridge"
                or labels.get("operlith.test-run") != token
                or labels.get("com.docker.compose.project") != project
                or not set(net.get("Containers") or {}).issubset(set(ids))
                or (complete and set(net.get("Containers") or {}) != set(ids))):
            raise RuntimeError("专属网络归属不匹配")
    if complete:
        for cid in ids:
            item = inspect("container", cid)
            if set(item["NetworkSettings"]["Networks"]) != {project + "_default"}:
                raise RuntimeError("容器连接到非专属网络")
    return tuple(sorted(ids)), tuple(sorted(networks)), tuple(sorted(volumes)), endpoint


def request(endpoint, path, body=None, method=None):
    if not re.fullmatch(r"http://127\.0\.0\.1:[0-9]{2,5}", endpoint):
        raise RuntimeError("需要本轮回环地址")
    data = None if body is None else json.dumps(body).encode()
    req = Request(endpoint + path, data=data, method=method,
                  headers={"Content-Type": "application/vnd.schemaregistry.v1+json"})
    opener = build_opener(ProxyHandler({}))
    with opener.open(req, timeout=10) as response:
        return json.load(response)


def seed(endpoint, subject):
    if request(endpoint, "/subjects") != []:
        raise RuntimeError("新 Registry 不为空")
    result = request(endpoint, f"/config/{subject}", {"compatibility": "NONE"}, "PUT")
    if result.get("compatibility") != "NONE":
        raise RuntimeError("专属 Subject 兼容性设置失败")
    for schema in SCHEMAS:
        request(endpoint, f"/subjects/{subject}/versions",
                {"schemaType": "JSON", "schema": json.dumps(schema, separators=(",", ":"))})
    return verify_data(endpoint, subject)


def verify_data(endpoint, subject):
    if request(endpoint, "/subjects") != [subject]:
        raise RuntimeError("Registry Subject 不匹配")
    if request(endpoint, f"/subjects/{subject}/versions") != [1, 2]:
        raise RuntimeError("Registry 版本列表不匹配")
    ids = []
    for version, schema in enumerate(SCHEMAS, 1):
        item = request(endpoint, f"/subjects/{subject}/versions/{version}")
        if (item["subject"] != subject or item["version"] != version or item["schemaType"] != "JSON"
                or json.loads(item["schema"]) != schema or item["id"] <= 0):
            raise RuntimeError("Registry 版本内容不匹配")
        ids.append(item["id"])
    if ids[0] == ids[1]:
        raise RuntimeError("Registry 版本 ID 重复")
    return ids


def run_test(source, target, endpoint, subject):
    port = endpoint.rsplit(":", 1)[1]
    env = dict(ENV, CARGO_BUILD_JOBS="3", CARGO_TARGET_DIR=str(target),
               OPERLITH_TEST_REAL_SCHEMA_REGISTRY_PORT=port, OPERLITH_TEST_REAL_SCHEMA_SUBJECT=subject)
    args = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-tool-kafka",
            "--lib", TEST, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"]
    proc = subprocess.Popen(args, cwd=source, env=env, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, text=True, start_new_session=True)
    try:
        output, _ = proc.communicate(timeout=180)
    except subprocess.TimeoutExpired:
        os.killpg(proc.pid, signal.SIGKILL)
        proc.communicate()
        raise RuntimeError("测试超时，已终止本轮进程组") from None
    print(output, end="", flush=True)
    if (proc.returncode or f"test {TEST} ..." not in output
            or len(re.findall(r"(?m)^test result: ok\. 1 passed; 0 failed; 0 ignored;", output)) != 1):
        raise RuntimeError("精确测试未通过一次")


def cleanup(project, token, broker_port, config):
    ids, networks, volumes, _ = verify(project, token, broker_port)
    if ids or networks or volumes:
        compose(project, config, "down", "--volumes")
    if any(resources(kind, project) for kind in ("container", "network", "volume")):
        raise RuntimeError("专属资源尚未清理")


def diagnose(project, token, broker_port):
    try:
        ids, networks, volumes, _ = verify(project, token, broker_port)
    except (RuntimeError, KeyError, ValueError):
        print("无法核对部分资源归属，跳过状态与日志", flush=True)
        return
    print(f"已核对专属容器数={len(ids)} 网络数={len(networks)} 卷数={len(volumes)}", flush=True)
    for cid in ids:
        item = inspect("container", cid)
        service = item["Config"]["Labels"]["com.docker.compose.service"]
        state = item["State"]
        health = state.get("Health") or {}
        last = (health.get("Log") or [])[-1:]
        code = last[0].get("ExitCode") if last else None
        print(f"服务={service} 状态={state['Status']} 退出码={state['ExitCode']} "
              f"重启={item['RestartCount']} 健康={health.get('Status', '无')} 最近检查码={code}", flush=True)
        if last:
            for line in last[0].get("Output", "").splitlines()[-3:]:
                print(f"{service} 健康:", safe_line(line, project), flush=True)
        result = subprocess.run(["docker", "--context", "desktop-linux", "logs", "--tail", "25", cid],
                                capture_output=True, text=True, env=ENV, timeout=15)
        for line in (result.stdout + "\n" + result.stderr).splitlines()[-8:]:
            print(f"{service}:", safe_line(line, project), flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=SOURCE)
    parser.add_argument("--target-dir", type=Path, required=True)
    args = parser.parse_args()
    source, target = args.source_root.resolve(strict=True), args.target_dir.resolve()
    print(command(["rustup", "run", "stable", "rustc", "-Vv"]).splitlines()[0], flush=True)
    build_env = dict(ENV, CARGO_BUILD_JOBS="3", CARGO_TARGET_DIR=str(target))
    subprocess.run(["cargo", "+stable", "test", "--offline", "--locked", "-p",
                    "operlith-tool-kafka", "--lib", "--no-run"], cwd=source,
                   env=build_env, check=True, timeout=600)
    token = secrets.token_hex(16)
    project, subject = "operlith-real-schema-" + token, f"operlith.acceptance.{token}-value"
    preflight(project)
    broker_port = available_port()
    config = configuration(token, broker_port)
    stage = "启动"
    try:
        compose(project, config, "up", "-d", "--wait", "--wait-timeout", "180",
                "--no-build", "--pull", "never")
        stage = "健康与身份"
        ids, networks, volumes, endpoint = verify(project, token, broker_port, complete=True)
        if endpoint is None:
            raise RuntimeError("缺少 Registry 回环端口")
        print(f"专属 Kafka 和 Registry 健康，端点 {endpoint}", flush=True)
        stage = "预置与独立回读"
        versions = seed(endpoint, subject)
        stage = "GPUI 测试"
        run_test(source, target, endpoint, subject)
        stage = "结束回读"
        if verify(project, token, broker_port, complete=True) != (ids, networks, volumes, endpoint):
            raise RuntimeError("专属服务身份变化")
        if verify_data(endpoint, subject) != versions:
            raise RuntimeError("Registry 版本 ID 变化")
        print("独立回读两版内容和版本 ID 一致", flush=True)
    except (RuntimeError, OSError, URLError, ValueError) as error:
        print(f"失败阶段={stage} 类型={type(error).__name__}", flush=True)
        diagnose(project, token, broker_port)
        raise
    finally:
        cleanup(project, token, broker_port, config)
        print("专属容器、网络和卷计数均为 0", flush=True)


if __name__ == "__main__":
    main()
