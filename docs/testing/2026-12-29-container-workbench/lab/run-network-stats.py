"""在专属内网运行双网卡真实指标离屏测试。"""

import argparse
import ipaddress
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
import time

import event_proxy as engine_api
import network_stats_proxy as proxy_api

LAB = Path(__file__).resolve().parent
SOURCE = LAB.parents[3]
COMMON = runpy.run_path(str(LAB / "run-stats-switch.py"))
require = COMMON["require"]
run = COMMON["run"]
write_private = COMMON["write_private"]
wait_for = COMMON["wait_for"]
stop = COMMON["stop"]
TEST = "view::stats_live_tests::network_stats_live_tests::real_multinetwork_stats_match_same_response"


class Lab:
    def __init__(self, root, token, env):
        self.root, self.token = root, token
        self.project = "operlith-netstats-" + token
        self.env = dict(env, OPERLITH_NETWORK_STATS_TOKEN=token)
        self.engine = Path(env["HOME"]) / ".docker/run/docker.sock"

    def docker(self, *args, timeout=60):
        return run(["docker", "--host", "unix://" + str(self.engine), *args], self.env, timeout=timeout)

    def compose(self, *args):
        return self.docker("compose", "--env-file", "/dev/null", "-p", self.project,
                           "-f", str(LAB / "network-stats.yaml"), *args)

    def resources(self, kind):
        flags = (("-aq", "--no-trunc") if kind == "container" else
                 ("-q", "--no-trunc") if kind == "network" else ("-q",))
        return self.docker(kind, "ls", *flags, "--filter",
                           "label=com.docker.compose.project=" + self.project).split()

    def owned(self):
        containers, networks, volumes = (self.resources(k) for k in ("container", "network", "volume"))
        require(not volumes and len(containers) <= 3 and len(networks) <= 2, "发现非预期资源")
        found, nets, attachments = {}, {}, {}
        for identifier in containers:
            require(re.fullmatch(r"[0-9a-f]{64}", identifier), "容器 ID 无效")
            item, = json.loads(self.docker("container", "inspect", identifier))
            labels, host = item["Config"]["Labels"], item["HostConfig"]
            service = labels.get("com.docker.compose.service")
            require(service in proxy_api.SERVICES and service not in found
                    and item["Id"] == identifier and item["Name"] == f"/{self.project}-{service}-1"
                    and item["Image"] == proxy_api.IMAGE
                    and proxy_api.labels_match(labels, self.project, service, self.token)
                    and not host.get("Privileged") and not host.get("PublishAllPorts")
                    and not host.get("PortBindings") and not item["Mounts"], "容器归属不匹配")
            expected = proxy_api.NETWORKS if service == "target" else (service[-1],)
            attached = item["NetworkSettings"]["Networks"] or {}
            require(set(attached) <= {f"{self.project}_{key}" for key in expected},
                    "容器连接了非专属网络")
            attachments[service] = attached
            found[service] = identifier
        for identifier in networks:
            require(re.fullmatch(r"[0-9a-f]{64}", identifier), "网络 ID 无效")
            item, = json.loads(self.docker("network", "inspect", identifier))
            labels = item["Labels"]
            key = labels.get("com.docker.compose.network")
            require(key in proxy_api.NETWORKS and key not in nets and item["Id"] == identifier
                    and item["Name"] == f"{self.project}_{key}" and item["Internal"] is True
                    and item["Driver"] == "bridge" and item["Scope"] == "local"
                    and labels.get("com.docker.compose.project") == self.project
                    and labels.get("operlith.netstats.fixture") == self.token
                    and set(item["Containers"] or {}) <= set(found.values()), "网络归属不匹配")
            nets[key] = identifier
        for attached in attachments.values():
            for name, info in attached.items():
                key = name.removeprefix(self.project + "_")
                require(key in nets and info["NetworkID"] == nets[key], "容器网络 ID 不匹配")
        return found, nets

    def sample(self, identifier):
        data = engine_api.get_json(self.engine, engine_api.stats_path(identifier))
        return proxy_api.reference_sample(data, identifier)

    def transfer(self, target, address):
        require(ipaddress.ip_address(address).is_private, "对端地址不是私有地址")
        self.docker("container", "exec", target, "wget", "-q", "-T", "3", "-O", "/dev/null",
                    f"http://{address}:8080/payload", timeout=8)

    def cleanup(self):
        containers, networks = self.owned()
        if containers or networks:
            self.compose("down")
        require(not any(self.resources(k) for k in ("container", "network", "volume")), "专属资源未清理")


def traffic(lab, containers, networks):
    details = proxy_api.verify_resources(lab.engine, lab.project, lab.token, containers, networks)
    addresses = []
    for key in proxy_api.NETWORKS:
        peer = details["peer_" + key]
        address = peer["NetworkSettings"]["Networks"][f"{lab.project}_{key}"]["IPAddress"]
        addresses.append(address)
        deadline = time.monotonic() + 20
        while True:
            try:
                lab.transfer(containers["target"], address)
                break
            except RuntimeError:
                require(time.monotonic() < deadline, "内网对端未就绪")
                time.sleep(0.2)
    before = lab.sample(containers["target"])
    lab.transfer(containers["target"], addresses[0])
    middle = lab.sample(containers["target"])
    lab.transfer(containers["target"], addresses[1])
    after = lab.sample(containers["target"])
    require(set(before["interfaces"]) == set(middle["interfaces"]) == set(after["interfaces"]),
            "网卡集合发生变化")
    def changed(first, second):
        return {name for name, pair in first["interfaces"].items()
                if second["interfaces"][name][0] - pair[0] >= 65536
                and second["interfaces"][name][1] > pair[1]}
    first, second = changed(before, middle), changed(middle, after)
    require(any(a != b for a in first for b in second), "两次流量未分别增加两张网卡")
    engine_api.atomic_stats(lab.root / "traffic.json", {
        stage: {"read": sample["read"], "interfaces": sample["interfaces"]}
        for stage, sample in (("before", before), ("middle", middle), ("after", after))
    })
    print(f"真实双网卡流量已核对，网卡数=2，接收增量={after['rx']-before['rx']}，"
          f"发送增量={after['tx']-before['tx']}", flush=True)


def verify_services(lab, containers):
    applets = set(lab.docker("container", "exec", containers["target"], "busybox", "--list").splitlines())
    missing = {"nc", "wget", "dd", "sh", "sleep"} - applets
    require(not missing, "缓存 Alpine 缺少所需 applet：" + ",".join(sorted(missing)))
    for service, identifier in containers.items():
        item, = json.loads(lab.docker("container", "inspect", identifier))
        state = item["State"]
        if state["Restarting"] or item["RestartCount"] or not state["Running"]:
            logs = lab.docker("container", "logs", "--tail", "5", identifier).lower()
            reason = ("command-not-found" if "not found" in logs else
                      "permission-denied" if "permission denied" in logs else "unclassified")
            raise RuntimeError(f"{service}: restarting={state['Restarting']}, "
                               f"exit={state['ExitCode']}, restarts={item['RestartCount']}, reason={reason}")


def verify_network_views(lab, containers, networks):
    """比较固定网络 ID 的 CLI 与 API 成员，等待有界的端点登记。"""
    deadline = time.monotonic() + 3
    while True:
        complete = True
        for key, identifier in networks.items():
            expected = {containers["target"], containers["peer_" + key]}
            cli, = json.loads(lab.docker("network", "inspect", identifier))
            api = engine_api.get_json(lab.engine, f"/networks/{identifier}")
            complete &= all(set(item.get("Containers") or {}) == expected for item in (cli, api))
        if complete or time.monotonic() >= deadline:
            require(complete, "网络成员视图未达到精确预期")
            return
        time.sleep(0.2)


def stop_child(child):
    if child is None or child.poll() is not None:
        return
    try:
        os.killpg(child.pid, signal.SIGTERM)
    except ProcessLookupError:
        pass
    try:
        child.wait(timeout=10)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(child.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        child.wait(timeout=5)


def execute(source, target):
    env = {"PATH": os.environ["PATH"], "HOME": os.environ["HOME"], "LC_ALL": "C",
           "CARGO_NET_OFFLINE": "true", "CARGO_BUILD_JOBS": "3", "CARGO_TARGET_DIR": str(target)}
    COMMON["preflight"](env)
    version = run(["rustup", "run", "stable", "rustc", "-Vv"], env)
    require(re.search(r"(?m)^release: \d+\.\d+\.\d+$", version), "需要 stable Rust")
    print(version, flush=True)
    cargo = ["cargo", "+stable", "test", "--offline", "--locked", "-p", "operlith-tool-container", "--lib", TEST]
    listing = run([*cargo, "--", "--ignored", "--exact", "--list"], env, cwd=source, timeout=1800)
    require(listing.splitlines().count(TEST + ": test") == 1, "精确测试不存在或不唯一")
    token = secrets.token_hex(8)
    root = Path("/private/tmp") / ("operlith-netstats." + token)
    reports = source / "target" / "network-stats-evidence"
    reports.mkdir(parents=True, exist_ok=True)
    report = Path(tempfile.mkdtemp(prefix="run-", dir=reports))
    root.mkdir(mode=0o700)
    lab = Lab(root, token, env)
    process = child = None
    try:
        require(not any(lab.owned()), "项目已存在")
        lab.compose("up", "-d", "--pull", "never", "--no-build")
        containers, networks = lab.owned()
        verify_services(lab, containers)
        verify_network_views(lab, containers, networks)
        proxy_api.verify_resources(lab.engine, lab.project, token, containers, networks)
        traffic(lab, containers, networks)
        proxy_args = ["python3", "-B", str(LAB / "network_stats_proxy.py"), str(root), lab.project, token]
        for service, identifier in containers.items():
            proxy_args += ["--" + service, identifier]
        for key, identifier in networks.items():
            proxy_args += ["--network-" + key, identifier]
        with (root / "proxy.log").open("x", encoding="utf8") as output:
            process = subprocess.Popen(proxy_args, env=env, stdout=output, stderr=subprocess.STDOUT)
        wait_for(lambda: (root / "engine.sock").exists() and (root / "stats.json").exists(),
                 "代理启动超时", process)
        test_env = dict(env, DOCKER_HOST="unix://" + str(root / "engine.sock"),
                        OPERLITH_TEST_NETWORK_STATS_ID=containers["target"])
        with (root / "test.log").open("x", encoding="utf8") as output:
            child = subprocess.Popen([*cargo, "--", "--ignored", "--exact", "--nocapture", "--test-threads=1"],
                                     env=test_env, cwd=source, stdout=output, stderr=subprocess.STDOUT,
                                     start_new_session=True)
        child.wait(timeout=120)
        output = (root / "test.log").read_text(encoding="utf8")
        require(child.returncode == 0 and "running 1 test" in output
                and sum(line.startswith(f"test {TEST} ...") for line in output.splitlines()) == 1
                and "test result: ok. 1 passed; 0 failed; 0 ignored;" in output, "精确测试失败")
        def counts_read():
            return json.loads((root / "stats.json").read_text(encoding="utf8"))
        wait_for(lambda: counts_read()["event_active"] == 0, "代理活动流未退出", process, timeout=10)
        counts = counts_read()
        require(counts["stats_requests"] == 1 and counts["event_active"] == 0 and counts["denied"] == 0,
                "代理计数或活动流异常")
        print("双网卡真实指标 1/1 通过", flush=True)
    finally:
        try:
            stop_child(child)
        finally:
            stop(process)
        for name in ("test.log", "proxy.log", "stats.json", "sample.json", "traffic.json"):
            if (root / name).is_file():
                write_private(report / name, (root / name).read_text(encoding="utf8", errors="replace"))
        lab.cleanup()
        allowed = {"test.log", "proxy.log", "stats.json", "sample.json", "traffic.json", "mode", "engine.sock"}
        require(set(p.name for p in root.iterdir()) <= allowed, "专属目录含未知文件")
        for path in root.iterdir():
            info = path.lstat()
            require(info.st_uid == os.getuid() and stat.S_ISREG(info.st_mode), "专属文件身份异常")
            path.unlink()
        root.rmdir()
        write_private(report / "cleanup.txt", "专属容器、网络、卷和私有目录均已清理\n")
        print(f"专属资源已清理，诊断目录 {report}", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=COMMON["absolute"], default=SOURCE)
    parser.add_argument("--target-dir", type=COMMON["absolute"], required=True)
    args = parser.parse_args()
    execute(args.source_root, args.target_dir)
