"""使用专属无网容器和只读代理复验 GPUI 双容器指标换选。"""

import argparse
import json
import os
from pathlib import Path
import platform
import re
import secrets
import signal
import stat
import subprocess
import tempfile
import time

IMAGE = "alpine:3.20"
IMAGE_ID = "sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc"
TEST = "view::stats_live_tests::switch_tests::real_switch_cancels_old_stats_and_keeps_new_selection"
CONTEXT = "desktop-linux"
SOURCE = Path(__file__).resolve().parents[4]


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def absolute(value):
    path = Path(value)
    require(path.is_absolute() and path.resolve() == path, "需要规范绝对路径")
    return path


def write_private(path, text):
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, "w", encoding="utf8") as file:
        file.write(text)


def run(args, env, *, cwd=None, timeout=60):
    result = subprocess.run(args, env=env, cwd=cwd, capture_output=True, text=True, timeout=timeout)
    require(result.returncode == 0, f"命令退出码 {result.returncode}：{result.stderr[-2000:]}")
    return result.stdout.strip()


def wait_for(predicate, message, process=None, timeout=20):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        require(process is None or process.poll() is None, "代理提前退出")
        if predicate():
            return
        time.sleep(0.05)
    raise RuntimeError(message)


class Lab:
    def __init__(self, root, token, env):
        self.root, self.token, self.env = root, token, env
        self.project = "operlith-stats-switch-" + token
        self.socket = Path(env["HOME"]) / ".docker/run/docker.sock"
        self.ids = None

    def docker(self, *args):
        return run(["docker", "--host", "unix://" + str(self.socket), *args], self.env)

    def compose(self, *args):
        return self.docker("compose", "--env-file", "/dev/null", "-p", self.project,
                           "-f", str(self.root / "compose.json"), *args)

    def resources(self, kind):
        flags = ("-aq", "--no-trunc") if kind == "container" else ("-q",)
        return self.docker(kind, "ls", *flags, "--filter", "label=com.docker.compose.project=" + self.project).split()

    def verify(self, complete=False):
        containers, networks, volumes = (self.resources(k) for k in ("container", "network", "volume"))
        require(not networks and not volumes and len(containers) <= 2, "发现非预期资源")
        found = {}
        for identifier in containers:
            require(re.fullmatch(r"[0-9a-f]{64}", identifier), "容器 ID 无效")
            item, = json.loads(self.docker("container", "inspect", identifier))
            labels, host = item["Config"]["Labels"], item["HostConfig"]
            service = labels.get("com.docker.compose.service")
            require(service in ("a", "b") and service not in found and item["Id"] == identifier
                    and item["Name"] == f"/{self.project}-{service}-1" and item["Image"] == IMAGE_ID
                    and labels.get("operlith.stats-switch") == self.token
                    and labels.get("com.docker.compose.project") == self.project
                    and host["NetworkMode"] == "none" and not host.get("PortBindings")
                    and not host.get("Privileged") and not host.get("PublishAllPorts")
                    and not item["Mounts"] and not item["State"]["Paused"]
                    and (not complete or item["State"]["Running"]),
                    "专属容器身份不匹配")
            found[service] = identifier
        if complete:
            require(set(found) == {"a", "b"}, "专属容器不完整")
        if self.ids is not None:
            require(found == self.ids, "容器身份变化")
        return found

    def prepare(self):
        require(not any(self.resources(k) for k in ("container", "network", "volume")), "项目已存在")
        services = {}
        for name in ("a", "b"):
            services[name] = {"image": IMAGE, "pull_policy": "never", "restart": "unless-stopped",
                              "network_mode": "none", "labels": {"operlith.stats-switch": self.token},
                              "command": ["sleep", "86400"]}
        write_private(self.root / "compose.json", json.dumps({"services": services}))

    def cleanup(self):
        found = self.verify(self.ids is not None)
        if found:
            self.compose("down", "--volumes")
        require(not any(self.resources(k) for k in ("container", "network", "volume")), "资源清理不完整")
        allowed = {"compose.json", "stats.json", "release", "engine.sock", "proxy.log", "test.log"}
        require(set(p.name for p in self.root.iterdir()) <= allowed, "私有目录含未知文件")
        for path in self.root.iterdir():
            info = path.lstat()
            require(info.st_uid == os.getuid() and stat.S_ISREG(info.st_mode), "私有文件身份异常")
            path.unlink()
        self.root.rmdir()


def preflight(env):
    require(platform.system() == "Darwin" and platform.machine() == "arm64", "需要 macOS ARM64")
    endpoint = run(["docker", "context", "inspect", CONTEXT, "--format", "{{.Endpoints.docker.Host}}"], env)
    require(endpoint == "unix://" + str(Path(env["HOME"]) / ".docker/run/docker.sock"), "需要本机 Docker Desktop")
    image, = json.loads(run(["docker", "--host", endpoint, "image", "inspect", IMAGE], env))
    require(image["Id"] == IMAGE_ID and image["Os"] == "linux" and image["Architecture"] == "arm64", "缓存镜像不匹配")
    version = run(["rustup", "run", "stable", "rustc", "-Vv"], env)
    require("host: aarch64-apple-darwin" in version and re.search(r"(?m)^release: \d+\.\d+\.\d+$", version),
            "需要原生 ARM64 Rust stable")


def stop(process):
    if process and process.poll() is None:
        process.send_signal(signal.SIGTERM)
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait()


def execute(source, target):
    env = {"PATH": os.environ["PATH"], "HOME": os.environ["HOME"], "LC_ALL": "C",
           "CARGO_NET_OFFLINE": "true", "CARGO_BUILD_JOBS": "3", "CARGO_TARGET_DIR": str(target)}
    preflight(env)
    cargo = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-tool-container", "--lib", TEST]
    listing = run([*cargo, "--", "--ignored", "--exact", "--list"], env, cwd=source, timeout=1800)
    require(listing.splitlines().count(TEST + ": test") == 1, "精确测试不存在或不唯一")
    token = secrets.token_hex(8)
    root = Path("/private/tmp") / ("operlith-stats-switch." + token)
    reports = source / "target" / "stats-switch-evidence"
    reports.mkdir(parents=True, exist_ok=True)
    report = Path(tempfile.mkdtemp(prefix="stats-switch-run-", dir=reports))
    root.mkdir(mode=0o700)
    lab = Lab(root, token, env)
    proxy = child = None
    try:
        lab.prepare()
        lab.compose("up", "-d", "--wait", "--pull", "never", "--no-build")
        lab.ids = lab.verify(True)
        proxy_env = dict(env, PYTHONPATH=str(source / "docs/testing/2026-12-29-container-workbench/lab"))
        with (root / "proxy.log").open("x", encoding="utf8") as output:
            proxy = subprocess.Popen(["python3", "-B", str(Path(__file__).with_name("stats_switch_proxy.py")),
                                      str(root), lab.project, token, lab.ids["a"], lab.ids["b"]],
                                     env=proxy_env, stdout=output, stderr=subprocess.STDOUT)
        wait_for(lambda: (root / "engine.sock").exists() and (root / "stats.json").exists(), "代理启动超时", proxy)
        test_env = dict(env, DOCKER_HOST="unix://" + str(root / "engine.sock"),
                        OPERLITH_TEST_STATS_SWITCH_A=lab.ids["a"], OPERLITH_TEST_STATS_SWITCH_B=lab.ids["b"])
        with (root / "test.log").open("x", encoding="utf8") as output:
            child = subprocess.Popen([*cargo, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"],
                                     env=test_env, cwd=source, stdout=output, stderr=subprocess.STDOUT,
                                     start_new_session=True)
        child.wait(timeout=120)
        output = (root / "test.log").read_text(encoding="utf8")
        require(child.returncode == 0 and "running 1 test" in output
                and sum(line.startswith(f"test {TEST} ...") for line in output.splitlines()) == 1
                and "test result: ok. 1 passed; 0 failed; 0 ignored;" in output, "精确测试失败")
        counts = json.loads((root / "stats.json").read_text(encoding="utf8"))
        expected = dict(a_requests=2, a_cancelled=1, a_sent=0, b_requests=2, held=1,
                        active=0, events=0, expired=0, rejected=0)
        require(counts == expected, "代理计数不符合预期")
        print("双容器真实测试 1/1 通过", flush=True)
    finally:
        if child and child.poll() is None:
            os.killpg(child.pid, signal.SIGTERM)
            child.wait(timeout=10)
        stop(proxy)
        for name in ("test.log", "proxy.log", "stats.json"):
            if (root / name).is_file():
                write_private(report / name, (root / name).read_text(encoding="utf8", errors="replace"))
        lab.cleanup()
        write_private(report / "cleanup.txt", "专属容器和私有目录已清理\n")
        print(f"专属资源已清理，诊断目录 {report}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=absolute, default=SOURCE)
    parser.add_argument("--target-dir", type=absolute, required=True)
    args = parser.parse_args()
    execute(args.source_root, args.target_dir)
