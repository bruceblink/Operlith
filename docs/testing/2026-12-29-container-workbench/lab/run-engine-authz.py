"""在私有 Lima Engine 内验证真实 Docker 详情授权变化。"""

import argparse
import http.client
import json
import os
from pathlib import Path
import platform
import re
import runpy
import secrets
import signal
import socket
import subprocess
import sys
import tempfile

LAB = Path(__file__).resolve().parent
common = runpy.run_path(str(LAB / "run-stats-restart.py"))
entry = runpy.run_path(str(LAB / "run-distinct-engines.py"))
daemon = runpy.run_path(str(LAB / "daemon_control.py"))
require, run, write_private = common["require"], common["run"], common["write_private"]
TEST = "view::event_recovery_live_tests::engine_authz_tests::real_engine_permission_change_clears_selected_detail"
HELPER = "/run/operlith-engine-authz/set-detail-policy"


class Guest:
    def __init__(self, engine, env):
        self.executable, self.home = daemon["lima_command"](engine)
        self.env = dict(env, LIMA_HOME=str(self.home))
        self.token = secrets.token_hex(16)
        self.source = (LAB / "engine_authz_guest.py").read_text(encoding="utf8")
        self.plugin = (LAB / "engine_authz_plugin.py").read_text(encoding="utf8")

    def call(self, operation, identifier=""):
        # 仅通过标准输入传递固定脚本和经核验的值。
        script = (f"operation = {operation!r}\ntoken = {self.token!r}\n"
                  f"container_id = {identifier!r}\nplugin_source = {self.plugin!r}\n" + self.source)
        result = subprocess.run([str(self.executable), "--tty=false", "shell", "--workdir", "/",
                                 "engine-b", "sudo", "-n", "python3", "-"],
                                env=self.env, input=script, capture_output=True, text=True, timeout=300)
        require(result.returncode == 0, f"私有 Lima 授权实验操作失败：{operation}\n{result.stderr[-2000:]}")
        return result.stdout.strip()

    def state(self):
        return json.loads(self.call("state"))

    def policy(self, action, identifier):
        require(action in ("deny", "allow") and re.fullmatch(r"[a-f0-9]{64}", identifier), "策略参数无效")
        result = subprocess.run([str(self.executable), "--tty=false", "shell", "--workdir", "/",
                                 "engine-b", "sudo", "-n", HELPER, action, identifier],
                                env=self.env, capture_output=True, text=True, timeout=30)
        require(result.returncode == 0, "来宾策略操作失败")

    def identity(self):
        result = subprocess.run([str(self.executable), "--tty=false", "shell", "--workdir", "/",
                                 "engine-b", "sudo", "-n", "docker", "--host=unix:///run/docker.sock",
                                 "info", "--format={{.ID}}"], env=self.env, capture_output=True,
                                text=True, timeout=30)
        require(result.returncode == 0 and result.stdout.strip(), "来宾 Engine 身份读取失败")
        return result.stdout.strip()

    def invocation(self):
        result = subprocess.run([str(self.executable), "--tty=false", "shell", "--workdir", "/",
                                 "engine-b", "sudo", "-n", "systemctl", "show", "docker.service",
                                 "--property=InvocationID", "--value"], env=self.env, capture_output=True,
                                text=True, timeout=30)
        require(result.returncode == 0 and re.fullmatch(r"[a-f0-9]{32}", result.stdout.strip()),
                "来宾 Docker 服务身份读取失败")
        return result.stdout.strip()


def detail_status(engine, identifier):
    with socket.socket(socket.AF_UNIX, socket.SOCK_STREAM) as connection:
        connection.settimeout(8)
        connection.connect(str(engine))
        request = f"GET /containers/{identifier}/json HTTP/1.0\r\nHost: localhost\r\n\r\n"
        connection.sendall(request.encode("ascii"))
        response = http.client.HTTPResponse(connection)
        response.begin()
        response.read()
        return response.status


def terminate(child):
    if child and child.poll() is None:
        os.killpg(child.pid, signal.SIGTERM)
        try:
            child.wait(timeout=10)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait(timeout=5)


def cleanup(guest, fixture, engine_id):
    errors = []
    state = None
    try:
        state = guest.state()
        if state["bound"] and fixture.id:
            guest.policy("allow", fixture.id)
    except Exception as error:
        errors.append(str(error))
    try:
        require(fixture.info()["id"] == engine_id, "清理前 Engine 身份变化")
        require(fixture.info()["containers"] in (0, 1), "私有 Engine 出现其他容器")
        fixture.cleanup()
        require(fixture.info()["containers"] == 0, "私有 Engine 容器未清零")
    except Exception as error:
        errors.append(str(error))
    try:
        if state is None:
            state = guest.state()
        if state["installed"]:
            guest.call("restore")
        require(guest.identity() == engine_id, "来宾 Engine 恢复核验失败")
    except Exception as error:
        errors.append(str(error))
    if fixture.id:
        try:
            require(fixture.info()["id"] == engine_id, "恢复后 Engine 身份变化")
            fixture.cleanup()
            require(fixture.info()["containers"] == 0, "恢复后专属容器未清零")
        except Exception as error:
            errors.append(str(error))
    if errors:
        raise RuntimeError("授权实验清理未全部完成：" + " | ".join(errors))


def execute(source, target, engine):
    require(platform.system() == "Darwin" and platform.machine() == "arm64", "需要 macOS ARM64")
    env = {"PATH": os.environ["PATH"], "HOME": os.environ["HOME"], "LC_ALL": "C",
           "CARGO_NET_OFFLINE": "true", "CARGO_BUILD_JOBS": "3", "CARGO_TARGET_DIR": str(target)}
    version = run(["rustup", "run", "stable", "rustc", "-Vv"], env)
    require("host: aarch64-apple-darwin" in version and re.search(r"(?m)^release: \d+\.\d+\.\d+$", version),
            "需要原生 Rust stable")
    print(version, flush=True)
    fixture = common["Fixture"](source, env, engine)
    guest = Guest(engine, env)
    info = fixture.info()
    image = fixture.docker("image", "inspect", "alpine:3.20", "--format",
                           "{{.Id}}|{{.Os}}|{{.Architecture}}").split("|")
    require(info["containers"] == 0 and fixture.verify() is None and guest.identity() == info["id"]
            and image == [common["IMAGE"], "linux", "arm64"], "需要空闲且身份匹配的私有 Engine")
    cargo = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-tool-container", "--lib", TEST]
    listing = run([*cargo, "--", "--ignored", "--exact", "--list"], env, cwd=source, timeout=1800)
    require(listing.splitlines().count(TEST + ": test") == 1, "精确测试不存在或不唯一")
    reports = source / "target" / "engine-authz-evidence"
    reports.mkdir(parents=True, exist_ok=True)
    report = Path(tempfile.mkdtemp(prefix="run-", dir=reports))
    install_attempted = False
    child = None
    evidence = {}
    try:
        # 首次安装需要重启隔离服务。此时 Engine 必须无容器。
        install_attempted = True
        guest.call("install")
        require(guest.identity() == fixture.info()["id"] == info["id"], "安装后 Engine 身份变化")
        invocation = guest.invocation()
        fixture.compose("up", "-d", "--wait", "--pull", "never", "--no-build")
        fixture.id = fixture.verify(True)
        fixture.docker("container", "exec", fixture.id, "test", "-f", "/tmp/operlith-stream-ready")
        guest.call("bind", fixture.id)
        statuses = [detail_status(engine, fixture.id)]
        guest.policy("deny", fixture.id)
        statuses.append(detail_status(engine, fixture.id))
        guest.policy("allow", fixture.id)
        statuses.append(detail_status(engine, fixture.id))
        require(statuses == [200, 403, 200], "真实 Engine 未按策略允许、拒绝并恢复详情")
        test_env = dict(env, DOCKER_HOST="unix://" + str(engine),
                        OPERLITH_TEST_SECOND_DOCKER_SOCKET=str(engine),
                        OPERLITH_TEST_SECOND_STREAM_ID=fixture.id)
        with (report / "test.log").open("x", encoding="utf8") as output:
            os.chmod(report / "test.log", 0o600)
            child = subprocess.Popen([*cargo, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"],
                                     cwd=source, env=test_env, stdout=output, stderr=subprocess.STDOUT,
                                     start_new_session=True)
            child.wait(timeout=240)
        output = (report / "test.log").read_text(encoding="utf8")
        guest.policy("allow", fixture.id)
        counts = json.loads(guest.call("counts"))
        require(counts["allowed"] >= 2 and counts["denied"] >= 2, "授权插件未记录真实允许与拒绝")
        require(guest.invocation() == invocation and guest.identity() == fixture.info()["id"] == info["id"]
                and fixture.verify(True) == fixture.id, "测试期间服务或目标身份变化")
        evidence = {"detail_http_statuses": statuses, "plugin_counts": counts,
                    "service_invocation_unchanged": True, "engine_unchanged": True,
                    "container_unchanged": True}
        require(child.returncode == 0 and "running 1 test" in output
                and sum(line.startswith(f"test {TEST} ...") for line in output.splitlines()) == 1
                and "test result: ok. 1 passed; 0 failed; 0 ignored;" in output, "精确授权测试失败")
        print("真实 Engine 授权测试 1/1 通过", flush=True)
    finally:
        original_error = sys.exc_info()[0] is not None
        terminate(child)
        if install_attempted:
            try:
                cleanup(guest, fixture, info["id"])
            except Exception as error:
                if not original_error:
                    raise
                print(str(error), file=sys.stderr)
            else:
                write_private(report / "authz.json", json.dumps(evidence, sort_keys=True) + "\n")
                write_private(report / "cleanup.txt", "专属容器已清理，来宾 Docker 配置已恢复\n")
                print(f"专属资源已清理，诊断目录 {report}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=common["COMMON"]["absolute"], default=common["SOURCE"])
    parser.add_argument("--target-dir", type=common["COMMON"]["absolute"], required=True)
    parser.add_argument("--second-socket", type=entry["second_socket"], required=True)
    args = parser.parse_args()
    execute(args.source_root, args.target_dir, args.second_socket)


if __name__ == "__main__":
    def interrupted(_signum, _frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupted)
    main()
