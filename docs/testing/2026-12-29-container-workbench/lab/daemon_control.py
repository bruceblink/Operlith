"""控制本轮私有 Lima VM 内的 Docker 服务，供专属离屏测试使用。"""

import hashlib
import json
import os
from pathlib import Path
import secrets
import socket
import stat
import subprocess
import threading
import time


def require(condition, message):
    if not condition:
        raise RuntimeError(message)


def lima_command(engine):
    root = engine.parents[3]
    executable = root / "tool/bin/limactl"
    info = executable.lstat()
    require(executable.resolve(strict=True) == executable and stat.S_ISREG(info.st_mode)
            and info.st_uid == os.getuid() and info.st_mode & 0o022 == 0
            and os.access(executable, os.X_OK), "私有 Lima 程序身份无效")
    return executable, root / "lima"


def private_read(path):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid()
            and stat.S_IMODE(info.st_mode) == 0o600 and info.st_size <= 4096,
            "控制文件身份无效")
    return path.read_text(encoding="utf8")


def replace_private(path, text):
    temporary = path.with_name("." + path.name + "." + secrets.token_hex(8))
    fd = os.open(temporary, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    try:
        with os.fdopen(fd, "w", encoding="utf8") as output:
            output.write(text)
        os.replace(temporary, path)
    finally:
        if temporary.exists():
            temporary.unlink()


def ping(engine):
    try:
        with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
            connection.settimeout(1)
            connection.connect(str(engine))
            connection.sendall(b"GET /_ping HTTP/1.0\r\nHost: localhost\r\n\r\n")
            response = connection.recv(1024)
            return response.startswith(b"HTTP/") and b" 200 " in response.split(b"\r\n", 1)[0]
    except OSError:
        return False


class DaemonControl:
    def __init__(self, fixture, env):
        self.fixture, self.env = fixture, env
        self.executable, self.lima_home = lima_command(fixture.engine)
        self.root = Path("/private/tmp") / ("ol08ctl." + secrets.token_hex(8))
        self.thread = None
        self.done = threading.Event()
        self.needs_start = False
        self.phase = "ready"
        self.failure = None
        self.initial = None
        self.container_started = None
        self.evidence = {}

    def guest(self, *args):
        env = dict(self.env, LIMA_HOME=str(self.lima_home))
        result = subprocess.run([str(self.executable), "--tty=false", "shell", "--workdir", "/", "engine-b", *args],
                                env=env, capture_output=True, text=True, timeout=20)
        require(result.returncode == 0, "私有 Lima 命令失败")
        return result.stdout.strip()

    def snapshot(self):
        output = self.guest("sudo", "-n", "systemctl", "show", "docker.service",
                            "--property=ActiveState,MainPID,InvocationID")
        fields = dict(line.split("=", 1) for line in output.splitlines() if "=" in line)
        require(set(fields) == {"ActiveState", "MainPID", "InvocationID"}
                and fields["MainPID"].isdigit(), "服务状态无效")
        socket_state = self.guest("systemctl", "show", "docker.socket", "--property=ActiveState", "--value")
        boot = self.guest("cat", "/proc/sys/kernel/random/boot_id")
        require(socket_state in ("active", "inactive") and len(boot) == 36, "服务或启动标识无效")
        return {"state": fields["ActiveState"], "main_pid": int(fields["MainPID"]),
                "invocation_id": fields["InvocationID"], "socket_state": socket_state, "boot": boot}

    def status(self, phase, snapshot, unavailable):
        self.phase = phase
        replace_private(self.root / "status.json", json.dumps({
            "phase": phase, "socket_unavailable": unavailable,
            "engine_id_sha256": self.evidence["engine_id_sha256"],
            "main_pid": snapshot["main_pid"], "invocation_id": snapshot["invocation_id"],
        }, sort_keys=True) + "\n")

    def started_at(self):
        require(self.fixture.verify(True) == self.fixture.id, "专属容器身份变化")
        return self.fixture.docker("container", "inspect", "--format", "{{.State.StartedAt}}", self.fixture.id)

    def start(self):
        info = self.fixture.info()
        require(info["containers"] == 1 and self.fixture.docker("info", "--format", "{{.LiveRestoreEnabled}}") == "false",
                "需要独占且未启用 live-restore 的 Engine")
        require(self.guest("sudo", "-n", "docker", "--host=unix:///run/docker.sock", "info", "--format={{.ID}}")
                == info["id"], "私有 Lima 与 socket 的 Engine 不匹配")
        self.initial = self.snapshot()
        require(self.initial["state"] == self.initial["socket_state"] == "active"
                and self.initial["main_pid"] > 0 and self.initial["invocation_id"] and ping(self.fixture.engine),
                "Docker 服务未就绪")
        self.container_started = self.started_at()
        self.evidence = {"engine_id_sha256": hashlib.sha256(info["id"].encode()).hexdigest(),
                         "initial_service": "active", "initial_main_pid": self.initial["main_pid"],
                         "initial_invocation_id": self.initial["invocation_id"]}
        self.root.mkdir(mode=0o700)
        replace_private(self.root / "request", "idle\n")
        self.status("ready", self.initial, False)
        self.thread = threading.Thread(target=self.monitor, daemon=True)
        self.thread.start()

    def stop_daemon(self):
        require(self.fixture.verify(True) == self.fixture.id and self.fixture.info()["containers"] == 1,
                "停止前专属资源变化")
        self.status("stopping", self.initial, False)
        self.needs_start = True
        self.guest("sudo", "-n", "systemctl", "stop", "docker.service", "docker.socket")
        stopped = self.snapshot()
        require(stopped["state"] == stopped["socket_state"] == "inactive" and stopped["main_pid"] == 0
                and stopped["boot"] == self.initial["boot"] and not ping(self.fixture.engine),
                "Docker 服务未停止或 socket 仍响应")
        self.evidence.update(stopped_service="inactive", socket_unavailable=True)
        self.status("stopped", stopped, True)

    def start_daemon(self):
        self.status("starting", self.initial, True)
        self.guest("sudo", "-n", "systemctl", "start", "docker.socket", "docker.service")
        deadline = time.monotonic() + 30
        while not ping(self.fixture.engine) and time.monotonic() < deadline:
            time.sleep(0.1)
        require(ping(self.fixture.engine), "Docker socket 未恢复")
        current = self.snapshot()
        require(current["state"] == current["socket_state"] == "active" and current["main_pid"] > 0
                and current["invocation_id"] != self.initial["invocation_id"]
                and current["boot"] == self.initial["boot"], "Docker 服务恢复身份异常")
        info = self.fixture.info()
        require(hashlib.sha256(info["id"].encode()).hexdigest() == self.evidence["engine_id_sha256"]
                and info["containers"] == 1, "恢复后的 Engine 身份或容器数变化")
        deadline = time.monotonic() + 15
        while time.monotonic() < deadline:
            try:
                started = self.started_at()
                if started != self.container_started:
                    break
            except RuntimeError:
                pass
            time.sleep(0.1)
        else:
            raise RuntimeError("专属容器未自动恢复")
        self.needs_start = False
        self.evidence.update(restored_service="active", restored_main_pid=current["main_pid"],
                             restored_invocation_id=current["invocation_id"], boot_unchanged=True,
                             engine_unchanged=True, container_started_before=self.container_started,
                             container_started_after=started)
        self.status("started", current, False)

    def monitor(self):
        try:
            while not self.done.wait(0.05):
                request = private_read(self.root / "request")
                if request == "idle\n" and self.phase == "ready":
                    continue
                if request == "stop\n" and self.phase == "ready":
                    self.stop_daemon()
                elif request == "stop\n" and self.phase == "stopped":
                    continue
                elif request == "start\n" and self.phase == "stopped":
                    self.start_daemon()
                elif request == "start\n" and self.phase == "started":
                    continue
                else:
                    raise RuntimeError("控制请求顺序或内容无效")
        except Exception as error:
            self.failure = str(error)
            self.status("failed", self.initial, self.needs_start)

    def close(self, report):
        if self.thread:
            self.done.set()
            self.thread.join(timeout=90)
            require(not self.thread.is_alive(), "控制线程未退出")
        if self.needs_start:
            self.guest("sudo", "-n", "systemctl", "start", "docker.socket", "docker.service")
            deadline = time.monotonic() + 30
            while not ping(self.fixture.engine) and time.monotonic() < deadline:
                time.sleep(0.1)
            require(ping(self.fixture.engine), "无法恢复私有 Docker 服务")
        if self.root.exists():
            replace_private(report / "daemon.json", json.dumps(self.evidence, sort_keys=True) + "\n")
            for path in self.root.iterdir():
                require(path.name in ("request", "status.json"), "控制目录含未知文件")
                private_read(path)
                path.unlink()
            self.root.rmdir()
