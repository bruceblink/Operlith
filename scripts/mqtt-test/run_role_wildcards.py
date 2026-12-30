#!/usr/bin/env python3
"""核对专属 Mosquitto 2.0 与 2.1 的 Role 通配订阅字段。"""

import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
import uuid

import run_acl as acl
import run_role_write as roles

NEW_ID = "sha256:fa12172a051310efe5bcb7a6a11b77bd5faacb82cbacd7742aa758bf024fd8e4"
NEW_IMAGE = "eclipse-mosquitto@" + NEW_ID
CASES = {
    "wire": ("docker_role_wildcard_wire", "role_wildcard_fields_on_live_brokers"),
    "product": ("docker_management_read", "wildcard_tests::role_wildcards_on_live_brokers"),
}


def prepare(directory, project, image, modern, canonical):
    roles.prepare(directory, project, True)
    state = directory / "state/security.json"
    config = json.loads(state.read_text(encoding="utf8"))
    config["roles"].append({"rolename": "fixture-default", "acls": []})
    if modern:
        for value in (True, False):
            config["roles"].append({"rolename": "fixture-" + str(value).lower(),
                                    "allowwildcardsubs": value, "acls": []})
        if canonical:
            # 2.1 在首次保存时写出缺省 true，提前按其实际格式设置对照角色。
            for role in config["roles"]:
                role.setdefault("allowwildcardsubs", True)
    state.write_text(json.dumps(config), encoding="utf8")
    compose = directory / "compose.yaml"
    document = json.loads(compose.read_text(encoding="utf8"))
    document["services"]["broker"]["image"] = image
    compose.write_text(json.dumps(document), encoding="utf8")


def verify(engine, env, directory, project, image, image_id, complete=False):
    return acl.verify(engine, env, directory, project, complete,
                      role_state=directory / "state", image_ref=image, image_id=image_id)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=acl.REPO)
    parser.add_argument("--target-dir", type=Path, required=True)
    parser.add_argument("--case", choices=CASES, required=True)
    args = parser.parse_args()
    source = args.source_root.resolve(strict=True)
    if os.environ.get("DOCKER_HOST") or os.environ.get("DOCKER_CONTEXT"):
        raise RuntimeError("不允许覆盖 Docker 端点")
    engine = Path.home() / ".docker/run/docker.sock"
    if not engine.is_socket() or not acl.PLUGIN.is_file():
        raise RuntimeError("需要本机 Docker socket 和 Compose 插件")
    with tempfile.TemporaryDirectory(prefix="operlith-mqtt-wildcards-", dir="/tmp") as temp:
        root = Path(temp).resolve()
        config = root / "docker"
        (config / "cli-plugins").mkdir(parents=True, mode=0o700)
        (config / "cli-plugins/docker-compose").symlink_to(acl.PLUGIN.resolve(strict=True))
        env = {k: v for k, v in os.environ.items() if not k.startswith(("DOCKER_", "COMPOSE_"))}
        env.update(DOCKER_CONFIG=str(config), CARGO_TARGET_DIR=str(args.target_dir.resolve()),
                   CARGO_BUILD_JOBS="3")
        if acl.docker(engine, env, "info", "--format", "{{.OSType}} {{.Architecture}}") != "linux aarch64":
            raise RuntimeError("需要本机 ARM64 引擎")
        images = ((acl.IMAGE, acl.IMAGE_ID), (NEW_IMAGE, NEW_ID))
        for image, image_id in images:
            item = acl.inspect(engine, env, "image", image)
            if item["Id"] != image_id or item["Architecture"] != "arm64" or item["Os"] != "linux":
                raise RuntimeError("缓存镜像身份不匹配")
        target, name = CASES[args.case]
        cargo = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-infra-mqtt",
                 "--features", "native", "--test", target]
        subprocess.run(cargo + ["--no-run"], cwd=source, env=env, check=True, timeout=600)
        listing = subprocess.run(cargo + ["--", "--ignored", "--exact", "--list"], cwd=source,
                                 env=env, check=True, timeout=60, capture_output=True, text=True)
        if listing.stdout.splitlines().count(name + ": test") != 1:
            raise RuntimeError("精确测试不存在或不唯一")
        projects = []
        try:
            for label, (image, image_id) in zip(("old", "new"), images, strict=True):
                project = "operlith-mqtt-wildcards-" + uuid.uuid4().hex
                directory = root / label
                directory.mkdir(mode=0o700)
                if any(acl.resources(engine, env, project).values()):
                    raise RuntimeError("专属项目已存在")
                prepare(directory, project, image, label == "new", args.case == "product")
                acl.compose(engine, env, directory, project, "config", "--quiet")
                projects.append((directory, project, image, image_id))
                acl.compose(engine, env, directory, project, "up", "-d", "--no-build", "--pull", "never")
                identity, port = verify(engine, env, directory, project, image, image_id, True)
                acl.wait_ready(port)
                env[f"OPERLITH_TEST_MQTT_ROLE_{label.upper()}_PORT"] = str(port)
                env[f"OPERLITH_TEST_MQTT_ROLE_{label.upper()}_STATE"] = str(directory / "state")
                projects[-1] = (directory, project, image, image_id, identity, port)
            result = subprocess.run(cargo + ["--", "--ignored", "--exact", name, "--nocapture",
                                              "--test-threads=1"], cwd=source, env=env,
                                    capture_output=True, text=True, timeout=120)
            output = result.stdout + "\n" + result.stderr
            logs = source / "target/mqtt-role-wildcard-evidence"
            logs.mkdir(mode=0o700, parents=True, exist_ok=True)
            path = logs / ("test-" + uuid.uuid4().hex + ".log")
            fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
            with os.fdopen(fd, "w", encoding="utf8") as file:
                file.write(output)
            for directory, project, image, image_id, identity, port in projects:
                if verify(engine, env, directory, project, image, image_id, True) != (identity, port):
                    raise RuntimeError("测试期间资源身份变化")
            names = re.findall(r"(?m)^test ([\w:]+) \.\.\.", output)
            summaries = re.findall(r"(?m)^test result:[^\r\n]*", output)
            print("测试", name, summaries, "回环", [p[-1] for p in projects], "日志", path.name, flush=True)
            if (result.returncode or names != [name] or len(summaries) != 1
                    or not summaries[0].startswith("test result: ok. 1 passed; 0 failed;")):
                raise RuntimeError("精确测试失败")
        finally:
            for entry in reversed(projects):
                directory, project, image, image_id = entry[:4]
                found, _ = verify(engine, env, directory, project, image, image_id)
                if found["container"] or found["network"]:
                    acl.compose(engine, env, directory, project, "down")
                if any(acl.resources(engine, env, project).values()):
                    raise RuntimeError("专属资源未清理")
            print("专属容器、网络、卷均已清理", flush=True)


if __name__ == "__main__":
    main()
