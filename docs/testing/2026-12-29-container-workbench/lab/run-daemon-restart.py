"""在私有 Lima Engine 内停启 Docker，验证专属容器的离屏恢复。"""

import argparse
import json
import os
from pathlib import Path
import platform
import re
import runpy
import signal
import subprocess
import tempfile
import time

LAB = Path(__file__).resolve().parent
common = runpy.run_path(str(LAB / "run-stats-restart.py"))
entry = runpy.run_path(str(LAB / "run-distinct-engines.py"))
control = runpy.run_path(str(LAB / "daemon_control.py"))["DaemonControl"]
require, run, write_private = common["require"], common["run"], common["write_private"]
TEST = "view::event_recovery_live_tests::daemon_restart_tests::real_daemon_restart_recovers_selected_detail"


def terminate(child):
    if child and child.poll() is None:
        os.killpg(child.pid, signal.SIGTERM)
        try:
            child.wait(timeout=10)
        except subprocess.TimeoutExpired:
            os.killpg(child.pid, signal.SIGKILL)
            child.wait(timeout=5)


def execute(source, target, engine, test_name):
    require(platform.system() == "Darwin" and platform.machine() == "arm64", "需要 macOS ARM64")
    env = {"PATH": os.environ["PATH"], "HOME": os.environ["HOME"], "LC_ALL": "C",
           "CARGO_NET_OFFLINE": "true", "CARGO_BUILD_JOBS": "3", "CARGO_TARGET_DIR": str(target)}
    version = run(["rustup", "run", "stable", "rustc", "-Vv"], env)
    require("host: aarch64-apple-darwin" in version and re.search(r"(?m)^release: \d+\.\d+\.\d+$", version),
            "需要原生 Rust stable")
    print(version, flush=True)
    fixture = common["Fixture"](source, env, engine)
    info = fixture.info()
    image = fixture.docker("image", "inspect", "alpine:3.20", "--format",
                           "{{.Id}}|{{.Os}}|{{.Architecture}}").split("|")
    require(info["containers"] == 0 and image == [common["IMAGE"], "linux", "arm64"]
            and fixture.verify() is None and fixture.docker("info", "--format", "{{.LiveRestoreEnabled}}") == "false",
            "需要空闲的私有 Engine、固定镜像及禁用 live-restore")
    cargo = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-tool-container", "--lib", test_name]
    listing = run([*cargo, "--", "--ignored", "--exact", "--list"], env, cwd=source, timeout=1800)
    require(listing.splitlines().count(test_name + ": test") == 1, "精确测试不存在或不唯一")
    reports = source / "target" / "daemon-restart-evidence"
    reports.mkdir(parents=True, exist_ok=True)
    report = Path(tempfile.mkdtemp(prefix="run-", dir=reports))
    controller = control(fixture, env)
    child = None
    try:
        fixture.compose("up", "-d", "--wait", "--pull", "never", "--no-build")
        fixture.id = fixture.verify(True)
        fixture.docker("container", "exec", fixture.id, "test", "-f", "/tmp/operlith-stream-ready")
        # Docker 需先观察到容器连续运行，重启策略才会生效。
        time.sleep(11)
        require(fixture.verify(True) == fixture.id, "等待期间容器身份变化")
        controller.start()
        test_env = dict(env, DOCKER_HOST="unix://" + str(engine),
                        OPERLITH_TEST_SECOND_DOCKER_SOCKET=str(engine),
                        OPERLITH_TEST_SECOND_STREAM_ID=fixture.id,
                        OPERLITH_TEST_DAEMON_CONTROL_DIR=str(controller.root))
        with (report / "test.log").open("x", encoding="utf8") as output:
            os.chmod(report / "test.log", 0o600)
            child = subprocess.Popen([*cargo, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"],
                                     cwd=source, env=test_env, stdout=output, stderr=subprocess.STDOUT,
                                     start_new_session=True)
        child.wait(timeout=240)
        output = (report / "test.log").read_text(encoding="utf8")
        require(child.returncode == 0 and "running 1 test" in output
                and sum(line.startswith(f"test {test_name} ...") for line in output.splitlines()) == 1
                and "test result: ok. 1 passed; 0 failed; 0 ignored;" in output
                and controller.phase == "started" and controller.failure is None, "精确测试或停启核验失败")
        print("私有 Engine 停启测试 1/1 通过", flush=True)
    finally:
        terminate(child)
        # Docker 服务恢复并通过身份检查后才清理本轮容器。
        controller.close(report)
        require(fixture.info()["containers"] in (0, 1), "私有 Engine 出现其他容器")
        fixture.cleanup()
        require(fixture.info()["containers"] == 0, "私有 Engine 容器未清零")
        write_private(report / "cleanup.txt", "私有 Engine 专属容器已清理\n")
        print(f"专属资源已清理，诊断目录 {report}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=common["COMMON"]["absolute"], default=common["SOURCE"])
    parser.add_argument("--target-dir", type=common["COMMON"]["absolute"], required=True)
    parser.add_argument("--second-socket", type=entry["second_socket"], required=True)
    args = parser.parse_args()
    execute(args.source_root, args.target_dir, args.second_socket, TEST)


if __name__ == "__main__":
    def interrupted(_signum, _frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupted)
    main()
