#!/usr/bin/env python3
"""在独占 Mosquitto 测试服务验证合成 Role 写入和拒绝。"""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import uuid

import run_acl as acl
from run_management_read import security_config

TESTS = (
    "role_tests::role_write_round_trip_on_live_brokers",
    "role_tests::denied_role_delete_does_not_publish_on_live_broker",
)


def prepare(directory, project, allowed):
    acl.prepare(directory, project, "subscribe")
    state = directory / "state"
    state.mkdir(mode=0o777)
    state.chmod(0o777)
    config = security_config(True, allowed)
    config["groups"][0]["clients"] = []
    config["clients"][0]["roles"] = []
    config["roles"].append({
        "rolename": "fixture-control", "textname": "控制角色",
        "acls": [{"acltype": "publishClientSend", "topic": "operlith/control/unchanged",
                  "allow": True, "priority": 2}],
    })
    if not allowed:
        for label in ("v5", "311"):
            config["roles"].append({
                "rolename": "ol-denied-" + label, "textname": "拒绝测试目标",
                "textdescription": "保持不变",
                "acls": [{"acltype": "publishClientSend", "topic": "operlith/denied/" + label,
                          "allow": True, "priority": 4}],
            })
    (state / "security.json").write_text(json.dumps(config), encoding="utf8")
    (state / "security.json").chmod(0o666)
    conf = directory / "config/mosquitto.conf"
    conf.write_text(conf.read_text(encoding="utf8").replace(
        "/mosquitto/config/security.json", "/mosquitto/state/security.json"
    ) + "log_type debug\n", encoding="utf8")
    document = json.loads((directory / "compose.yaml").read_text(encoding="utf8"))
    document["services"]["broker"]["volumes"].append(f"{state}:/mosquitto/state:rw")
    (directory / "compose.yaml").write_text(json.dumps(document), encoding="utf8")


def verify(engine, env, directory, project, complete=False):
    return acl.verify(engine, env, directory, project, complete, role_state=directory / "state")


def publications(engine, env, cid, clients):
    logs = acl.docker(engine, env, "logs", cid)
    return {client: sum(f"Received PUBLISH from {client} (" in line
                        and "'$CONTROL/dynamic-security/v1'" in line
                        for line in logs.splitlines()) for client in clients}


def run_tests(source, env):
    cargo = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-infra-mqtt",
             "--features", "native", "--test", "docker_management_read"]
    subprocess.run(cargo + ["--no-run"], cwd=source, env=env, check=True, timeout=600)
    return [subprocess.run(cargo + ["--", "--ignored", "--exact", name, "--nocapture",
                                   "--test-threads=1"], cwd=source, env=env,
                           capture_output=True, text=True, timeout=60) for name in TESTS]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=acl.REPO)
    parser.add_argument("--target-dir", type=Path, required=True)
    args = parser.parse_args()
    source = args.source_root.resolve(strict=True)
    if os.environ.get("DOCKER_HOST") or os.environ.get("DOCKER_CONTEXT"):
        raise RuntimeError("不允许覆盖 Docker 端点")
    engine = Path.home() / ".docker/run/docker.sock"
    if not engine.is_socket() or not acl.PLUGIN.is_file():
        raise RuntimeError("本机 Docker socket 或 Compose 插件不可用")
    with tempfile.TemporaryDirectory(prefix="operlith-mqtt-role-", dir="/tmp") as temp:
        root = Path(temp).resolve()
        config = root / "docker"
        (config / "cli-plugins").mkdir(parents=True, mode=0o700)
        (config / "cli-plugins/docker-compose").symlink_to(acl.PLUGIN.resolve(strict=True))
        env = {key: value for key, value in os.environ.items()
               if not key.startswith(("DOCKER_", "COMPOSE_"))}
        env.update(DOCKER_CONFIG=str(config), CARGO_TARGET_DIR=str(args.target_dir.resolve()),
                   CARGO_BUILD_JOBS="3")
        if acl.docker(engine, env, "info", "--format", "{{.OSType}} {{.Architecture}}") != "linux aarch64":
            raise RuntimeError("需要本机 ARM64 引擎")
        image = acl.inspect(engine, env, "image", acl.IMAGE)
        if image["Id"] != acl.IMAGE_ID or image["Architecture"] != "arm64":
            raise RuntimeError("缓存镜像身份不匹配")
        projects = []
        try:
            for label, allowed in (("allowed", True), ("denied", False)):
                project = "operlith-mqtt-role-" + uuid.uuid4().hex
                directory = root / label
                directory.mkdir(mode=0o700)
                if any(acl.resources(engine, env, project).values()):
                    raise RuntimeError("专属项目已存在")
                prepare(directory, project, allowed)
                acl.compose(engine, env, directory, project, "config", "--quiet")
                projects.append((directory, project))
                acl.compose(engine, env, directory, project, "up", "-d", "--no-build", "--pull", "never")
                identity, port = verify(engine, env, directory, project, True)
                acl.wait_ready(port)
                env[f"OPERLITH_TEST_MQTT_MANAGEMENT_{label.upper()}_PORT"] = str(port)
                env[f"OPERLITH_TEST_MQTT_ROLE_{label.upper()}_STATE"] = str(directory / "state")
                projects[-1] = (directory, project, identity, port)
            results = run_tests(source, env)
            logs = source / "target/mqtt-role-evidence"
            logs.mkdir(mode=0o700, parents=True, exist_ok=True)
            passed = True
            for name, result in zip(TESTS, results, strict=True):
                output = result.stdout + "\n" + result.stderr
                path = logs / ("test-" + uuid.uuid4().hex + ".log")
                fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
                with os.fdopen(fd, "w", encoding="utf8") as file:
                    file.write(output)
                names = re.findall(r"(?m)^test ([\w:]+) \.\.\.", output)
                summaries = re.findall(r"(?m)^test result:[^\r\n]*", output)
                ok = (result.returncode == 0 and names == [name] and len(summaries) == 1
                      and summaries[0].startswith("test result: ok. 1 passed; 0 failed;"))
                print(name, summaries, "日志", path.name, flush=True)
                passed &= ok
            for directory, project, identity, port in projects:
                if verify(engine, env, directory, project, True) != (identity, port):
                    raise RuntimeError("测试期间资源身份变化")
            allowed = publications(engine, env, projects[0][2]["container"][0], ("ol-role-v5", "ol-role-311"))
            denied = publications(engine, env, projects[1][2]["container"][0], ("ol-role-deny-v5", "ol-role-deny-311"))
            print("授权控制发布", allowed, "拒绝控制发布", denied,
                  "回环", projects[0][3], projects[1][3], flush=True)
            if not passed or any(n != 5 for n in allowed.values()) or any(denied.values()):
                raise RuntimeError("Role 实测或控制发布计数不符")
        finally:
            for entry in reversed(projects):
                directory, project = entry[:2]
                found, _ = verify(engine, env, directory, project)
                if found["container"] or found["network"]:
                    acl.compose(engine, env, directory, project, "down")
                if any(acl.resources(engine, env, project).values()):
                    raise RuntimeError("专属资源未清理")
            print("专属容器、网络、卷均已清理", flush=True)


if __name__ == "__main__":
    main()
