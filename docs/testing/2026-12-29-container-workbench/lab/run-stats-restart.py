"""在专属 C0 容器上验证重启后的指标失效。"""

import argparse
import json
import os
from pathlib import Path
import re
import runpy
import secrets
import signal
import stat
import subprocess
import tempfile

LAB = Path(__file__).resolve().parent
SOURCE = LAB.parents[3]
COMMON = runpy.run_path(str(LAB / "run-stats-switch.py"))
require, run = COMMON["require"], COMMON["run"]
write_private, wait_for, stop = COMMON["write_private"], COMMON["wait_for"], COMMON["stop"]
PROJECT = "operlith-c0-stream-5372d56d"
NAME = "/" + PROJECT + "-stream-1"
IMAGE = COMMON["IMAGE_ID"]
TEST = "view::stats_live_tests::restart_tests::real_restart_invalidates_previous_process_stats"


class Fixture:
    def __init__(self, source, env):
        self.env = env
        self.engine = Path(env["HOME"]) / ".docker/run/docker.sock"
        self.compose_file = source / "docs/testing/2026-12-29-container-c0/lab/stream.yaml"
        self.id = None

    def docker(self, *args):
        return run(["docker", "--host", "unix://" + str(self.engine), *args], self.env)

    def compose(self, *args):
        return self.docker("compose", "--env-file", "/dev/null", "-p", PROJECT,
                           "-f", str(self.compose_file), *args)

    def verify(self, complete=False, allow_paused=False):
        label = "label=com.docker.compose.project=" + PROJECT
        containers = self.docker("container", "ls", "-aq", "--no-trunc", "--filter", label).split()
        networks = self.docker("network", "ls", "-q", "--filter", label).split()
        volumes = self.docker("volume", "ls", "-q", "--filter", label).split()
        require(not networks and not volumes and len(containers) <= 1, "发现非预期资源")
        if not containers:
            require(not complete and self.id is None, "专属容器缺失")
            return None
        identifier, = containers
        require(re.fullmatch(r"[a-f0-9]{64}", identifier), "容器 ID 无效")
        item, = json.loads(self.docker("container", "inspect", identifier))
        labels, host = item["Config"]["Labels"], item["HostConfig"]
        require(item["Id"] == identifier and item["Name"] == NAME and item["Image"] == IMAGE
                and labels.get("com.docker.compose.project") == PROJECT
                and labels.get("com.docker.compose.service") == "stream"
                and labels.get("operlith.c0.fixture") == "stream-5372d56d"
                and host["NetworkMode"] == "none" and not host.get("PortBindings")
                and not host.get("Privileged") and not host.get("PublishAllPorts")
                and not item["Mounts"] and (allow_paused or not item["State"]["Paused"])
                and (not complete or item["State"]["Running"])
                and (self.id is None or self.id == identifier), "专属容器身份不匹配")
        return identifier

    def cleanup(self):
        identifier = self.verify(allow_paused=True)
        if identifier:
            paused = self.docker("container", "inspect", "--format", "{{.State.Paused}}", identifier)
            if paused == "true":
                self.docker("container", "unpause", identifier)
            require(self.verify() == identifier, "清理前容器身份变化")
            self.compose("down")
            self.id = None
        require(self.verify() is None, "专属资源未清理")


def execute(source, target, *, test_name=TEST, proxy_script="event_proxy.py",
            evidence="stats-restart-evidence", replay=False):
    env = {"PATH": os.environ["PATH"], "HOME": os.environ["HOME"], "LC_ALL": "C",
           "CARGO_NET_OFFLINE": "true", "CARGO_BUILD_JOBS": "3", "CARGO_TARGET_DIR": str(target)}
    COMMON["preflight"](env)
    print(run(["rustup", "run", "stable", "rustc", "-Vv"], env), flush=True)
    fixture = Fixture(source, env)
    require(fixture.compose("config", "--quiet") == "" and fixture.verify() is None, "C0 项目已存在")
    cargo = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-tool-container",
             "--lib", test_name]
    listing = run([*cargo, "--", "--ignored", "--exact", "--list"], env, cwd=source, timeout=1800)
    require(listing.splitlines().count(test_name + ": test") == 1, "精确测试不存在或不唯一")
    token = secrets.token_hex(8)
    root = Path("/private/tmp") / ("operlith-c2-events." + token)
    reports = source / "target" / evidence
    reports.mkdir(parents=True, exist_ok=True)
    report = Path(tempfile.mkdtemp(prefix="run-", dir=reports))
    root.mkdir(mode=0o700)
    if replay:
        write_private(root / "replay", "idle\n")
    proxy = child = None
    try:
        fixture.compose("up", "-d", "--wait", "--pull", "never", "--no-build")
        fixture.id = fixture.verify(True)
        fixture.docker("container", "exec", fixture.id, "test", "-f", "/tmp/operlith-stream-ready")
        proxy_env = dict(env, PYTHONPATH=str(LAB))
        with (root / "proxy.log").open("x", encoding="utf8") as output:
            proxy = subprocess.Popen(["python3", "-B", str(LAB / proxy_script), str(root), fixture.id],
                                     env=proxy_env, stdout=output, stderr=subprocess.STDOUT)
        wait_for(lambda: (root / "engine.sock").exists() and (root / "stats.json").exists(),
                 "代理启动超时", proxy)
        test_env = dict(env, DOCKER_HOST="unix://" + str(root / "engine.sock"),
                        OPERLITH_TEST_STREAM_ID=fixture.id)
        with (root / "test.log").open("x", encoding="utf8") as output:
            child = subprocess.Popen([*cargo, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"],
                                     cwd=source, env=test_env, stdout=output, stderr=subprocess.STDOUT,
                                     start_new_session=True)
        child.wait(timeout=120)
        output = (root / "test.log").read_text(encoding="utf8")
        require(child.returncode == 0 and "running 1 test" in output
                and sum(line.startswith(f"test {test_name} ...") for line in output.splitlines()) == 1
                and "test result: ok. 1 passed; 0 failed; 0 ignored;" in output, "精确测试失败")
        if replay:
            counts = json.loads((root / "stats.json").read_text(encoding="utf8"))
            require(counts["replayed"] == 20000 and counts["replay_done"] == 1
                    and counts["replay_failed"] == 0 and counts["captured_unpause"] == 1
                    and counts["replay_captured"] == 2 and counts["event_active"] == 0,
                    "重放计数或活动流异常")
        print("专属事件重放测试 1/1 通过" if replay else "专属重启测试 1/1 通过", flush=True)
    finally:
        try:
            if child and child.poll() is None:
                os.killpg(child.pid, signal.SIGTERM)
                try:
                    child.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    os.killpg(child.pid, signal.SIGKILL)
                    child.wait(timeout=5)
        finally:
            stop(proxy)
        for name in ("test.log", "proxy.log", "stats.json"):
            if (root / name).is_file():
                write_private(report / name, (root / name).read_text(encoding="utf8", errors="replace"))
        fixture.cleanup()
        require(set(p.name for p in root.iterdir()) <= {"mode", "stats.json", "test.log", "proxy.log", "replay"},
                "私有目录含未知文件")
        for path in root.iterdir():
            info = path.lstat()
            require(info.st_uid == os.getuid() and stat.S_ISREG(info.st_mode), "私有文件身份异常")
            path.unlink()
        root.rmdir()
        write_private(report / "cleanup.txt", "专属 C0 容器与私有目录已清理\n")
        print(f"专属资源已清理，诊断目录 {report}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=COMMON["absolute"], default=SOURCE)
    parser.add_argument("--target-dir", type=COMMON["absolute"], required=True)
    args = parser.parse_args()
    execute(args.source_root, args.target_dir)
