"""在 macOS ARM64 用本机缓存镜像复验 Broker JMX 指标界面。"""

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
import stat
import subprocess
import tempfile
import time
import urllib.error
import urllib.request

SOURCE = Path(__file__).resolve().parents[2]
IMAGES = {
    "kafka": ("apache/kafka:4.0.0", "sha256:3f7b939115cd4872e9cee9369d80bd69712fde55f9902f46d793f64848dedc75"),
    "exporter": ("ramag-kafka-jmx-exporter:1.6.0", "sha256:ef5210733e90d243ec84bd974581830c9497a6b93c5f7d1e0f063b44636c4bfc"),
}
TEST = "tests::visual_live_tests::broker_jmx_live_tests::real_broker_jmx_permissions_stop_and_recovery"
CONTEXT = "desktop-linux"
TOPIC = "operlith.integration.messages"
KAFKA_VOLUMES = {"data": "/var/lib/kafka/data", "secrets": "/etc/kafka/secrets",
                 "config": "/mnt/shared/config"}
SECRETS = set()
ENV = {"PATH": os.environ["PATH"], "HOME": os.environ["HOME"], "LC_ALL": "C",
       "GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_SYSTEM": "/dev/null",
       "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_TERMINAL_PROMPT": "0",
       "GIT_ALLOW_PROTOCOL": "", "CARGO_NET_OFFLINE": "true", "CARGO_BUILD_JOBS": "3"}


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def absolute(value):
    path = Path(value)
    require(path.is_absolute() and path.resolve() == path, "需要规范绝对路径")
    return path


def command(args, *, env=None, data=None, timeout=60, cwd=None):
    result = subprocess.run(args, input=data, env=env or ENV, cwd=cwd, capture_output=True,
                            text=True, timeout=timeout)
    require(result.returncode == 0, f"命令失败，退出码 {result.returncode}：{redact(result.stderr[-4000:])}")
    return result.stdout


def redact(text):
    for value in sorted(SECRETS, key=len, reverse=True):
        text = text.replace(value, "[已脱敏]")
    return text


def docker(*args, data=None, timeout=60):
    return command(["docker", "--context", CONTEXT, *args], data=data, timeout=timeout).strip()


def inspect(kind, identifier):
    value, = json.loads(docker(kind, "inspect", identifier))
    return value


def available_port():
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        return listener.getsockname()[1]


def write_private(path, text, mode=0o600):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, mode)
    with os.fdopen(fd, "w", encoding="utf8") as file:
        os.fchmod(file.fileno(), mode)
        file.write(text)


def preflight():
    require(platform.system() == "Darwin" and platform.machine() == "arm64", "需要 macOS ARM64")
    endpoint = command(["docker", "context", "inspect", CONTEXT, "--format",
                        "{{.Endpoints.docker.Host}}"]).strip()
    require(endpoint == "unix://" + str(Path.home() / ".docker/run/docker.sock"), "需要本机 Docker Desktop")
    for image, expected in IMAGES.values():
        details = inspect("image", image)
        require(details["Id"] == expected and details["Os"] == "linux"
                and details["Architecture"] == "arm64", "缓存镜像身份或平台不符")


def configuration(root, token, kafka_port, metrics_port, source):
    template = source / "scripts/kafka-test/fixtures/jmx-exporter/exporter.yaml"
    text = template.read_text(encoding="utf8")
    username, password = "fixture-" + secrets.token_hex(8), secrets.token_hex(24)
    SECRETS.update((username, password, base64.b64encode(f"{username}:{password}".encode()).decode()))
    text, users = re.subn(r"(?m)^      username: .+$", "      username: " + username, text)
    text, passwords = re.subn(r"(?m)^      password: .+$", "      password: " + password, text)
    require(users == passwords == 1, "Exporter 测试配置格式不符")
    # 私有父目录限制宿主访问。容器内非 root 用户需要读取只读挂载文件。
    write_private(root / "exporter.yaml", text, 0o644)
    labels = {"operlith.test-run": token}
    config = {
        "services": {
            "kafka": {
                "image": IMAGES["kafka"][0], "pull_policy": "never", "restart": "unless-stopped",
                "hostname": "kafka", "labels": labels,
                "environment": {
                    "CLUSTER_ID": secrets.token_urlsafe(16), "KAFKA_NODE_ID": "1",
                    "KAFKA_PROCESS_ROLES": "broker,controller",
                    "KAFKA_CONTROLLER_QUORUM_VOTERS": "1@kafka:29093",
                    "KAFKA_LISTENERS": "INTERNAL://0.0.0.0:9092,EXTERNAL://0.0.0.0:19092,CONTROLLER://0.0.0.0:29093",
                    "KAFKA_ADVERTISED_LISTENERS": f"INTERNAL://kafka:9092,EXTERNAL://127.0.0.1:{kafka_port}",
                    "KAFKA_LISTENER_SECURITY_PROTOCOL_MAP": "INTERNAL:PLAINTEXT,EXTERNAL:PLAINTEXT,CONTROLLER:PLAINTEXT",
                    "KAFKA_INTER_BROKER_LISTENER_NAME": "INTERNAL",
                    "KAFKA_CONTROLLER_LISTENER_NAMES": "CONTROLLER",
                    "KAFKA_LOG_DIRS": "/var/lib/kafka/data", "KAFKA_AUTO_CREATE_TOPICS_ENABLE": "false",
                    "KAFKA_OFFSETS_TOPIC_REPLICATION_FACTOR": "1",
                    "KAFKA_TRANSACTION_STATE_LOG_REPLICATION_FACTOR": "1",
                    "KAFKA_TRANSACTION_STATE_LOG_MIN_ISR": "1",
                    "KAFKA_GROUP_INITIAL_REBALANCE_DELAY_MS": "0", "JMX_PORT": "9999",
                    "KAFKA_JMX_OPTS": "-Dcom.sun.management.jmxremote=true -Dcom.sun.management.jmxremote.authenticate=false -Dcom.sun.management.jmxremote.ssl=false -Dcom.sun.management.jmxremote.rmi.port=9999 -Djava.rmi.server.hostname=kafka",
                },
                "ports": [f"127.0.0.1:{kafka_port}:19092"],
                "volumes": [f"{key}:{path}" for key, path in KAFKA_VOLUMES.items()],
                "healthcheck": {"test": ["CMD-SHELL", "bash -c 'echo > /dev/tcp/127.0.0.1/19092'"],
                                "interval": "3s", "timeout": "5s", "retries": 40, "start_period": "15s"},
            },
            "exporter": {
                "image": IMAGES["exporter"][0], "pull_policy": "never", "restart": "unless-stopped",
                "labels": labels, "depends_on": {"kafka": {"condition": "service_healthy"}},
                "ports": [f"127.0.0.1:{metrics_port}:9404"],
                "volumes": [{"type": "bind", "source": str(root / "exporter.yaml"),
                             "target": "/opt/jmx-exporter.yaml", "read_only": True}],
            },
        },
        "networks": {"default": {"driver": "bridge", "labels": labels}},
        "volumes": {key: {"labels": labels} for key in KAFKA_VOLUMES},
    }
    write_private(root / "compose.json", json.dumps(config))
    return username, password


class Lab:
    def __init__(self, root, token, kafka_port, metrics_port):
        self.root, self.token = root, token
        self.project = "opjmx" + token
        self.ports = {"kafka": kafka_port, "exporter": metrics_port}
        self.ids = None

    def compose(self, *args, timeout=180):
        return docker("compose", "--env-file", "/dev/null", "-p", self.project,
                      "-f", str(self.root / "compose.json"), *args, timeout=timeout)

    def resources(self, kind):
        flags = {"container": ("-aq", "--no-trunc"), "network": ("-q", "--no-trunc"), "volume": ("-q",)}
        return sorted(docker(kind, "ls", *flags[kind], "--filter",
                             "label=com.docker.compose.project=" + self.project).split())

    def verify(self, complete=False):
        containers, networks, volumes = (self.resources(kind) for kind in ("container", "network", "volume"))
        expected_volumes = {f"{self.project}_{key}": path for key, path in KAFKA_VOLUMES.items()}
        require(len(containers) <= 2 and len(networks) <= 1 and set(volumes) <= set(expected_volumes),
                "专属资源数量异常")
        found, running = {}, set()
        for identifier in containers:
            require(re.fullmatch(r"[0-9a-f]{64}", identifier), "容器 ID 无效")
            c = inspect("container", identifier)
            labels, host = c["Config"]["Labels"], c["HostConfig"]
            service = labels.get("com.docker.compose.service")
            require(c["Id"] == identifier and service in IMAGES and service not in found
                    and c["Name"] == f"/{self.project}-{service}-1"
                    and labels.get("operlith.test-run") == self.token
                    and labels.get("com.docker.compose.project") == self.project
                    and c["Image"] == IMAGES[service][1]
                    and not host.get("Privileged") and not host.get("PublishAllPorts"),
                    "容器身份或权限异常")
            bindings = host.get("PortBindings") or {}
            target = "19092/tcp" if service == "kafka" else "9404/tcp"
            require(bindings == {target: [{"HostIp": "127.0.0.1", "HostPort": str(self.ports[service])}]},
                    "端口绑定异常")
            mounts = c["Mounts"]
            if service == "kafka":
                actual = {m.get("Name"): m["Destination"] for m in mounts if m["Type"] == "volume"}
                require(len(mounts) == len(expected_volumes) and actual == expected_volumes
                        and all(m["RW"] for m in mounts), "Kafka 卷异常")
            else:
                require(len(mounts) == 1 and mounts[0]["Type"] == "bind"
                        and mounts[0]["Source"] == str(self.root / "exporter.yaml")
                        and mounts[0]["Destination"] == "/opt/jmx-exporter.yaml"
                        and not mounts[0]["RW"], "Exporter 挂载异常")
            found[service] = identifier
            if c["State"]["Running"]:
                running.add(identifier)
            require(set(c["NetworkSettings"]["Networks"]) == {f"{self.project}_default"},
                    "容器网络异常")
        for identifier in networks:
            n = inspect("network", identifier)
            require(n["Name"] == f"{self.project}_default"
                    and n["Labels"].get("com.docker.compose.project") == self.project
                    and n["Labels"].get("operlith.test-run") == self.token
                    and n["Driver"] == "bridge" and not n["Internal"]
                    and set(n.get("Containers") or {}) <= set(found.values()), "网络身份异常")
            if complete:
                require(set(n.get("Containers") or {}) == running, "网络运行中容器不匹配")
            users = docker("container", "ls", "-aq", "--no-trunc", "--filter", f"network={identifier}").split()
            require(set(users) <= set(found.values()), "网络被其他容器使用")
        for identifier in volumes:
            v = inspect("volume", identifier)
            require(v["Name"] == identifier and v["Labels"].get("operlith.test-run") == self.token
                    and v["Labels"].get("com.docker.compose.project") == self.project, "卷身份异常")
            users = docker("container", "ls", "-aq", "--no-trunc", "--filter", f"volume={identifier}").split()
            require(set(users) <= ({found["kafka"]} if "kafka" in found else set()), "卷被其他容器使用")
        if complete:
            require(set(found) == set(IMAGES) and len(networks) == 1
                    and set(volumes) == set(expected_volumes), "专属资源不完整")
        identity = (found, tuple(networks), tuple(volumes))
        if self.ids is not None:
            require(identity == self.ids, "专属资源身份变化")
        return identity


def compile_test(source, target):
    version = command(["rustup", "run", "stable", "rustc", "-Vv"])
    require(re.search(r"(?m)^release: \d+\.\d+\.\d+$", version)
            and "host: aarch64-apple-darwin" in version, "需要原生 ARM64 Rust stable")
    env = dict(ENV, CARGO_TARGET_DIR=str(target))
    data = command(["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-tool-kafka",
                    "--lib", "--no-run", "--message-format=json"], env=env, cwd=source, timeout=1800)
    artifacts = [json.loads(line) for line in data.splitlines()]
    paths = [x["executable"] for x in artifacts if x.get("reason") == "compiler-artifact"
             and x["target"]["name"] == "operlith_tool_kafka" and x.get("executable")
             and "lib" in x["target"]["kind"]]
    require(len(paths) == 1, "测试程序不唯一")
    executable = Path(paths[0]).resolve(strict=True)
    require(executable.is_relative_to(target.resolve()), "测试程序不在专属目标内")
    listing = command([str(executable), TEST, "--ignored", "--exact", "--list"])
    require(listing.splitlines().count(f"{TEST}: test") == 1, "精确测试不存在或不唯一")


def scrape(port, username=None, password=None):
    request = urllib.request.Request(f"http://127.0.0.1:{port}/metrics")
    if username is not None:
        token = base64.b64encode(f"{username}:{password}".encode()).decode()
        request.add_header("Authorization", "Basic " + token)
    opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
    try:
        with opener.open(request, timeout=5) as response:
            body = response.read(4 * 1024 * 1024 + 1)
            require(len(body) <= 4 * 1024 * 1024, "指标响应超限")
            return response.status, body.decode("utf8")
    except urllib.error.HTTPError as error:
        return error.code, ""
    except (OSError, urllib.error.URLError):
        return 0, ""


def wait_until(predicate, message, timeout=90, process=None):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        require(process is None or process.poll() is None, "测试进程提前退出")
        if predicate():
            return
        time.sleep(0.5)
    raise RuntimeError(message)


def signal_file(root, name):
    write_private(root / name, "")


def stop_process(process):
    if process and process.poll() is None:
        os.killpg(process.pid, signal.SIGTERM)
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()


def save_diagnostics(lab, report, error):
    parts = [f"首次偏差：{redact(str(error))}\n"]
    commands = [
        ("Compose 状态", ("ps", "--format", "json")),
        ("服务日志末尾", ("logs", "--no-color", "--tail", "80")),
    ]
    if (lab.root / "compose.json").is_file():
        for title, args in commands:
            try:
                result = subprocess.run(
                    ["docker", "--context", CONTEXT, "compose", "--env-file", "/dev/null",
                     "-p", lab.project, "-f", str(lab.root / "compose.json"), *args],
                    env=ENV, capture_output=True, text=True, timeout=20)
                parts.append(f"{title}（退出码 {result.returncode}）\n"
                             + redact(result.stdout + result.stderr)[-65536:] + "\n")
            except (OSError, subprocess.TimeoutExpired) as diagnostic_error:
                parts.append(f"{title}不可用：{redact(str(diagnostic_error))}\n")
        for identifier in lab.resources("container"):
            try:
                state = inspect("container", identifier)["State"]
                parts.append(f"容器 {identifier[:12]} 状态：{state.get('Status')}，"
                             f"健康：{(state.get('Health') or {}).get('Status', '未配置')}\n")
            except (OSError, RuntimeError, ValueError) as diagnostic_error:
                parts.append(f"容器状态不可用：{redact(str(diagnostic_error))}\n")
    write_private(report / "failure.txt", "".join(parts))


def seed(lab):
    kafka = lab.verify(True)[0]["kafka"]
    options = ("exec", "-i", "-e", "JMX_PORT=", "-e", "KAFKA_JMX_OPTS=", kafka)
    base = "/opt/kafka/bin/"
    lab.verify(True)
    docker(*options, base + "kafka-topics.sh", "--bootstrap-server", "kafka:9092",
           "--create", "--topic", TOPIC, "--partitions", "3", "--replication-factor", "1")
    lab.verify(True)
    payload = "".join(f"key-{i}:synthetic-{i}\n" for i in range(300))
    command(["docker", "--context", CONTEXT, *options, base + "kafka-console-producer.sh",
             "--bootstrap-server", "kafka:9092", "--topic", TOPIC,
             "--property", "parse.key=true", "--property", "key.separator=:"],
            data=payload, timeout=60)
    lab.verify(True)
    docker(*options, base + "kafka-console-consumer.sh", "--bootstrap-server", "kafka:9092",
           "--topic", TOPIC, "--from-beginning", "--max-messages", "3", "--timeout-ms", "20000")


def execute(args):
    preflight()
    compile_test(args.source_root, args.target_dir)
    kafka_port, metrics_port = available_port(), available_port()
    require(kafka_port != metrics_port, "回环端口冲突")
    root = Path(tempfile.mkdtemp(prefix="operlith-kafka-jmx.", dir="/private/tmp")).resolve()
    root.chmod(0o700)
    token = secrets.token_hex(8)
    lab = Lab(root, token, kafka_port, metrics_port)
    report = Path(tempfile.mkdtemp(prefix="jmx-ui-run-", dir=SOURCE.parent)).resolve()
    report.chmod(0o700)
    process = None
    started = time.monotonic()
    try:
        require(not any(lab.resources(kind) for kind in ("container", "network", "volume")), "项目名称已占用")
        username, password = configuration(root, token, kafka_port, metrics_port, args.source_root)
        lab.compose("up", "-d", "--wait", "--wait-timeout", "120", "--pull", "never", "--no-build")
        lab.ids = lab.verify(True)
        seed(lab)

        def scrape_state(expected):
            status, body = scrape(metrics_port, username, password)
            return status == 200 and f"jmx_scrape_error {expected}.0" in body.splitlines()

        wait_until(lambda: scrape(metrics_port)[0] == 401 and scrape_state(0), "JMX 未就绪")
        env = dict(ENV, CARGO_TARGET_DIR=str(args.target_dir), OPERLITH_TEST_KAFKA_JMX_STAGE=str(root),
                   OPERLITH_TEST_KAFKA_JMX_BOOTSTRAP_PORT=str(kafka_port),
                   OPERLITH_TEST_KAFKA_JMX_PORT=str(metrics_port),
                   OPERLITH_TEST_KAFKA_JMX_USER=username, OPERLITH_TEST_KAFKA_JMX_PASSWORD=password)
        raw = root / "rust-test.raw"
        fd = os.open(raw, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        with os.fdopen(fd, "w", encoding="utf8") as output:
            process = subprocess.Popen(["cargo", "+stable", "test", "--offline", "--locked",
                                        "-p", "operlith-tool-kafka", "--lib", TEST, "--", "--ignored",
                                        "--exact", "--nocapture", "--test-threads=1"],
                                       cwd=args.source_root, env=env, stdout=output,
                                       stderr=subprocess.STDOUT, start_new_session=True)
        wait_until(lambda: (root / "ready-stop").is_file(), "等待初始指标超时", process=process)
        lab.verify(True)
        lab.compose("stop", "-t", "10", "kafka")
        ids, _, _ = lab.verify(True)
        require(not inspect("container", ids["kafka"])["State"]["Running"]
                and inspect("container", ids["exporter"])["State"]["Running"], "停机状态异常")
        wait_until(lambda: scrape_state(1), "JMX 未报告采集失败", process=process)
        signal_file(root, "stopped")
        wait_until(lambda: (root / "failed").is_file(), "等待失败视图超时", process=process)
        lab.verify(True)
        lab.compose("up", "-d", "--no-recreate", "--wait", "--wait-timeout", "120",
                    "--pull", "never", "--no-build", "kafka")
        lab.verify(True)
        wait_until(lambda: scrape_state(0), "JMX 未恢复", process=process)
        signal_file(root, "recovered")
        process.wait(timeout=120)
        output = raw.read_text(encoding="utf8", errors="replace")
        require(process.returncode == 0 and "running 1 test" in output
                and f"test {TEST} ... ok" in output
                and "test result: ok. 1 passed; 0 failed; 0 ignored;" in output
                and (root / "done").is_file(), "离屏精确测试未通过")
        print("JMX 离屏测试 1/1 通过，401、Ready、采集失败与恢复已核对", flush=True)
    except Exception as error:
        stop_process(process)
        save_diagnostics(lab, report, error)
        raise
    finally:
        stop_process(process)
        raw = root / "rust-test.raw"
        if raw.is_file():
            write_private(report / "rust-test.txt", redact(raw.read_text(encoding="utf8", errors="replace")))
            raw.unlink()
        # 只清理能核对本轮身份的资源。身份异常时保留目录供检查。
        lab.verify()
        if (root / "compose.json").is_file():
            lab.compose("down", "--volumes")
        require(not any(lab.resources(kind) for kind in ("container", "network", "volume")),
                "专属资源清理不完整")
        allowed = {"compose.json", "exporter.yaml", "ready-stop", "stopped", "failed", "recovered", "done"}
        require(set(os.listdir(root)) <= allowed, "私有目录含未知文件")
        for path in root.iterdir():
            info = path.lstat()
            require(stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid(), "私有文件身份异常")
            path.unlink()
        root.rmdir()
        write_private(report / "cleanup.txt", f"专属资源及私有目录已清理，总耗时 {time.monotonic() - started:.3f}s\n")
        print(f"专属资源及私有目录已清理。诊断目录 {report}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=absolute, default=SOURCE)
    parser.add_argument("--target-dir", type=absolute, required=True)
    execute(parser.parse_args())


if __name__ == "__main__":
    main()
