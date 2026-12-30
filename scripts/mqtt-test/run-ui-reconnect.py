#!/usr/bin/env python3
"""仅控制本轮专属 Mosquitto 项目，核对 MQTT 断线与手动恢复。"""

import argparse
import json
import os
from pathlib import Path
import re
import shutil
import signal
import socket
import subprocess
import tempfile
import time
import uuid

SOURCE = Path(__file__).resolve().parents[2]
IMAGE = "eclipse-mosquitto:2.0.20"
IMAGE_ID = "sha256:21421af7b32bf9ce508e9090c8eb13bb81f410ca778dc205506180a6f862d0eb"
TEST = "visual_live_reconnect_tests::real_mqtt5_view_disconnects_and_manually_resubscribes"
SAFE_ENV = {"PATH": os.environ["PATH"], "HOME": os.environ["HOME"], "LC_ALL": "C",
            "CARGO_NET_OFFLINE": "true", "CARGO_BUILD_JOBS": "3"}


def command(*args, timeout=30):
    if args[0] == "docker":
        args = ("docker", "--context", "desktop-linux", *args[1:])
    return subprocess.run(args, env=SAFE_ENV, check=True, capture_output=True, text=True,
                          timeout=timeout).stdout.strip()


def inspect(kind, name):
    items = json.loads(command("docker", kind, "inspect", name))
    if len(items) != 1:
        raise RuntimeError("资源检查结果数量异常")
    return items[0]


def resources(project):
    label = f"label=com.docker.compose.project={project}"
    return {
        "container": sorted(command("docker", "container", "ls", "-aq", "--no-trunc", "--filter", label).split()),
        "network": sorted(command("docker", "network", "ls", "-q", "--no-trunc", "--filter", label).split()),
        "volume": sorted(command("docker", "volume", "ls", "-q", "--filter", label).split()),
    }


def require_local_docker():
    if os.environ.get("DOCKER_HOST") or os.environ.get("DOCKER_CONTEXT") or command("docker", "context", "show") != "desktop-linux":
        raise RuntimeError("需要本机 desktop-linux Docker 上下文")
    context = json.loads(command("docker", "context", "inspect", "desktop-linux"))[0]
    if context["Endpoints"]["docker"]["Host"] != f"unix://{Path.home()}/.docker/run/docker.sock":
        raise RuntimeError("Docker 上下文的本机 socket 不匹配")
    if command("docker", "info", "--format", "{{.OSType}} {{.Architecture}}") != "linux aarch64":
        raise RuntimeError("需要本机 ARM64 Linux Docker 引擎")
    image = inspect("image", IMAGE)
    if image["Architecture"] != "arm64" or image["Os"] != "linux" or image["Id"] != IMAGE_ID:
        raise RuntimeError("需要本机 ARM64 Mosquitto 镜像")
    return image["Id"]


def available_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def compose_config(token, port, root):
    labels = {"operlith.run": token}
    return {
        "services": {"broker": {
            "image": IMAGE, "platform": "linux/arm64", "pull_policy": "never",
            "restart": "unless-stopped", "labels": labels,
            "ports": [f"127.0.0.1:{port}:1883"],
            "volumes": [{"type": "bind", "source": str(root / "mosquitto.conf"),
                         "target": "/mosquitto/config/mosquitto.conf", "read_only": True}],
            "tmpfs": ["/mosquitto/data", "/mosquitto/log"],
            "healthcheck": {
                "test": ["CMD", "mosquitto_sub", "-h", "127.0.0.1", "-p", "1883",
                         "-t", "$$SYS/broker/version", "-C", "1", "-W", "3"],
                "interval": "2s", "timeout": "4s", "retries": 20,
            },
        }},
        "networks": {"default": {"labels": labels}},
    }


def verify(project, token, image_id, port, root, complete=False):
    found = resources(project)
    if (len(found["container"]) > 1 or len(found["network"]) > 1 or found["volume"]
            or (complete and (len(found["container"]) != 1 or len(found["network"]) != 1))):
        raise RuntimeError("专属项目资源数量异常")
    for network in found["network"]:
        item = inspect("network", network)
        if (item["Id"] != network or item["Name"] != f"{project}_default" or item["Labels"].get("operlith.run") != token
                or not set(item.get("Containers") or {}).issubset(found["container"])):
            raise RuntimeError("网络归属或连接对象不匹配")
    for container in found["container"]:
        item = inspect("container", container)
        labels = item["Config"]["Labels"]
        if (item["Id"] != container or item["Name"] != f"/{project}-broker-1"
                or item["Image"] != image_id or item["Config"]["Image"] != IMAGE
                or labels.get("operlith.run") != token
                or labels.get("com.docker.compose.project") != project
                or labels.get("com.docker.compose.service") != "broker"
                or item["HostConfig"]["Privileged"]):
            raise RuntimeError("容器归属不匹配")
        if item["HostConfig"]["PortBindings"] != {
            "1883/tcp": [{"HostIp": "127.0.0.1", "HostPort": str(port)}]
        }:
            raise RuntimeError("容器端口映射不匹配")
        if set(item["NetworkSettings"]["Networks"]) != {f"{project}_default"}:
            raise RuntimeError("容器网络不匹配")
        mounts = item["Mounts"]
        bind = [mount for mount in mounts if mount["Type"] == "bind"]
        if (len(bind) != 1 or bind[0]["Source"] != str(root / "mosquitto.conf")
                or bind[0]["Destination"] != "/mosquitto/config/mosquitto.conf" or bind[0]["RW"]
                or any(m["Type"] != "bind" and not (
                    m["Type"] == "tmpfs" and m["Destination"] in ("/mosquitto/data", "/mosquitto/log")
                ) for m in mounts)
                or set(item["HostConfig"].get("Tmpfs") or {}) != {"/mosquitto/data", "/mosquitto/log"}):
            raise RuntimeError("容器挂载不匹配")
    return found


def wait_marker(process, marker, seconds):
    deadline = time.monotonic() + seconds
    while not marker.is_file():
        if process.poll() is not None or time.monotonic() >= deadline:
            raise RuntimeError("测试提前退出或阶段等待超时")
        time.sleep(0.1)


def stop_process(process):
    if process and process.poll() is None:
        os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait(timeout=5)


def private_cleanup(root, token):
    info = root.lstat()
    if (root.is_symlink() or not root.is_dir() or info.st_uid != os.getuid()
            or info.st_mode & 0o777 != 0o700
            or root.parent.resolve() != Path(tempfile.gettempdir()).resolve()
            or not root.name.startswith("operlith-mqtt-reconnect-")
            or (root / "identity").read_text(encoding="ascii") != token):
        raise RuntimeError("私有目录归属不匹配，保留目录")
    allowed = {"identity", "compose.json", "mosquitto.conf", "test.log", "sync"}
    if any(path.name not in allowed or path.is_symlink() for path in root.iterdir()):
        raise RuntimeError("私有目录含未知文件，保留目录")
    sync = root / "sync"
    if sync.exists() and (not sync.is_dir() or any(
        p.name not in {"ready", "disconnected", "online", "done"} or p.is_symlink() or not p.is_file()
        for p in sync.iterdir()
    )):
        raise RuntimeError("同步目录含未知文件，保留目录")
    shutil.rmtree(root)


def test_log_facts(root):
    output = (root / "test.log").read_text(encoding="utf8", errors="replace")
    names = re.findall(r"(?m)^test ([\w:]+) \.\.\.", output)
    results = re.findall(r"(?m)^test result:[^\r\n]*", output)
    counts = re.findall(r"mqtt_ui_reconnect v5=passed", output)
    locations = re.findall(r"crates/operlith-tool-mqtt/src/visual_live_reconnect_tests\.rs:\d+:\d+", output)
    return names, results, counts, locations


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=SOURCE)
    parser.add_argument("--target-dir", type=Path, default=os.environ.get("CARGO_TARGET_DIR"))
    args = parser.parse_args()
    source = args.source_root.resolve(strict=True)
    if not (source / "crates/operlith-tool-mqtt/src/visual_live_reconnect_tests.rs").is_file():
        raise RuntimeError("源码目录缺少专项测试")
    env = dict(SAFE_ENV)
    if args.target_dir:
        env["CARGO_TARGET_DIR"] = str(args.target_dir.resolve())
    cargo = ["cargo", "+stable", "test", "--locked", "--offline", "-p", "operlith-tool-mqtt", "--lib"]
    subprocess.run(["rustup", "run", "stable", "rustc", "-Vv"], cwd=source, check=True, timeout=30)
    listing = subprocess.run(cargo + [TEST, "--", "--ignored", "--exact", "--list"], cwd=source,
                             env=env, check=True, capture_output=True, text=True, timeout=1800).stdout
    if listing.splitlines().count(TEST + ": test") != 1:
        raise RuntimeError("精确测试不存在或不唯一")
    image_id = require_local_docker()
    token = uuid.uuid4().hex
    project = f"opmr{token[:16]}"
    port = available_port()
    if any(resources(project).values()):
        raise RuntimeError("专属项目名称已存在")
    reports = source / "target" / "mqtt-ui-reconnect-evidence"
    reports.mkdir(parents=True, exist_ok=True)
    report = Path(tempfile.mkdtemp(prefix="run-", dir=reports))
    root = Path(tempfile.mkdtemp(prefix="operlith-mqtt-reconnect-"))
    root = root.resolve()
    root.chmod(0o700)
    (root / "identity").write_text(token, encoding="ascii")
    (root / "mosquitto.conf").write_text("listener 1883\nallow_anonymous true\npersistence false\n", encoding="utf8")
    (root / "compose.json").write_text(json.dumps(compose_config(token, port, root)), encoding="utf8")
    (root / "sync").mkdir(mode=0o700)
    (root / "identity").chmod(0o600)
    (root / "compose.json").chmod(0o600)
    compose = ("docker", "compose", "--env-file", "/dev/null", "-p", project, "-f", str(root / "compose.json"))
    env.update(OPERLITH_TEST_MQTT_PORT=str(port), OPERLITH_TEST_MQTT_UI_DIR=str(root / "sync"),
               OPERLITH_TEST_MQTT_UI_TOPIC=f"operlith/test/ui-reconnect/{token}")
    process = None
    armed = False
    try:
        armed = True
        command(*compose, "up", "-d", "--wait", "--wait-timeout", "60", "--pull", "never", timeout=90)
        initial = verify(project, token, image_id, port, root, complete=True)
        container = initial["container"][0]
        if inspect("container", container)["State"]["Health"]["Status"] != "healthy":
            raise RuntimeError("专属 Broker 未健康")
        print(f"专属 {IMAGE} {image_id} 已健康，回环端口 {port}", flush=True)
        with (root / "test.log").open("w", encoding="utf8") as log:
            process = subprocess.Popen(cargo + [TEST, "--", "--ignored", "--exact", "--nocapture",
                                                 "--test-threads=1"], cwd=source, env=env,
                                       stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
            wait_marker(process, root / "sync/ready", 120)
            if verify(project, token, image_id, port, root, complete=True) != initial:
                raise RuntimeError("停机前资源身份变化")
            command(*compose, "stop", "-t", "10", "broker", timeout=30)
            if inspect("container", container)["State"]["Running"]:
                raise RuntimeError("专属 Broker 未停止")
            if verify(project, token, image_id, port, root, complete=True) != initial:
                raise RuntimeError("停机后资源身份变化")
            print("同一专属 Broker 已停止", flush=True)
            wait_marker(process, root / "sync/disconnected", 30)
            command(*compose, "up", "-d", "--no-recreate", "--wait", "--wait-timeout", "60",
                    "--pull", "never", "broker", timeout=90)
            if verify(project, token, image_id, port, root, complete=True) != initial:
                raise RuntimeError("重启后资源身份变化")
            state = inspect("container", container)["State"]
            if not state["Running"] or state["Health"]["Status"] != "healthy":
                raise RuntimeError("重启后 Broker 未健康")
            print("同一专属 Broker 已重新健康", flush=True)
            (root / "sync/online").touch(exist_ok=False)
            process.wait(timeout=60)
        if not (root / "sync/done").is_file():
            raise RuntimeError("测试未完成关闭阶段")
        names, results, counts, _ = test_log_facts(root)
        if (process.returncode or names != [TEST] or len(results) != 1
                or not results[0].startswith("test result: ok. 1 passed; 0 failed; 0 ignored;")
                or len(counts) != 1):
            raise RuntimeError("MQTT 专项测试失败或未执行")
        print(results[0])
        print(counts[0])
        print(f"MQTT 专项 {TEST} 1/1 通过")
    except BaseException:
        stop_process(process)
        if (root / "test.log").is_file():
            _, results, _, locations = test_log_facts(root)
            for line in results + locations:
                print(line)
        raise
    finally:
        stop_process(process)
        if (root / "test.log").is_file():
            shutil.copyfile(root / "test.log", report / "test.log")
            (report / "test.log").chmod(0o600)
        if armed:
            verify(project, token, image_id, port, root)
            command(*compose, "down", timeout=90)
            if any(resources(project).values()):
                raise RuntimeError("专属资源未清理，保留目录")
        private_cleanup(root, token)
        (report / "cleanup.txt").write_text("专属容器、网络和卷计数均为 0\n", encoding="utf8")
        print(f"专属容器、网络和卷计数均为 0。诊断目录 {report}", flush=True)


if __name__ == "__main__":
    main()
