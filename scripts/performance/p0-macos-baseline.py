#!/usr/bin/env python3
"""Collect repeatable macOS Release test timings on isolated synthetic data.

Run from the repository root. Timings cover each whole test process. GPUI
tests enable debug assertions in the gpui dependency to retain test selectors.
They do not measure release application speed or physical screen presentation.
SFTP is opt-in because its fixture starts a local Docker service. The optional
native window run uses the standard Release preview and measures only the
window creation callback.
"""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import platform
import re
import selectors
import shlex
import signal
import statistics
import subprocess
import sys
import tempfile
import time


ROOT = Path(__file__).resolve().parents[2]
LIB_PACKAGES = ("operlith-ui", "operlith-tool-system", "operlith-tool-ssh")
GPUI_TEST_CONFIGS = (
    "profile.release.package.gpui.debug-assertions=true",
    "profile.release.package.gpui-macros.debug-assertions=true",
)
CASES = (
    ("tool_search", "operlith_ui", "home_search_matches_name_description_and_id_and_clears_empty_state", False),
    ("tool_open", "operlith_ui", "home_cards_open_and_reorder_in_compact_windows", False),
    ("process_1k_visible", "operlith_tool_system", "visible_table_bounds_and_hidden_screen_use_the_same_samples", False),
    ("process_10k_projection", "operlith_tool_system", "production_projection_preserves_selection_and_marks_old_samples", False),
    ("git_stage", "integration", "line_level_partial_stage", False),
    ("git_unstage", "integration", "line_level_partial_unstage", False),
    ("sqlite_10k_and_100k", "sqlite_workload", "fixed_workload_pages_and_budget", True),
)
SFTP = ("sftp_recovery", "operlith_tool_ssh", "real_sftp_error_details_and_confirmed_retry", True)


def run_checked(args, **kwargs):
    result = subprocess.run(args, cwd=ROOT, text=True, capture_output=True, **kwargs)
    if result.returncode:
        raise RuntimeError(f"{args[0]} failed with exit code {result.returncode}")
    return result.stdout


def release_build_environment():
    # Keep command-specific profile settings isolated from the host environment.
    return {key: value for key, value in os.environ.items()
            if not key.startswith("CARGO_PROFILE_RELEASE_")}


def build_artifacts():
    """Resolve only artifacts emitted by these builds, avoiding stale binaries."""
    commands = [
        ["cargo", "test", "--release", "--locked", *sum(
            (["--config", config] for config in GPUI_TEST_CONFIGS), []
        ), *sum(
            (["-p", package] for package in LIB_PACKAGES), []
        ), "--lib", "--no-run", "--message-format=json"],
        ["cargo", "test", "--release", "--locked", "-p", "operlith-infra-git",
         "--test", "integration", "--no-run", "--message-format=json"],
        ["cargo", "test", "--release", "--locked", "-p", "operlith-infra-sqlite",
         "--test", "sqlite_workload", "--no-run", "--message-format=json"],
    ]
    artifacts = {}
    for command in commands:
        print("编译", shlex.join(command[:-1]), flush=True)
        for line in run_checked(command, env=release_build_environment()).splitlines():
            item = json.loads(line)
            if item.get("reason") == "compiler-artifact" and item.get("executable"):
                if item["profile"]["test"]:
                    artifacts[item["target"]["name"]] = Path(item["executable"])
    return artifacts


def find_test(binary, name):
    listing = run_checked([str(binary), "--list", "--format", "terse"])
    matches = [line.removesuffix(": test") for line in listing.splitlines()
               if line.endswith(": test") and line.removesuffix(": test").split("::")[-1] == name]
    if len(matches) != 1:
        raise RuntimeError(f"expected one {name} in {binary.name}, found {len(matches)}")
    return matches[0]


def sample(binary, test, ignored, env):
    command = ["/usr/bin/time", "-l", str(binary), test, "--exact", "--test-threads=1"]
    if ignored:
        command.append("--ignored")
    if test == "fixed_workload_pages_and_budget":
        command.append("--nocapture")
    start = time.perf_counter()
    process = subprocess.Popen(command, cwd=ROOT, env=env, text=True, stdout=subprocess.PIPE,
                               stderr=subprocess.PIPE, start_new_session=True)
    try:
        stdout, stderr = process.communicate(timeout=600)
    except BaseException:
        # Stop the test and any SSH children before the fixture is torn down.
        try:
            os.killpg(process.pid, signal.SIGINT)
            process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            os.killpg(process.pid, signal.SIGKILL)
            process.wait()
        except ProcessLookupError:
            process.wait()
        raise
    wall = time.perf_counter() - start
    if process.returncode or not re.search(r"test result: ok\. 1 passed; 0 failed;", stdout):
        location = re.search(r"panicked at [^\n]*[/\\]([\w.-]+\.rs):(\d+):(\d+)", stdout + stderr)
        detail = f", {location.group(1)}:{location.group(2)}:{location.group(3)}" if location else ""
        raise RuntimeError(f"{test}: test failed or did not run once (exit {process.returncode}{detail})")
    rss = re.search(r"^\s*(\d+)\s+maximum resident set size", stderr, re.M)
    if rss is None:
        raise RuntimeError("macOS /usr/bin/time did not report peak RSS")
    cpu = re.search(r"([\d.]+)\s+user\s+([\d.]+)\s+sys", stderr)
    if cpu is None:
        raise RuntimeError(f"{test}: macOS time did not report user/system CPU")
    measurement = {"wall_seconds": round(wall, 6), "peak_rss_bytes": int(rss.group(1)),
                   "user_seconds": float(cpu.group(1)), "system_seconds": float(cpu.group(2))}
    if test == "fixed_workload_pages_and_budget":
        pages = re.findall(r"P0_SQLITE_FIRST_PAGE (10000|100000) (\d+)", stdout)
        if len(pages) != 2 or {count for count, _ in pages} != {"10000", "100000"}:
            raise RuntimeError(f"{test}: missing SQLite page timings")
        measurement["sqlite_first_page_ns"] = {count: int(ns) for count, ns in pages}
    return measurement


def isolated_environment():
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    # Git fixtures use repository-local configuration. Ignore user Git settings.
    env.update({"GIT_CONFIG_NOSYSTEM": "1", "GIT_CONFIG_GLOBAL": os.devnull,
                "GIT_AUTHOR_NAME": "Operlith Test", "GIT_AUTHOR_EMAIL": "test@example.invalid",
                "GIT_COMMITTER_NAME": "Operlith Test", "GIT_COMMITTER_EMAIL": "test@example.invalid"})
    return env


def collect_sftp(binary, test, count, env):
    spec = importlib.util.spec_from_file_location("sftp_recovery", ROOT / "scripts/ssh-test/recovery-test.py")
    if spec is None or spec.loader is None:
        raise RuntimeError("无法加载 SFTP 隔离服务脚本")
    service = importlib.util.module_from_spec(spec)
    # Loading the existing script must not create bytecode in the source tree.
    previous = sys.dont_write_bytecode
    sys.dont_write_bytecode = True
    try:
        spec.loader.exec_module(service)
    finally:
        sys.dont_write_bytecode = previous
    start = time.perf_counter()
    with service.isolated_service() as (project, root, service_env):
        startup = time.perf_counter() - start
        server_version = run_checked(service.compose(root, project) + [
            "exec", "-T", "openssh", "dpkg-query", "-W", "-f=${Version}", "openssh-server"
        ]).strip()
        test_env = {key: value for key, value in service_env.items() if not key.startswith("GIT_")}
        test_env.update({key: value for key, value in env.items() if key.startswith("GIT_")})
        record = {"project": project, "direct_port": int(test_env["OPERLITH_TEST_SSH_PORT"]),
                  "relay_port": int(test_env["OPERLITH_TEST_SSH_RELAY_PORT"]),
                  "server_package_version": server_version,
                  "startup_seconds": round(startup, 6),
                  "samples": [sample(binary, test, True, test_env) for _ in range(count)]}
        cleanup_start = time.perf_counter()
    record["cleanup_seconds"] = round(time.perf_counter() - cleanup_start, 6)
    containers = run_checked(["docker", "ps", "-aq", "--filter", "label=com.docker.compose.project=" + project]).strip()
    networks = run_checked(["docker", "network", "ls", "-q", "--filter", "label=com.docker.compose.project=" + project]).strip()
    image = subprocess.run(["docker", "image", "inspect", project + ":local"],
                           cwd=ROOT, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    record["cleanup"] = {"containers_removed": not containers, "networks_removed": not networks,
                         "image_removed": image.returncode != 0}
    if not all(record["cleanup"].values()):
        raise RuntimeError(f"SFTP fixture cleanup incomplete for project {project}")
    return record


def summarize(samples):
    walls = [entry["wall_seconds"] for entry in samples]
    summary = {"median_wall_seconds": statistics.median(walls),
               "min_wall_seconds": min(walls), "max_wall_seconds": max(walls),
               "peak_rss_bytes": max(entry["peak_rss_bytes"] for entry in samples)}
    if "sqlite_first_page_ns" in samples[0]:
        # The fixture validates metadata and row count before reading the page.
        summary["median_sqlite_first_page_ns"] = {
            count: statistics.median(entry["sqlite_first_page_ns"][count] for entry in samples)
            for count in ("10000", "100000")
        }
    return summary


def hardware():
    def sysctl(name):
        result = subprocess.run(["sysctl", "-n", name], text=True, capture_output=True)
        return result.stdout.strip() if result.returncode == 0 else None

    return {"model": sysctl("hw.model"), "cpu": sysctl("machdep.cpu.brand_string"),
            "memory_bytes": sysctl("hw.memsize"), "logical_cpus": sysctl("hw.logicalcpu")}


def build_native_preview():
    """Build the isolated native example with the standard Release profile."""
    command = ["cargo", "build", "--release", "--locked", "-p", "operlith-bin",
               "--example", "ui-preview", "--message-format=json"]
    print("编译原版 Release 原生验收入口", flush=True)
    artifacts = [json.loads(line) for line in run_checked(
        command, env=release_build_environment()
    ).splitlines()]
    executables = [item["executable"] for item in artifacts
                   if item.get("reason") == "compiler-artifact"
                   and item.get("target", {}).get("name") == "ui-preview"
                   and item.get("executable")]
    if len(executables) != 1:
        raise RuntimeError("无法识别 ui-preview Release 可执行文件")
    return Path(executables[0]).resolve()


def stop_group(process):
    try:
        os.killpg(process.pid, signal.SIGINT)
        process.wait(timeout=10)
    except subprocess.TimeoutExpired:
        os.killpg(process.pid, signal.SIGKILL)
        process.wait()
    except ProcessLookupError:
        process.wait()


def native_window_sample(binary, page, parent):
    """Time the native window callback and verify this run's temporary cleanup."""
    with tempfile.TemporaryDirectory(prefix="native-", dir=parent) as temporary:
        root = Path(temporary).resolve()
        home, tmp = root / "home", root / "tmp"
        home.mkdir()
        tmp.mkdir()
        env = {"PATH": "/usr/bin:/bin:/usr/sbin:/sbin", "HOME": str(home),
               "CFFIXED_USER_HOME": str(home), "TMPDIR": str(tmp) + os.sep,
               "XDG_CONFIG_HOME": str(home / "config"), "XDG_DATA_HOME": str(home / "data"),
               "XDG_CACHE_HOME": str(home / "cache"), "XDG_STATE_HOME": str(home / "state"),
               "LANG": "en_US.UTF-8"}
        start = time.perf_counter()
        process = subprocess.Popen([str(binary), page, "light", "1200", "742", "--smoke"],
                                   cwd=root, env=env, stdout=subprocess.DEVNULL,
                                   stderr=subprocess.PIPE, start_new_session=True, bufsize=0)
        opened = None
        cleanup_error = False
        timed_out = False
        tail = b""
        try:
            with selectors.DefaultSelector() as selector:
                selector.register(process.stderr, selectors.EVENT_READ)
                deadline = start + 60
                while True:
                    remaining = deadline - time.perf_counter()
                    if remaining <= 0 or not selector.select(remaining):
                        timed_out = True
                        stop_group(process)
                        break
                    data = os.read(process.stderr.fileno(), 4096)
                    if not data:
                        break
                    tail = (tail + data)[-8192:]
                    if opened is None and b"UI smoke window opened" in tail:
                        opened = time.perf_counter() - start
                    if b"UI preview cleanup failed" in tail:
                        cleanup_error = True
                if not timed_out:
                    try:
                        process.wait(timeout=max(0.01, deadline - time.perf_counter()))
                    except subprocess.TimeoutExpired:
                        timed_out = True
                        stop_group(process)
        except BaseException:
            stop_group(process)
            raise
        finally:
            process.stderr.close()
        empty = not any(tmp.iterdir())
        record = {"window_callback_seconds": round(opened, 6) if opened is not None else None,
                  "exit_code": process.returncode, "timed_out": timed_out,
                  "preview_temp_empty": empty, "preview_cleanup_error": cleanup_error}
    record["sandbox_removed"] = not root.exists()
    record["passed"] = (opened is not None and process.returncode == 0 and not timed_out
                        and empty and not cleanup_error and record["sandbox_removed"])
    return record


def native_windows(samples, parent):
    binary = build_native_preview()
    cases = {}
    for page in ("home", "system-process-1k", "system-process-10k"):
        print(f"采集原生窗口 {page} × {samples}", flush=True)
        runs = [native_window_sample(binary, page, parent) for _ in range(samples)]
        repeated = [run["window_callback_seconds"] for run in runs[1:] if run["passed"]]
        cases[page] = {"first": runs[0], "repeated": runs[1:],
                       "repeated_median_seconds": statistics.median(repeated) if repeated else None,
                       "passed": all(run["passed"] for run in runs)}
    return {"profile": "Unmodified Release ui-preview example",
            "scope": "Process launch to window creation callback, excludes screen presentation",
            "cases": cases, "passed": all(case["passed"] for case in cases.values())}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True, help="new JSON report path")
    parser.add_argument("--samples", type=int, default=5, help="rounds per test, at least five")
    parser.add_argument("--with-sftp", action="store_true", help="start and clean up the isolated Docker SFTP fixture")
    parser.add_argument("--native-windows", action="store_true",
                        help="also time isolated Release native window creation callbacks")
    args = parser.parse_args()
    if sys.platform != "darwin" or args.samples < 5:
        parser.error("requires macOS and at least five samples")
    if args.output.exists() or not args.output.parent.is_dir():
        parser.error("output must be a new file in an existing directory")
    env = isolated_environment()
    artifacts = build_artifacts()
    cases = (*CASES, SFTP) if args.with_sftp else CASES
    tests = [(case, artifacts[case[1]], find_test(artifacts[case[1]], case[2])) for case in cases]
    report = {"scope": "Whole test process wall time; excludes physical screen presentation",
              "build_profiles": {
                  "ui_system_sftp": "Release with gpui dependency debug assertions enabled for test selectors",
                  "git_sqlite": "Unmodified Release",
              },
              "gpui_test_config": GPUI_TEST_CONFIGS,
              "samples_per_test": args.samples, "commit": run_checked(["git", "rev-parse", "HEAD"]).strip(),
              "worktree_dirty": bool(run_checked(["git", "status", "--porcelain"])),
              "architecture": os.uname().machine, "macos": platform.mac_ver()[0],
              "kernel": os.uname().release, "hardware": hardware(),
              "rustc": run_checked(["rustc", "-V"]).strip(),
              "sftp_enabled": args.with_sftp, "cases": {}}
    with tempfile.TemporaryDirectory(prefix="operlith-p0-") as temporary:
        work = Path(temporary).resolve()
        for size in (10000, 100000):
            path = work / f"{size}.sqlite3"
            run_checked([sys.executable, "scripts/db-test/sqlite_workload.py", "generate",
                         "--size", str(size), "--path", str(path)])
            env[f"OPERLITH_SQLITE_WORKLOAD_{size // 1000}K"] = str(path)
        for case, binary, test in tests:
            label, _, _, ignored = case
            print(f"采样 {label} × {args.samples}", flush=True)
            if label == "sftp_recovery":
                record = collect_sftp(binary, test, args.samples, env)
                samples = record["samples"]
            else:
                samples = [sample(binary, test, ignored, env) for _ in range(args.samples)]
                record = {"samples": samples}
            record["test"] = test
            record["summary"] = summarize(samples)
            report["cases"][label] = record
        if args.native_windows:
            report["native_windows"] = native_windows(args.samples, work)
    with args.output.open("x", encoding="utf-8") as output:
        json.dump(report, output, indent=2, ensure_ascii=False)
        output.write("\n")
    print(f"报告已写入 {args.output}")
    if args.native_windows and not report["native_windows"]["passed"]:
        raise RuntimeError("原生窗口存在失败或清理未完成，详情见报告")


if __name__ == "__main__":
    def interrupted(_signal, _frame):
        raise KeyboardInterrupt

    signal.signal(signal.SIGTERM, interrupted)
    try:
        main()
    except KeyboardInterrupt:
        sys.exit("采集已中断，请核对隔离服务清理状态")
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError) as error:
        sys.exit(f"基线采集失败：{error}")
