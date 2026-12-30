#!/usr/bin/env python3
"""运行独占 Redis ACL 撤销与恢复离屏测试。"""

import argparse
import json
import os
from pathlib import Path
import secrets
import socket
import subprocess
import tempfile
import time

IMAGE = "redis:7-alpine"
IMAGE_ID = "sha256:7f7d30b7fdd09467bac58198a1f166dd69789d348d4fe859cccb20e0cf287fbe"
TEST = "views::redis_live_tests::acl_revocation_tests::redis_acl_revocation_clears_and_recovers_on_live_service"
DENIED = (("SCAN", "0"), ("TYPE",), ("GET",), ("GETRANGE", "0", "1"), ("STRLEN",), ("PTTL",))


def run(args, env=None):
    result = subprocess.run(args, env=env, text=True, capture_output=True, timeout=90)
    if result.returncode:
        raise RuntimeError("本地命令执行失败：" + " ".join(args[:2]))
    return result.stdout.strip()


class Redis:
    """只发送本轮固定命令的 RESP 客户端，不记录命令或响应。"""

    def __init__(self, port, user, password):
        self.socket = socket.create_connection(("127.0.0.1", port), timeout=3)
        self.file = self.socket.makefile("rb")
        self.ok("AUTH", user, password)

    def close(self):
        self.file.close()
        self.socket.close()

    def read(self):
        line = self.file.readline()
        if not line.endswith(b"\r\n"):
            raise RuntimeError("Redis 响应不完整")
        kind, data = line[:1], line[1:-2]
        if kind == b"$":
            count = int(data)
            if count < 0:
                return kind, None
            body = self.file.read(count + 2)
            if len(body) != count + 2 or not body.endswith(b"\r\n"):
                raise RuntimeError("Redis 响应不完整")
            return kind, body[:-2]
        if kind == b"*":
            return kind, [self.read() for _ in range(int(data))]
        return kind, data

    def command(self, *args):
        parts = [str(arg).encode() for arg in args]
        request = b"*%d\r\n" % len(parts)
        request += b"".join(b"$%d\r\n" % len(part) + part + b"\r\n" for part in parts)
        self.socket.sendall(request)
        return self.read()

    def ok(self, *args):
        kind, data = self.command(*args)
        if kind == b"-":
            raise RuntimeError("Redis 拒绝测试命令")
        return data


def verify_user(port, user, password, key, revoked):
    client = Redis(port, user, password)
    try:
        client.ok("SELECT", "15")
        for command in DENIED:
            if command[0] == "SCAN":
                args = command
            elif command[0] == "GETRANGE":
                args = (command[0], key, *command[1:])
            else:
                args = (command[0], key)
            kind, data = client.command(*args)
            if revoked:
                if kind != b"-" or not data.startswith(b"NOPERM"):
                    raise RuntimeError("撤销后未收到预期的权限拒绝：" + command[0])
            elif kind == b"-":
                raise RuntimeError("恢复后读取失败：" + command[0])
            elif command[0] == "GET" and data != b"synthetic-value":
                raise RuntimeError("合成值不匹配")
    finally:
        client.close()


def check_context():
    env = {key: value for key, value in os.environ.items()
           if not key.startswith(("DOCKER_", "COMPOSE_"))}
    host = json.loads(run(["docker", "context", "inspect", "desktop-linux",
                           "--format", "{{json .Endpoints.docker.Host}}"], env))
    expected = "unix://" + str(Path.home() / ".docker/run/docker.sock")
    if host != expected:
        raise RuntimeError("desktop-linux 未指向预期的本机 Unix socket")
    return env, host


class Project:
    def __init__(self, directory, env, host, token, password):
        self.name = "operlith-redis-acl-" + token
        self.env = dict(env, OPERLITH_REDIS_ADMIN_PASSWORD=password)
        config = directory / "docker-config"
        plugin = config / "cli-plugins"
        plugin.mkdir(parents=True, mode=0o700)
        (plugin / "docker-compose").symlink_to(
            "/Applications/Docker.app/Contents/Resources/cli-plugins/docker-compose"
        )
        self.base = ["docker", "--config", str(config), "--host", host]
        self.compose = directory / "compose.json"
        spec = {
            "services": {"redis": {
                "image": IMAGE, "pull_policy": "never", "restart": "unless-stopped",
                "read_only": True, "cap_drop": ["ALL"], "tmpfs": ["/data"],
                "ports": ["127.0.0.1::6379"],
                "environment": ["OPERLITH_REDIS_ADMIN_PASSWORD"],
                "command": ["sh", "-c", "printf 'bind 0.0.0.0\\nrequirepass %s\\nsave \"\"\\nappendonly no\\n' \"$$OPERLITH_REDIS_ADMIN_PASSWORD\" | redis-server -"],
                "labels": {"operlith.test.run": token},
            }},
            "networks": {"default": {"labels": {"operlith.test.run": token}}},
        }
        self.compose.write_text(json.dumps(spec), encoding="utf-8")
        self.token = token

    def docker(self, *args):
        return run([*self.base, *args], self.env)

    def manage(self, *args):
        return self.docker("compose", "--env-file", "/dev/null", "-p", self.name,
                           "-f", str(self.compose), *args)

    def resources(self):
        filt = "label=com.docker.compose.project=" + self.name
        containers = self.docker("ps", "-aq", "--no-trunc", "--filter", filt).split()
        networks = self.docker("network", "ls", "-q", "--no-trunc", "--filter", filt).split()
        volumes = self.docker("volume", "ls", "-q", "--filter", filt).split()
        return containers, networks, volumes

    def inspect(self):
        containers, networks, volumes = self.resources()
        if len(containers) != 1 or len(networks) != 1 or volumes:
            raise RuntimeError("专属资源数量不符合预期")
        container = json.loads(self.docker("inspect", containers[0]))[0]
        network = json.loads(self.docker("network", "inspect", networks[0]))[0]
        for labels in (container["Config"]["Labels"], network["Labels"]):
            if labels.get("operlith.test.run") != self.token:
                raise RuntimeError("资源归属不匹配")
        if container["Image"] != IMAGE_ID or not container["HostConfig"]["ReadonlyRootfs"]:
            raise RuntimeError("容器镜像或只读设置不匹配")
        if any(mount["Type"] != "tmpfs" for mount in container["Mounts"]):
            raise RuntimeError("发现非临时挂载")
        if set(container["NetworkSettings"]["Networks"]) != {network["Name"]}:
            raise RuntimeError("容器网络不匹配")
        if set(network.get("Containers") or {}) != {containers[0]}:
            raise RuntimeError("网络包含其他容器")
        ports = container["NetworkSettings"]["Ports"].get("6379/tcp") or []
        if len(ports) != 1 or ports[0]["HostIp"] != "127.0.0.1":
            raise RuntimeError("端口未绑定唯一回环地址")
        return int(ports[0]["HostPort"])

    def start(self):
        if any(self.resources()):
            raise RuntimeError("专属项目已存在")
        image = json.loads(self.docker("image", "inspect", IMAGE))[0]
        if image["Id"] != IMAGE_ID or image["Architecture"] != "arm64":
            raise RuntimeError("缓存镜像身份不匹配")
        self.manage("up", "-d", "--no-build", "--pull", "never")
        return self.inspect()

    def cleanup(self):
        if any(self.resources()):
            self.inspect()
            self.manage("down")
        if any(self.resources()):
            raise RuntimeError("专属资源清理后仍有剩余")
        print("专属容器、网络和卷剩余 0", flush=True)


def connect_admin(port, password):
    deadline = time.monotonic() + 20
    while True:
        try:
            client = Redis(port, "default", password)
            client.ok("PING")
            return client
        except (OSError, RuntimeError):
            if time.monotonic() >= deadline:
                raise RuntimeError("Redis 健康检查超时") from None
            time.sleep(0.1)


def coordinate(process, directory, admin, user, password, port, key):
    deadline = time.monotonic() + 180
    revoked = restored = False
    while process.poll() is None:
        if time.monotonic() >= deadline:
            raise RuntimeError("测试进程超时")
        if not revoked and (directory / "request-revoke").exists():
            admin.ok("ACL", "SETUSER", user, "-scan", "-type", "-get", "-getrange", "-strlen", "-pttl")
            verify_user(port, user, password, key, True)
            (directory / "revoked").touch()
            revoked = True
        if revoked and not restored and (directory / "request-restore").exists():
            admin.ok("ACL", "SETUSER", user, "+scan", "+type", "+get", "+getrange", "+strlen", "+pttl")
            verify_user(port, user, password, key, False)
            (directory / "restored").touch()
            restored = True
        time.sleep(0.01)
    if not revoked or not restored:
        raise RuntimeError("权限撤销和恢复步骤未全部完成")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--target-dir", type=Path, required=True)
    args = parser.parse_args()
    source = args.source_root.resolve()
    env, host = check_context()
    token = secrets.token_hex(12)
    admin_password, password = secrets.token_hex(32), secrets.token_hex(32)
    user, key = "ol-" + token, "operlith-acl-" + token + ":value"
    with tempfile.TemporaryDirectory(prefix="operlith-redis-acl-") as temp:
        directory = Path(temp)
        project = Project(directory, env, host, token, admin_password)
        try:
            port = project.start()
            print("专属 Redis 回环端口", port, flush=True)
            admin = connect_admin(port, admin_password)
            try:
                admin.ok("SELECT", "15")
                if admin.ok("DBSIZE") != b"0":
                    raise RuntimeError("专属测试库非空")
                admin.ok("SET", key, "synthetic-value")
                admin.ok("ACL", "SETUSER", user, "on", ">" + password, "~" + key,
                         "+@read", "+@connection")
                verify_user(port, user, password, key, False)
                child_env = dict(os.environ, OPERLITH_TEST_REDIS_ACL_HOST="127.0.0.1",
                                 OPERLITH_TEST_REDIS_ACL_PORT=str(port),
                                 OPERLITH_TEST_REDIS_ACL_USER=user,
                                 OPERLITH_TEST_REDIS_ACL_PASSWORD=password,
                                 OPERLITH_TEST_REDIS_ACL_DIR=str(directory),
                                 CARGO_TARGET_DIR=str(args.target_dir.resolve()),
                                 CARGO_BUILD_JOBS="3")
                with tempfile.TemporaryFile(mode="w+") as output:
                    process = subprocess.Popen(
                        ["cargo", "+stable", "test", "--offline", "--locked", "-p",
                         "operlith-tool-dbclient", "--lib", TEST, "--", "--ignored",
                         "--exact", "--test-threads=1"], cwd=source, env=child_env,
                        stdout=output, stderr=subprocess.STDOUT, text=True,
                    )
                    try:
                        coordinate(process, directory, admin, user, password, port, key)
                    finally:
                        if process.poll() is None:
                            process.terminate()
                            try:
                                process.wait(timeout=10)
                            except subprocess.TimeoutExpired:
                                process.kill()
                                process.wait()
                    output.seek(0)
                    result = output.read()
                for line in result.splitlines():
                    if line.startswith(("test result:", "thread '", "权限撤销后")) or TEST in line:
                        print(line, flush=True)
                if process.returncode or "1 passed; 0 failed" not in result:
                    raise RuntimeError("精确 Redis ACL 测试未通过")
            finally:
                admin.close()
        finally:
            project.cleanup()


if __name__ == "__main__":
    main()
