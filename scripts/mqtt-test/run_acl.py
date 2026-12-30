#!/usr/bin/env python3
"""用专属 Mosquitto Dynamic Security 测试真实订阅拒绝。"""

import argparse
import json
import os
from pathlib import Path
import re
import socket
import subprocess
import tempfile
import time
import uuid

REPO = Path(__file__).resolve().parents[2]
IMAGE = "eclipse-mosquitto:2.0.20"
IMAGE_ID = "sha256:21421af7b32bf9ce508e9090c8eb13bb81f410ca778dc205506180a6f862d0eb"
PLUGIN = Path("/Applications/Docker.app/Contents/Resources/cli-plugins/docker-compose")
CASES = {
    "subscribe": ("docker_acl", "docker_mosquitto_rejects_unauthorized_subscriptions"),
    "publish-rejection": ("docker_publish_acl", "docker_mqtt5_publish_rejection_is_not_success"),
    "backpressure-cancel": ("docker_backpressure_cancel", "docker_mqtt_cancels_while_backpressured"),
}


def docker(engine, env, *args):
    return subprocess.run(["docker", "--host", "unix://" + str(engine), *args],
                          env=env, check=True, capture_output=True, text=True, timeout=60).stdout.strip()


def inspect(engine, env, kind, name):
    result = json.loads(docker(engine, env, kind, "inspect", name))
    if len(result) != 1:
        raise RuntimeError("资源检查数量异常")
    return result[0]


def resources(engine, env, project):
    label = f"label=com.docker.compose.project={project}"
    return {kind: docker(engine, env, kind, "ls", *flags, "--filter", label).split()
            for kind, flags in (("container", ("-aq", "--no-trunc")),
                                ("network", ("-q", "--no-trunc")), ("volume", ("-q",)))}


def compose(engine, env, root, project, *args):
    return docker(engine, env, "compose", "--env-file", "/dev/null", "-p", project,
                  "-f", str(root / "compose.yaml"), *args)


def acl_config(case, token):
    if case == "publish-rejection":
        acls = [{"acltype": "publishClientSend", "topic": f"operlith/publish/{token}/{suffix}",
                 "allow": allowed, "priority": 0}
                for suffix, allowed in (("allowed-1", True), ("allowed-2", True), ("denied", False))]
        return {"anonymousGroup": "test", "clients": [],
                "groups": [{"groupname": "test", "roles": [{"rolename": "test", "priority": 0}]}],
                "roles": [{"rolename": "test", "acls": acls}]}
    acls = []
    for version in ("3", "5"):
        for suffix in ("allowed", "denied"):
            acls.append({"acltype": "publishClientSend", "topic": f"operlith/acl/{version}/{suffix}",
                         "allow": True, "priority": 0})
        acls.append({"acltype": "publishClientReceive", "topic": f"operlith/acl/{version}/allowed",
                     "allow": True, "priority": 0})
        for suffix, allowed in (("allowed", True), ("denied", False)):
            acls.append({"acltype": "subscribeLiteral", "topic": f"operlith/acl/{version}/{suffix}",
                         "allow": allowed, "priority": 0})
    return {"anonymousGroup": "test", "clients": [],
            "groups": [{"groupname": "test", "roles": [{"rolename": "test", "priority": 0}]}],
            "roles": [{"rolename": "test", "acls": acls}]}


def prepare(root, project, case):
    config = root / "config"
    config.mkdir(mode=0o755)
    config.chmod(0o755)
    (config / "security.json").write_text(json.dumps(acl_config(case, project.rsplit("-", 1)[1])), encoding="utf8")
    (config / "mosquitto.conf").write_text(
        "listener 1883 0.0.0.0\nallow_anonymous true\npersistence false\n"
        "log_dest stdout\nplugin /usr/lib/mosquitto_dynamic_security.so\n"
        "plugin_opt_config_file /mosquitto/config/security.json\n", encoding="utf8")
    (config / "security.json").chmod(0o644)
    (config / "mosquitto.conf").chmod(0o644)
    service = {"image": IMAGE, "pull_policy": "never", "restart": "unless-stopped",
               "user": "1883:1883", "entrypoint": ["/usr/sbin/mosquitto"],
               "command": ["-c", "/mosquitto/config/mosquitto.conf"], "read_only": True,
               "cap_drop": ["ALL"], "ports": ["127.0.0.1::1883"],
               "tmpfs": ["/mosquitto/data", "/mosquitto/log"],
               "volumes": [f"{config}:/mosquitto/config:ro"], "labels": {"operlith.run": project}}
    document = {"services": {"broker": service},
                "networks": {"default": {"labels": {"operlith.run": project}}}}
    (root / "compose.yaml").write_text(json.dumps(document), encoding="utf8")


def verify(engine, env, root, project, complete=False, *, role_state=None,
           image_ref=IMAGE, image_id=IMAGE_ID):
    found = resources(engine, env, project)
    if found["volume"] or len(found["container"]) > 1 or len(found["network"]) > 1:
        raise RuntimeError("专属资源数量异常")
    if complete and (len(found["container"]) != 1 or len(found["network"]) != 1):
        raise RuntimeError("专属资源缺失")
    for net in found["network"]:
        item = inspect(engine, env, "network", net)
        if (item["Name"] != project + "_default" or item["Labels"].get("operlith.run") != project
                or not set(item.get("Containers") or {}).issubset(found["container"])):
            raise RuntimeError("专属网络归属异常")
    port = None
    for cid in found["container"]:
        item = inspect(engine, env, "container", cid)
        labels = item["Config"]["Labels"]
        mounts = item["Mounts"]
        binds = [mount for mount in mounts if mount["Type"] == "bind"]
        expected_binds = {"/mosquitto/config": (root / "config", False)}
        if role_state is not None:
            if role_state != root / "state":
                raise RuntimeError("Role 状态目录无效")
            expected_binds["/mosquitto/state"] = (role_state, True)
        temporary = [mount for mount in mounts if mount["Type"] == "tmpfs"]
        expected_tmpfs = {"/mosquitto/data", "/mosquitto/log"}
        ports = item["NetworkSettings"]["Ports"].get("1883/tcp") or []
        if (item["Id"] != cid or item["Name"] != f"/{project}-broker-1" or item["Image"] != image_id
                or item["Config"]["Image"] != image_ref or labels.get("operlith.run") != project
                or labels.get("com.docker.compose.service") != "broker"
                or item["HostConfig"]["Privileged"] or not item["HostConfig"]["ReadonlyRootfs"]
                or set(item["NetworkSettings"]["Networks"]) != {project + "_default"}
                or set(item["HostConfig"].get("Tmpfs") or {}) != expected_tmpfs
                or len(binds) != len(expected_binds) or len(mounts) != len(binds) + len(temporary)
                or any(mount["Destination"] not in expected_tmpfs for mount in temporary)
                or any(mount["Destination"] not in expected_binds
                       or mount["Source"] != str(expected_binds[mount["Destination"]][0])
                       or mount["RW"] != expected_binds[mount["Destination"]][1] for mount in binds)
                or {mount["Destination"] for mount in binds} != set(expected_binds)
                or len(ports) != 1 or ports[0]["HostIp"] != "127.0.0.1"):
            raise RuntimeError("专属 Broker 配置或归属不匹配")
        port = int(ports[0]["HostPort"])
        if not 1024 < port < 65536 or port == 18883:
            raise RuntimeError("专属回环端口异常")
    return found, port


def wait_ready(port):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=1):
                return
        except OSError:
            time.sleep(0.1)
    raise RuntimeError("专属 Broker 未在回环监听")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=REPO)
    parser.add_argument("--target-dir", type=Path, required=True)
    parser.add_argument("--case", choices=CASES, default="subscribe")
    args = parser.parse_args()
    test_target, test_name = CASES[args.case]
    source, target = args.source_root.resolve(strict=True), args.target_dir.resolve()
    if not (source / f"crates/operlith-infra-mqtt/tests/{test_target}.rs").is_file():
        raise RuntimeError("源码缺少 ACL 测试")
    if os.environ.get("DOCKER_HOST") or os.environ.get("DOCKER_CONTEXT"):
        raise RuntimeError("不允许覆盖 Docker 端点")
    engine = Path.home() / ".docker/run/docker.sock"
    if not engine.is_socket() or not PLUGIN.is_file():
        raise RuntimeError("本机 Docker socket 或 Compose 插件不可用")
    project = "operlith-mqtt-acl-" + uuid.uuid4().hex
    with tempfile.TemporaryDirectory(prefix="operlith-mqtt-acl-", dir="/tmp") as temp:
        root = Path(temp).resolve()
        config = root / "docker"
        (config / "cli-plugins").mkdir(parents=True, mode=0o700)
        (config / "cli-plugins/docker-compose").symlink_to(PLUGIN.resolve(strict=True))
        env = {k: v for k, v in os.environ.items() if not k.startswith("DOCKER_")}
        env["DOCKER_CONFIG"] = str(config)
        if docker(engine, env, "info", "--format", "{{.OSType}} {{.Architecture}}") != "linux aarch64":
            raise RuntimeError("需要本机 ARM64 引擎")
        image = inspect(engine, env, "image", IMAGE)
        if image["Id"] != IMAGE_ID or image["Architecture"] != "arm64":
            raise RuntimeError("缓存镜像身份不匹配")
        if any(resources(engine, env, project).values()):
            raise RuntimeError("专属项目已存在")
        prepare(root, project, args.case)
        compose(engine, env, root, project, "config", "--quiet")
        cargo = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-infra-mqtt",
                 "--features", "native", "--test", test_target]
        env.update(CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS="3")
        subprocess.run(cargo + ["--no-run"], cwd=source, env=env, check=True, timeout=600)
        try:
            print(f"启动专属项目 {project}", flush=True)
            compose(engine, env, root, project, "up", "-d", "--no-build", "--pull", "never")
            initial, port = verify(engine, env, root, project, complete=True)
            wait_ready(port)
            if args.case in ("subscribe", "backpressure-cancel"):
                env["OPERLITH_TEST_MQTT_ACL_PORT"] = str(port)
            else:
                env["OPERLITH_TEST_MQTT_PUBLISH_ACL_PORT"] = str(port)
                env["OPERLITH_TEST_MQTT_PUBLISH_ACL_ID"] = project.rsplit("-", 1)[1]
            result = subprocess.run(cargo + ["--", "--ignored", "--exact", test_name, "--nocapture", "--test-threads=1"],
                                    cwd=source, env=env, capture_output=True, text=True, timeout=120)
            output = result.stdout + "\n" + result.stderr
            log_dir = source / "target" / "mqtt-acl-evidence"
            log_dir.mkdir(mode=0o700, parents=True, exist_ok=True)
            log = log_dir / f"test-{uuid.uuid4().hex}.log"
            fd = os.open(log, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "w", encoding="utf8") as file:
                file.write(output)
            names = re.findall(r"(?m)^test ([\w:]+) \.\.\.", output)
            summaries = re.findall(r"(?m)^test result:[^\r\n]*", output)
            if (result.returncode or names != [test_name] or len(summaries) != 1
                    or not summaries[0].startswith("test result: ok. 1 passed; 0 failed;")):
                raise RuntimeError(f"精确测试失败，日志 {log.name}")
            if verify(engine, env, root, project, complete=True) != (initial, port):
                raise RuntimeError("测试期间资源身份变化")
            print(f"{summaries[0]}，回环 {port}，镜像 {IMAGE_ID}，日志 {log.name}", flush=True)
        finally:
            found, _ = verify(engine, env, root, project)
            if found["container"] or found["network"]:
                compose(engine, env, root, project, "down")
            if any(resources(engine, env, project).values()):
                raise RuntimeError("专属资源未清理")
            print("专属容器、网络、卷均已清理", flush=True)


if __name__ == "__main__":
    main()
