"""仅供本地 C0 原生界面测试。限制访问固定 Compose 项目的 api 容器。"""

import argparse
import http.client
import json
import os
from pathlib import Path
import re
import signal
import socket
import socketserver
import stat
from http.server import BaseHTTPRequestHandler
from urllib.parse import parse_qs, urlencode, urlsplit


PROJECT = "operlith-c0-5372d56d"
ENGINE = Path.home() / ".docker/run/docker.sock"
MAX_BYTES = 4 * 1024 * 1024
ID = r"[0-9a-f]{64}"


class UnixHTTPConnection(http.client.HTTPConnection):
    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(self.timeout)
        self.sock.connect(str(ENGINE))


def engine_get(path):
    """只接受脚本构造的请求路径。始终使用固定的 GET 和本地 socket。"""
    connection = UnixHTTPConnection("localhost", timeout=10)
    try:
        connection.request("GET", path, headers={"Accept": "application/json"})
        response = connection.getresponse()
        if response.status != 200:
            raise ValueError("本地测试引擎拒绝请求")
        data = response.read(MAX_BYTES + 1)
        if len(data) > MAX_BYTES:
            raise ValueError("测试响应超过上限")
        return data
    finally:
        connection.close()


def test_containers():
    labels = [
        f"com.docker.compose.project={PROJECT}",
        "com.docker.compose.service=api",
    ]
    query = urlencode({"all": "true", "filters": json.dumps({"label": labels})})
    result = json.loads(engine_get("/containers/json?" + query))
    if not isinstance(result, list):
        raise ValueError("容器列表格式错误")
    permitted = []
    for item in result:
        labels = item.get("Labels") or {}
        if (
            re.fullmatch(ID, item.get("Id", ""))
            and labels.get("com.docker.compose.project") == PROJECT
            and labels.get("com.docker.compose.service") == "api"
        ):
            permitted.append(item)
    return permitted


def allowed_id(container_id):
    return any(item["Id"] == container_id for item in test_containers())


def boolean(query, name, default=False):
    values = query.get(name, [str(default).lower()])
    if len(values) != 1 or values[0].lower() not in ("true", "false", "1", "0"):
        raise ValueError("参数格式错误")
    return values[0].lower() in ("true", "1")


def log_path(container_id, query):
    if set(query) - {"stdout", "stderr", "timestamps", "tail", "follow", "since", "until"}:
        raise ValueError("不支持的日志参数")
    if any(query.get(name, ["0"]) != ["0"] for name in ("since", "until")):
        raise ValueError("不支持时间范围参数")
    if boolean(query, "follow"):
        raise ValueError("持续读取未开放")
    tail = query.get("tail", ["100"])
    if len(tail) != 1 or not re.fullmatch(r"[0-9]{1,3}", tail[0]):
        raise ValueError("必须指定有限日志行数")
    if not 1 <= int(tail[0]) <= 500:
        raise ValueError("日志行数超出范围")
    options = {
        "stdout": str(boolean(query, "stdout")).lower(),
        "stderr": str(boolean(query, "stderr")).lower(),
        "timestamps": str(boolean(query, "timestamps")).lower(),
        "follow": "false",
        "tail": tail[0],
    }
    return f"/containers/{container_id}/logs?" + urlencode(options)


def stats_path(container_id, query):
    if set(query) - {"stream", "one-shot", "one_shot"}:
        raise ValueError("不支持的指标参数")
    if boolean(query, "stream", True) or not (
        boolean(query, "one-shot") or boolean(query, "one_shot")
    ):
        raise ValueError("仅支持单次指标")
    return f"/containers/{container_id}/stats?stream=false&one-shot=true"


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def respond(self, status, data, content_type="application/json"):
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        try:
            url = urlsplit(self.path)
            if url.scheme or url.netloc or url.fragment:
                raise ValueError("路径格式错误")
            path = re.sub(r"^/v[0-9]+\.[0-9]+(?=/)", "", url.path)
            query = parse_qs(url.query, keep_blank_values=True, max_num_fields=12)
            if path == "/version":
                data = engine_get("/version")
            elif path == "/info":
                data = json.dumps({
                    "Name": "C0 隔离测试",
                    "Containers": len(test_containers()),
                }).encode()
            elif path == "/containers/json":
                data = json.dumps(test_containers()).encode()
            elif path in ("/images/json", "/networks"):
                data = b"[]"
            elif path == "/volumes":
                data = b'{"Volumes":[],"Warnings":[]}'
            else:
                match = re.fullmatch(rf"/containers/({ID})/(json|logs|stats)", path)
                if not match or not allowed_id(match[1]):
                    self.respond(404, b'{"message":"Not available in C0 test"}')
                    return
                container_id, action = match.groups()
                if action == "json":
                    if query:
                        raise ValueError("不支持的详情参数")
                    target = f"/containers/{container_id}/json"
                elif action == "logs":
                    target = log_path(container_id, query)
                else:
                    target = stats_path(container_id, query)
                data = engine_get(target)
                if action == "logs":
                    self.respond(200, data, "application/vnd.docker.raw-stream")
                    return
            self.respond(200, data)
        except (ValueError, OSError, http.client.HTTPException, TypeError, KeyError):
            self.respond(400, b'{"message":"C0 test request unavailable or rejected"}')


class Server(socketserver.ThreadingUnixStreamServer):
    daemon_threads = True


def stop_server(*_):
    raise SystemExit


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("socket_path", type=Path, help="私有目录中尚不存在的 socket 路径")
    args = parser.parse_args()
    path = args.socket_path.absolute()
    parent = path.parent
    info = parent.stat()
    if (
        parent.resolve() != parent
        or not stat.S_ISDIR(info.st_mode)
        or info.st_uid != os.getuid()
        or stat.S_IMODE(info.st_mode) & 0o077
        or os.path.lexists(path)
    ):
        parser.error("需要当前用户拥有的私有目录及尚不存在的 socket 路径")
    previous_umask = os.umask(0o077)
    socket_inode = None
    signal.signal(signal.SIGTERM, stop_server)
    try:
        with Server(str(path), Handler) as server:
            socket_inode = path.stat().st_ino
            print(f"C0 只读测试 socket 已启动 {path}", flush=True)
            try:
                server.serve_forever()
            except KeyboardInterrupt:
                pass
    finally:
        os.umask(previous_umask)
        if socket_inode is not None and path.is_socket() and path.stat().st_ino == socket_inode:
            path.unlink()


if __name__ == "__main__":
    main()
