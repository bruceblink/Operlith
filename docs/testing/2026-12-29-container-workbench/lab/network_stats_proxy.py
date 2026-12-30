"""仅供专属双网卡指标测试的本机只读代理。"""

import argparse
import json
import os
from pathlib import Path
import re
import signal
import socketserver
import stat
from urllib.parse import urlsplit

import event_proxy as base

IMAGE = "sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc"
SERVICES = ("target", "peer_a", "peer_b")
NETWORKS = ("a", "b")


def require(condition, message):
    if not condition:
        raise ValueError(message)


def private_directory(path):
    info = path.lstat()
    require(path.resolve() == path and path.parent == Path("/private/tmp")
            and re.fullmatch(r"operlith-netstats\.[a-f0-9]{16}", path.name)
            and stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid()
            and stat.S_IMODE(info.st_mode) == 0o700, "专属目录无效")


def labels_match(labels, project, service, token):
    return (isinstance(labels, dict)
            and labels.get("com.docker.compose.project") == project
            and labels.get("com.docker.compose.service") == service
            and labels.get("operlith.netstats.fixture") == token)


def verify_resources(engine, project, token, containers, networks):
    require(re.fullmatch(r"operlith-netstats-[a-f0-9]{16}", project)
            and re.fullmatch(r"[a-f0-9]{16}", token), "项目身份无效")
    require(set(containers) == set(SERVICES) and set(networks) == set(NETWORKS),
            "资源不完整")
    require(len(set(containers.values())) == 3 and len(set(networks.values())) == 2
            and all(re.fullmatch(r"[a-f0-9]{64}", value)
                    for value in [*containers.values(), *networks.values()]), "资源 ID 无效")
    details = {}
    for service, identifier in containers.items():
        item = base.get_json(engine, f"/containers/{identifier}/json")
        host = item["HostConfig"]
        expected = NETWORKS if service == "target" else (service[-1],)
        attached = item["NetworkSettings"]["Networks"]
        require(item["Id"] == identifier and item["Name"] == f"/{project}-{service}-1"
                and item["Image"] == IMAGE and labels_match(item["Config"]["Labels"], project, service, token)
                and item["State"]["Running"] and not item["State"]["Paused"]
                and not item["State"]["Restarting"] and item["RestartCount"] == 0
                and not host.get("Privileged") and not host.get("PublishAllPorts")
                and not host.get("PortBindings") and not item["Mounts"]
                and set(attached) == {f"{project}_{key}" for key in expected}
                and all(attached[f"{project}_{key}"]["NetworkID"] == networks[key] for key in expected),
                "专属容器身份或网络不匹配")
        details[service] = item
    for key, identifier in networks.items():
        item = base.get_json(engine, f"/networks/{identifier}")
        labels = item["Labels"]
        expected = {containers["target"], containers[f"peer_{key}"]}
        checks = {
            "id": item["Id"] == identifier, "name": item["Name"] == f"{project}_{key}",
            "bridge": item["Driver"] == "bridge", "internal": item["Internal"] is True,
            "local": item["Scope"] == "local",
            "project": labels.get("com.docker.compose.project") == project,
            "network": labels.get("com.docker.compose.network") == key,
            "fixture": labels.get("operlith.netstats.fixture") == token,
            "members": set(item["Containers"]) == expected,
        }
        require(all(checks.values()), "专属内网检查失败：" +
                ",".join(key for key, ok in checks.items() if not ok))
    return details


def reference_sample(data, identifier):
    """独立读取原始网络计数，不使用产品映射代码。"""
    require(isinstance(data, dict) and data.get("id") == identifier, "指标身份不匹配")
    networks = data.get("networks")
    require(isinstance(networks, dict) and len(networks) == 2, "需要两张网卡")
    counts = {}
    for name, values in networks.items():
        require(isinstance(name, str) and isinstance(values, dict), "网卡数据无效")
        pair = [values.get("rx_bytes"), values.get("tx_bytes")]
        require(all(type(value) is int and 0 <= value < 2**64 for value in pair), "网卡计数无效")
        counts[name] = pair
    rx, tx = (sum(pair[index] for pair in counts.values()) for index in (0, 1))
    require(rx < 2**64 and tx < 2**64 and isinstance(data.get("read"), str), "指标总量或时间无效")
    return {"id": identifier, "read": data["read"], "interfaces": counts, "rx": rx, "tx": tx}


class Handler(base.Handler):
    def do_GET(self):
        server = self.server
        identifier = server.container_id
        url = urlsplit(self.path)
        path = re.sub(r"^/v[0-9]+\.[0-9]+(?=/)", "", url.path)
        try:
            if url.scheme or url.netloc or url.fragment:
                self.reject()
                return
            if path == "/events" and not url.query:
                self.events(0)
                return
            if path == "/version" and not url.query:
                self.respond(200, json.dumps(base.get_json(server.engine, "/version")).encode())
                return
            if path == "/containers/json":
                items = base.get_json(server.engine, base.list_path(identifier))
                require(isinstance(items, list) and len(items) == 1
                        and items[0].get("Id") == identifier
                        and server.name in (items[0].get("Names") or [])
                        and labels_match(items[0].get("Labels"), server.project, "target", server.token),
                        "目标列表身份不匹配")
                server.state.increment(list_requests=1)
                self.respond(200, json.dumps(items).encode())
                return
            if path == f"/containers/{identifier}/json" and not url.query:
                item = base.get_json(server.engine, path)
                require(item.get("Id") == identifier and item.get("Name") == server.name
                        and labels_match(item["Config"]["Labels"], server.project, "target", server.token),
                        "目标详情身份不匹配")
                server.state.increment(detail_requests=1)
                self.respond(200, json.dumps(item).encode())
                return
            if path == f"/containers/{identifier}/stats" and base.stats_query_allowed(url.query):
                with base.upstream(server.engine, base.stats_path(identifier)) as (response, _):
                    body = response.read(base.MAX_RESPONSE + 1)
                require(len(body) <= base.MAX_RESPONSE, "指标响应过大")
                sample = reference_sample(json.loads(body), identifier)
                with server.sample_lock:
                    server.sequence += 1
                    sample["sequence"] = server.sequence
                    base.atomic_stats(server.directory / "sample.json", sample)
                server.state.increment(stats_requests=1)
                self.respond(200, body)
                return
            self.reject()
        except (OSError, ValueError, KeyError, TypeError):
            self.disconnect()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("project")
    parser.add_argument("token")
    for service in SERVICES:
        parser.add_argument("--" + service, required=True)
    for key in NETWORKS:
        parser.add_argument("--network-" + key, required=True)
    args = parser.parse_args()
    directory = args.directory
    private_directory(directory)
    engine = Path.home() / ".docker/run/docker.sock"
    require(stat.S_ISSOCK(engine.stat().st_mode), "需要本机 Docker socket")
    containers = {key: getattr(args, key) for key in SERVICES}
    networks = {key: getattr(args, "network_" + key) for key in NETWORKS}
    verify_resources(engine, args.project, args.token, containers, networks)
    endpoint = directory / "engine.sock"
    require(not os.path.lexists(endpoint), "代理 socket 已存在")
    base.ensure_mode(directory / "mode")
    state = base.State(directory)
    old_umask = os.umask(0o077)
    inode = None
    try:
        with base.Server(str(endpoint), Handler) as server:
            inode = endpoint.lstat().st_ino
            endpoint.chmod(0o600)
            server.state, server.engine, server.container_id = state, engine, containers["target"]
            server.name = f"/{args.project}-target-1"
            server.project, server.token, server.directory = args.project, args.token, directory
            server.network = None
            from threading import Lock
            server.sample_lock, server.sequence = Lock(), 0
            server.timeout = 0.1
            signal.signal(signal.SIGTERM, lambda *_: state.stop.set())
            try:
                while not state.stop.is_set():
                    server.handle_request()
            except KeyboardInterrupt:
                pass
            finally:
                state.shutdown()
    finally:
        os.umask(old_umask)
        if inode is not None and endpoint.exists() and endpoint.lstat().st_ino == inode:
            endpoint.unlink()


if __name__ == "__main__":
    main()
