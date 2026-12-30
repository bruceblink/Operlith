#!/usr/bin/env python3
"""用两个独立 Mosquitto 测试服务核对管理读取权限。"""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import uuid

import run_acl as acl


def security_config(allowed, response_allowed=True):
    response = "$CONTROL/dynamic-security/v1/response"
    request = "$CONTROL/dynamic-security/v1"
    return {
        "anonymousGroup": "fixture-group",
        "clients": [{"username": "fixture-client", "disabled": True}],
        "groups": [{"groupname": "fixture-group", "roles": [{"rolename": "fixture-role", "priority": 0}]}],
        "roles": [{"rolename": "fixture-role", "acls": [
            {"acltype": "subscribeLiteral", "topic": response, "allow": response_allowed, "priority": 0},
            {"acltype": "publishClientReceive", "topic": response, "allow": True, "priority": 0},
            {"acltype": "publishClientSend", "topic": request, "allow": allowed, "priority": 0},
        ]}],
    }


def control_publications(engine, env, project):
    """只返回指定合成客户端的控制主题发布次数，不输出日志正文。"""
    found = acl.resources(engine, env, project)
    if len(found["container"]) != 1:
        raise RuntimeError("专属 Broker 容器缺失")
    logs = acl.docker(engine, env, "logs", found["container"][0])
    return {
        client: sum(
            f"Received PUBLISH from {client} (" in line
            and "'$CONTROL/dynamic-security/v1'" in line
            for line in logs.splitlines()
        )
        for client in ("ol-suback-v5", "ol-suback-311")
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=acl.REPO)
    parser.add_argument("--target-dir", type=Path, required=True)
    parser.add_argument("--case", choices=("publish", "response-subscription"), default="publish")
    args = parser.parse_args()
    source = args.source_root.resolve(strict=True)
    target = args.target_dir.resolve()
    if os.environ.get("DOCKER_HOST") or os.environ.get("DOCKER_CONTEXT"):
        raise RuntimeError("不允许覆盖 Docker 端点")
    engine = Path.home() / ".docker/run/docker.sock"
    if not engine.is_socket() or not acl.PLUGIN.is_file():
        raise RuntimeError("本机 Docker socket 或 Compose 插件不可用")
    with tempfile.TemporaryDirectory(prefix="operlith-mqtt-management-", dir="/tmp") as temp:
        root = Path(temp).resolve()
        config = root / "docker"
        (config / "cli-plugins").mkdir(parents=True, mode=0o700)
        (config / "cli-plugins/docker-compose").symlink_to(acl.PLUGIN.resolve(strict=True))
        env = {key: value for key, value in os.environ.items() if not key.startswith("DOCKER_")}
        env.update(DOCKER_CONFIG=str(config), CARGO_TARGET_DIR=str(target), CARGO_BUILD_JOBS="3")
        if acl.docker(engine, env, "info", "--format", "{{.OSType}} {{.Architecture}}") != "linux aarch64":
            raise RuntimeError("需要本机 ARM64 引擎")
        image = acl.inspect(engine, env, "image", acl.IMAGE)
        if image["Id"] != acl.IMAGE_ID or image["Architecture"] != "arm64":
            raise RuntimeError("缓存镜像身份不匹配")
        cargo = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-infra-mqtt",
                 "--features", "native", "--test", "docker_management_read"]
        subprocess.run(cargo + ["--no-run"], cwd=source, env=env, check=True, timeout=600)
        projects = []
        try:
            for label, allowed in (("allowed", True), ("denied", False)):
                project = "operlith-mqtt-management-" + uuid.uuid4().hex
                directory = root / label
                directory.mkdir(mode=0o700)
                if any(acl.resources(engine, env, project).values()):
                    raise RuntimeError("专属项目已存在")
                acl.prepare(directory, project, "subscribe")
                config = (security_config(True, allowed) if args.case == "response-subscription"
                          else security_config(allowed))
                (directory / "config/security.json").write_text(json.dumps(config), encoding="utf8")
                if args.case == "response-subscription":
                    with (directory / "config/mosquitto.conf").open("a", encoding="utf8") as file:
                        file.write("log_type debug\n")
                acl.compose(engine, env, directory, project, "config", "--quiet")
                projects.append((directory, project))
                acl.compose(engine, env, directory, project, "up", "-d", "--no-build", "--pull", "never")
                identity, port = acl.verify(engine, env, directory, project, complete=True)
                acl.wait_ready(port)
                env[f"OPERLITH_TEST_MQTT_MANAGEMENT_{label.upper()}_PORT"] = str(port)
                projects[-1] = (directory, project, identity, port)
            name = ("suback_tests::docker_management_response_subscription_is_required"
                    if args.case == "response-subscription" else "docker_mosquitto_management_read_permission")
            result = subprocess.run(cargo + ["--", "--ignored", "--exact", name, "--nocapture",
                                               "--test-threads=1"], cwd=source, env=env,
                                    capture_output=True, text=True, timeout=60)
            output = result.stdout + "\n" + result.stderr
            logs = source / "target/mqtt-management-evidence"
            logs.mkdir(mode=0o700, parents=True, exist_ok=True)
            log = logs / ("test-" + uuid.uuid4().hex + ".log")
            fd = os.open(log, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "w", encoding="utf8") as stream:
                stream.write(output)
            names = re.findall(r"(?m)^test ([\w:]+) \.\.\.", output)
            summaries = re.findall(r"(?m)^test result:[^\r\n]*", output)
            for directory, project, identity, port in projects:
                if acl.verify(engine, env, directory, project, complete=True) != (identity, port):
                    raise RuntimeError("测试期间资源身份变化")
            if args.case == "response-subscription":
                counts = [control_publications(engine, env, entry[1]) for entry in projects]
                print(f"授权控制发布计数 {counts[0]}，拒绝控制发布计数 {counts[1]}", flush=True)
                if not all(count == 3 for count in counts[0].values()) or not all(
                        count == 0 for count in counts[1].values()):
                    raise RuntimeError("控制发布计数与订阅权限不符")
            if (result.returncode or names != [name] or len(summaries) != 1
                    or not summaries[0].startswith("test result: ok. 1 passed; 0 failed;")):
                raise RuntimeError(f"精确测试失败，日志 {log.name}")
            print(f"{summaries[0]}，回环 {projects[0][3]} / {projects[1][3]}，"
                  f"镜像 {acl.IMAGE_ID}，日志 {log.name}", flush=True)
        finally:
            for entry in reversed(projects):
                directory, project = entry[:2]
                found, _ = acl.verify(engine, env, directory, project)
                if found["container"] or found["network"]:
                    acl.compose(engine, env, directory, project, "down")
                if any(acl.resources(engine, env, project).values()):
                    raise RuntimeError("专属资源未清理")
            print("专属容器、网络、卷均已清理", flush=True)


if __name__ == "__main__":
    main()
