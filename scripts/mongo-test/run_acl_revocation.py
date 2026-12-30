#!/usr/bin/env python3
"""运行独占 MongoDB 集合权限撤销或服务停启恢复测试。"""

import argparse
import json
import os
from pathlib import Path
import re
import secrets
import socket
import subprocess
import tempfile
import time

IMAGE = "mongo:8.2"
IMAGE_ID = "sha256:e0ce8c35124d4a9f9785532d1f268f39e9728ffa1cb38f46fa482436424c4bd3"
DATABASE = "operlith_objects"
TEST = "views::collection_tree::live_tree_tests::acl_revocation_tests::collection_access_revocation_recovers_on_live_service"
OUTAGE_TEST = "views::collection_tree::live_tree_tests::outage_tests::manual_refresh_recovers_after_stop_on_live_service"


def run(args, env, input_text=None):
    result = subprocess.run(args, env=env, input=input_text, text=True,
                            capture_output=True, timeout=90)
    if result.returncode:
        raise RuntimeError("本地命令执行失败：" + " ".join(args[:2]))
    return result.stdout.strip()


def context():
    env = {k: v for k, v in os.environ.items() if not k.startswith(("DOCKER_", "COMPOSE_"))}
    host = json.loads(run(["docker", "context", "inspect", "desktop-linux", "--format",
                           "{{json .Endpoints.docker.Host}}"], env))
    if host != "unix://" + str(Path.home() / ".docker/run/docker.sock"):
        raise RuntimeError("desktop-linux 未指向预期的本机 Unix socket")
    return env, host


class Project:
    def __init__(self, directory, env, host, token, admin, password, port=None):
        self.name = "operlith-mongo-acl-" + token
        self.token = token
        self.port = port
        config = directory / "docker-config"
        plugin = config / "cli-plugins"
        plugin.mkdir(parents=True, mode=0o700)
        (plugin / "docker-compose").symlink_to(
            "/Applications/Docker.app/Contents/Resources/cli-plugins/docker-compose"
        )
        self.env = dict(env, OPERLITH_MONGO_ADMIN=admin, OPERLITH_MONGO_PASSWORD=password)
        self.base = ["docker", "--config", str(config), "--host", host]
        self.compose = directory / "compose.json"
        spec = {
            "services": {"mongo": {
                "image": IMAGE, "pull_policy": "never", "restart": "unless-stopped",
                "ports": ["127.0.0.1::27017"],
                "tmpfs": ["/data/db", "/data/configdb", "/tmp"],
                "environment": {
                    "MONGO_INITDB_ROOT_USERNAME": "${OPERLITH_MONGO_ADMIN}",
                    "MONGO_INITDB_ROOT_PASSWORD": "${OPERLITH_MONGO_PASSWORD}",
                    "HOME": "/tmp",
                },
                "labels": {"operlith.test.run": token},
            }},
            "networks": {"default": {"labels": {"operlith.test.run": token}}},
        }
        if port is not None:
            service = spec["services"]["mongo"]
            service["ports"] = [f"127.0.0.1:{port}:27017"]
            service["tmpfs"] = ["/data/configdb", "/tmp"]
            service["volumes"] = ["data:/data/db"]
            spec["volumes"] = {"data": {"labels": {"operlith.test.run": token}}}
        self.compose.write_text(json.dumps(spec), encoding="utf-8")

    def docker(self, *args, input_text=None):
        return run([*self.base, *args], self.env, input_text)

    def compose_run(self, *args):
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
        if len(containers) != 1 or len(networks) != 1 or len(volumes) != int(self.port is not None):
            raise RuntimeError("专属资源数量不符合预期")
        container = json.loads(self.docker("inspect", containers[0]))[0]
        network = json.loads(self.docker("network", "inspect", networks[0]))[0]
        for labels in (container["Config"]["Labels"], network["Labels"]):
            if labels.get("operlith.test.run") != self.token:
                raise RuntimeError("资源归属不匹配")
        if container["Image"] != IMAGE_ID:
            raise RuntimeError("容器镜像不匹配")
        if volumes:
            self.check_volume(volumes[0])
        if any(not self.owned_mount(mount, volumes) for mount in container["Mounts"]):
            raise RuntimeError("发现未经本测试配置的挂载")
        if set(container["NetworkSettings"]["Networks"]) != {network["Name"]}:
            raise RuntimeError("容器网络不匹配")
        if set(network.get("Containers") or {}) != {containers[0]}:
            raise RuntimeError("网络包含其他容器")
        ports = container["NetworkSettings"]["Ports"].get("27017/tcp") or []
        if len(ports) != 1 or ports[0]["HostIp"] != "127.0.0.1":
            raise RuntimeError("端口未绑定唯一回环地址")
        port = int(ports[0]["HostPort"])
        if self.port is not None and port != self.port:
            raise RuntimeError("回环端口与预期不符")
        return containers[0], port

    def check_volume(self, volume):
        info = json.loads(self.docker("volume", "inspect", volume))[0]
        labels = info["Labels"]
        if (volume != self.name + "_data" or labels.get("operlith.test.run") != self.token
                or labels.get("com.docker.compose.project") != self.name):
            raise RuntimeError("数据卷归属不匹配")

    def owned_mount(self, mount, volumes):
        return (mount["Type"] == "tmpfs" or
                (mount["Type"] == "volume" and mount.get("Name") in volumes
                 and mount["Destination"] == "/data/db"))

    def start(self):
        if any(self.resources()):
            raise RuntimeError("专属项目已存在")
        image = json.loads(self.docker("image", "inspect", IMAGE))[0]
        if image["Id"] != IMAGE_ID or image["Architecture"] != "arm64":
            raise RuntimeError("缓存镜像身份不匹配")
        self.compose_run("up", "-d", "--no-build", "--pull", "never")
        return self.inspect()

    def shell(self, container, script):
        return self.docker("exec", "-i", "-e", "HOME=/tmp", container, "mongosh",
                           "--quiet", "--nodb", "--file", "/dev/stdin", input_text=script)

    def cleanup(self):
        containers, networks, volumes = self.resources()
        if len(volumes) > int(self.port is not None) or len(containers) > 1 or len(networks) > 1:
            raise RuntimeError("清理前发现非预期资源")
        for volume in volumes:
            self.check_volume(volume)
        for container_id in containers:
            container = json.loads(self.docker("inspect", container_id))[0]
            labels = container["Config"]["Labels"]
            if (labels.get("operlith.test.run") != self.token
                    or labels.get("com.docker.compose.project") != self.name
                    or container["Image"] != IMAGE_ID
                    or not set(container["NetworkSettings"]["Networks"]).issubset({self.name + "_default"})
                    or any(not self.owned_mount(mount, volumes) for mount in container["Mounts"])):
                raise RuntimeError("清理前容器归属不匹配")
        for network_id in networks:
            network = json.loads(self.docker("network", "inspect", network_id))[0]
            labels = network["Labels"]
            if (labels.get("operlith.test.run") != self.token
                    or labels.get("com.docker.compose.project") != self.name
                    or not set(network.get("Containers") or {}).issubset(containers)):
                raise RuntimeError("清理前网络归属不匹配")
        if containers or networks or volumes:
            self.compose_run("down", *(["--volumes"] if volumes else []))
        if any(self.resources()):
            raise RuntimeError("专属资源清理后仍有剩余")
        print("专属容器、网络和卷剩余 0", flush=True)


def script(user, password, body):
    return """
try {
  const conn = new Mongo("mongodb://127.0.0.1:27017/?directConnection=true");
  const admin = conn.getDB("admin");
  admin.auth(%s, %s);
  const target = conn.getDB(%s);
  const check = r => { if (!r || r.ok !== 1) throw Error("command"); return r; };
  %s
} catch (_) { quit(2); }
quit(0);
""" % (json.dumps(user), json.dumps(password), json.dumps(DATABASE), body)


def wait_admin(project, container, admin, password):
    deadline = time.monotonic() + 60
    while True:
        try:
            project.shell(container, script(admin, password, "check(admin.runCommand({ping: 1}));"))
            return
        except RuntimeError:
            if time.monotonic() >= deadline:
                raise RuntimeError("MongoDB 健康检查超时") from None
            time.sleep(0.5)


def setup(project, container, admin, password, user, secret, collection):
    roles = [{"role": "operlith_list_databases", "db": "admin"},
             {"role": "read", "db": DATABASE}]
    body = """
  check(admin.runCommand({createRole: "operlith_list_databases",
    privileges: [{resource: {cluster: true}, actions: ["listDatabases"]}], roles: []}));
  check(admin.runCommand({createUser: %s, pwd: %s, roles: %s}));
  check(target.runCommand({create: %s}));
  print("VERSION=" + conn.getDB("admin").version());
""" % (json.dumps(user), json.dumps(secret), json.dumps(roles), json.dumps(collection))
    output = project.shell(container, script(admin, password, body))
    match = re.search(r"VERSION=([0-9.]+)", output)
    if not match:
        raise RuntimeError("无法确认 MongoDB 版本")
    print("MongoDB", match.group(1), flush=True)


def verify_user(project, container, user, secret, denied):
    expected = "true" if denied else "false"
    body = """
  let result;
  try { result = target.runCommand({listCollections: 1}); }
  catch (e) { result = {ok: 0, code: e.code}; }
  const denied = result.ok !== 1 && result.code === 13;
  if (denied !== %s || (!denied && result.ok !== 1)) quit(3);
  print(denied ? "CODE13" : "ALLOWED");
""" % expected
    output = project.shell(container, script(user, secret, body))
    if ("CODE13" if denied else "ALLOWED") not in output:
        raise RuntimeError("集合权限核验失败")


def change_roles(project, container, admin, password, user, allow):
    roles = [{"role": "operlith_list_databases", "db": "admin"}]
    if allow:
        roles.append({"role": "read", "db": DATABASE})
    body = "check(admin.runCommand({updateUser: %s, roles: %s}));" % (
        json.dumps(user), json.dumps(roles)
    )
    project.shell(container, script(admin, password, body))


def coordinate_acl(process, directory, project, container, admin, password, user, secret):
    deadline = time.monotonic() + 180
    revoked = restored = False
    while process.poll() is None:
        if time.monotonic() >= deadline:
            raise RuntimeError("测试进程超时")
        if not revoked and (directory / "request-revoke").exists():
            change_roles(project, container, admin, password, user, False)
            verify_user(project, container, user, secret, True)
            (directory / "revoked").touch()
            revoked = True
            print("集合枚举权限已撤销，独立请求返回 code 13", flush=True)
        if revoked and not restored and (directory / "request-restore").exists():
            change_roles(project, container, admin, password, user, True)
            verify_user(project, container, user, secret, False)
            (directory / "restored").touch()
            restored = True
            print("集合枚举权限已恢复，独立请求成功", flush=True)
        time.sleep(0.01)
    if not revoked or not restored:
        raise RuntimeError("权限撤销和恢复步骤未全部完成")


def verify_names(project, container, user, secret, names):
    expected = json.dumps(sorted(names))
    body = """
  const response = check(target.runCommand({listCollections: 1}));
  const names = response.cursor.firstBatch.map(item => item.name).sort();
  if (JSON.stringify(names) !== JSON.stringify(%s)) quit(3);
  print("NAMES_OK");
""" % expected
    if "NAMES_OK" not in project.shell(container, script(user, secret, body)):
        raise RuntimeError("独立读取的集合不匹配")


def wait_stopped_port(port):
    deadline = time.monotonic() + 10
    while time.monotonic() < deadline:
        try:
            with socket.create_connection(("127.0.0.1", port), timeout=0.3):
                pass
        except OSError:
            return
        time.sleep(0.1)
    raise RuntimeError("停机后回环端口仍可连接")


def coordinate_outage(process, directory, project, container, port, admin, password, user, secret, collection, extra):
    deadline = time.monotonic() + 240
    stopped = started = False
    while process.poll() is None:
        if time.monotonic() >= deadline:
            raise RuntimeError("测试进程超时")
        if not stopped and (directory / "request-stop").exists():
            if project.inspect() != (container, port):
                raise RuntimeError("停机前资源身份不匹配")
            project.docker("stop", "--time", "10", container)
            state = json.loads(project.docker("inspect", container))[0]["State"]
            if state["Running"]:
                raise RuntimeError("专属容器尚未停止")
            wait_stopped_port(port)
            (directory / "stopped").touch()
            stopped = True
            print("同一专属容器已停止，回环端口不可连接", flush=True)
        if stopped and not started and (directory / "request-start").exists():
            project.docker("start", container)
            wait_admin(project, container, admin, password)
            if project.inspect() != (container, port):
                raise RuntimeError("恢复后的容器或端口不匹配")
            body = "check(target.runCommand({create: %s}));" % json.dumps(extra)
            project.shell(container, script(admin, password, body))
            verify_names(project, container, user, secret, [collection, extra])
            (directory / "started").touch()
            started = True
            print("同一专属容器已恢复，同权限独立读取核对两集合", flush=True)
        time.sleep(0.01)
    if not stopped or not started:
        raise RuntimeError("停机和恢复步骤未全部完成")


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--source-root", type=Path, default=Path(__file__).resolve().parents[2])
    parser.add_argument("--target-dir", type=Path, required=True)
    parser.add_argument("--case", choices=("acl", "outage"), default="acl",
                        help="选择权限撤销或停启恢复，默认运行权限撤销")
    args = parser.parse_args()
    test_name = TEST if args.case == "acl" else OUTAGE_TEST
    env, host = context()
    token = secrets.token_hex(12)
    admin, password = "admin-" + token, secrets.token_hex(32)
    user, secret, collection = "reader-" + token, secrets.token_hex(32), "acl_" + token
    with tempfile.TemporaryDirectory(prefix="operlith-mongo-acl-") as temp:
        directory = Path(temp)
        port = free_port() if args.case == "outage" else None
        project = Project(directory, env, host, token, admin, password, port)
        try:
            container, port = project.start()
            print("专属 MongoDB 回环端口", port, flush=True)
            wait_admin(project, container, admin, password)
            setup(project, container, admin, password, user, secret, collection)
            verify_user(project, container, user, secret, False)
            if args.case == "outage":
                verify_names(project, container, user, secret, [collection])
            child_env = dict(os.environ, OPERLITH_TEST_MONGO_HOST="127.0.0.1",
                             OPERLITH_TEST_MONGO_PORT=str(port), OPERLITH_TEST_MONGO_DB=DATABASE,
                             OPERLITH_TEST_MONGO_USER=user, OPERLITH_TEST_MONGO_PASSWORD=secret,
                             OPERLITH_TEST_MONGO_ACL_DIR=str(directory),
                             CARGO_TARGET_DIR=str(args.target_dir.resolve()), CARGO_BUILD_JOBS="3")
            with tempfile.TemporaryFile(mode="w+") as output:
                process = subprocess.Popen(
                    ["cargo", "+stable", "test", "--offline", "--locked", "-p",
                     "operlith-tool-mongodb", "--lib", test_name, "--", "--ignored", "--exact",
                     "--test-threads=1"], cwd=args.source_root.resolve(), env=child_env,
                    stdout=output, stderr=subprocess.STDOUT, text=True,
                )
                try:
                    if args.case == "acl":
                        coordinate_acl(process, directory, project, container, admin, password, user, secret)
                    else:
                        coordinate_outage(process, directory, project, container, port, admin, password,
                                          user, secret, collection, "zz_" + token)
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
                if line.startswith(("test result:", "thread '", "权限撤销后")) or test_name in line:
                    print(line, flush=True)
            passed = sum(line.startswith("test result: ok. 1 passed; 0 failed;")
                         for line in result.splitlines())
            if process.returncode or passed != 1:
                raise RuntimeError("精确 MongoDB 测试未通过：" + test_name)
        finally:
            project.cleanup()


if __name__ == "__main__":
    main()
