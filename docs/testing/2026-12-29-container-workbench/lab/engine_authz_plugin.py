#!/usr/bin/env python3
"""仅在隔离 Engine 内运行的 Docker 授权插件及策略控制程序。"""

from http.server import BaseHTTPRequestHandler
import json
import os
from pathlib import Path
import re
import socketserver
import sys

ROOT = Path("/run/operlith-engine-authz")
IDENTIFIER = re.compile(r"[a-f0-9]{64}")
DETAIL = re.compile(r"/(?:v[0-9]+\.[0-9]+/)?containers/([a-f0-9]{64})/json")


def write_json(path, data):
    write_text(path, json.dumps(data) + "\n")


def write_text(path, value):
    temporary = path.with_suffix(".tmp")
    temporary.write_text(value, encoding="utf8")
    temporary.chmod(0o600)
    temporary.replace(path)


def set_policy(action, identifier):
    if action not in ("deny", "allow") or not IDENTIFIER.fullmatch(identifier):
        raise ValueError("无效策略请求")
    if (ROOT / "container-id").read_text(encoding="utf8").strip() != identifier:
        raise ValueError("容器身份与绑定目标不符")
    policy = ROOT / "denied-id"
    if policy.exists() and policy.read_text(encoding="utf8").strip() != identifier:
        raise ValueError("现有策略目标不符")
    if action == "deny":
        write_text(policy, identifier + "\n")
    else:
        policy.unlink(missing_ok=True)


def authorize(request):
    match = DETAIL.fullmatch(request.get("RequestUri", "").split("?", 1)[0])
    if request.get("RequestMethod") != "GET" or not match:
        return None
    bound = ROOT / "container-id"
    if not bound.exists() or match[1] != bound.read_text(encoding="utf8").strip():
        return None
    try:
        return (ROOT / "denied-id").read_text(encoding="utf8").strip() == match[1]
    except FileNotFoundError:
        return False


class PluginHandler(BaseHTTPRequestHandler):
    def log_message(self, _format, *_args):
        pass

    def read_body(self):
        length = int(self.headers.get("Content-Length", "0"))
        if not 0 <= length <= 1024 * 1024:
            raise ValueError("请求长度无效")
        body = self.rfile.read(length)
        if len(body) != length:
            raise ValueError("请求正文不完整")
        return body

    def do_POST(self):
        if self.path == "/Plugin.Activate":
            # 激活请求可能带空对象。先读取正文，避免客户端仍在发送时关闭套接字。
            try:
                self.read_body()
            except (ValueError, OSError):
                self.send_error(400)
                return
            response = {"Implements": ["authz"]}
        elif self.path in ("/AuthZPlugin.AuthZReq", "/AuthZPlugin.AuthZRes"):
            try:
                request = json.loads(self.read_body())
                denied = authorize(request) if self.path.endswith("AuthZReq") else None
                if denied is not None:
                    counters = ROOT / "counts.json"
                    counts = json.loads(counters.read_text(encoding="utf8"))
                    counts["denied" if denied else "allowed"] += 1
                    write_json(counters, counts)
                response = {"Allow": not denied}
                if denied:
                    response["Msg"] = "专属容器详情读取已由测试策略拒绝"
            except (ValueError, OSError, TypeError, AttributeError):
                response = {"Allow": False, "Err": "测试授权插件处理失败"}
        else:
            self.send_error(404)
            return
        body = json.dumps(response).encode("utf8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


class PluginServer(socketserver.UnixStreamServer):
    allow_reuse_address = True


def serve():
    socket_path = ROOT / "plugin.sock"
    socket_path.unlink(missing_ok=True)
    with PluginServer(str(socket_path), PluginHandler) as server:
        os.chmod(socket_path, 0o600)
        server.serve_forever()


if __name__ == "__main__":
    if Path(sys.argv[0]).name == "set-detail-policy":
        if len(sys.argv) != 3:
            raise SystemExit("需要操作和完整容器 ID")
        set_policy(sys.argv[1], sys.argv[2])
    else:
        serve()
