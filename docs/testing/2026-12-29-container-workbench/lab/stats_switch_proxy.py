"""仅转发两个专属容器的只读请求，并有界挂起 A 的第二份指标。"""

import argparse
import json
import os
from pathlib import Path
import re
import select
import signal
import socket
import socketserver
import stat
import threading
import time
from http.server import BaseHTTPRequestHandler
from urllib.parse import urlencode, urlsplit

from event_proxy import MAX_RESPONSE, atomic_stats, get_json, upstream

IMAGE = "sha256:d9e853e87e55526f6b2917df91a2115c36dd7c696a35be12163d44e6e2a4b6bc"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def private_directory(directory):
    info = directory.lstat()
    require(directory.resolve() == directory and directory.parent == Path("/private/tmp")
            and re.fullmatch(r"operlith-stats-switch\.[A-Za-z0-9]+", directory.name)
            and stat.S_ISDIR(info.st_mode) and info.st_uid == os.getuid()
            and stat.S_IMODE(info.st_mode) == 0o700, "专属目录无效")


def verify_container(engine, identifier, project, service, token):
    require(re.fullmatch(r"[0-9a-f]{64}", identifier), "容器 ID 无效")
    data = get_json(engine, f"/containers/{identifier}/json")
    labels = data["Config"]["Labels"]
    host = data["HostConfig"]
    require(data["Id"] == identifier and data["Name"] == f"/{project}-{service}-1"
            and data["Image"] == IMAGE and data["State"]["Running"]
            and not data["State"]["Paused"] and labels.get("com.docker.compose.project") == project
            and labels.get("com.docker.compose.service") == service
            and labels.get("operlith.stats-switch") == token
            and host["NetworkMode"] == "none" and not host.get("PortBindings")
            and not host.get("Privileged") and not host.get("PublishAllPorts") and not data["Mounts"],
            "专属容器身份不匹配")


class State:
    def __init__(self, directory):
        self.directory = directory
        self.lock = threading.Lock()
        self.values = dict(a_requests=0, b_requests=0, held=0, a_cancelled=0,
                           a_sent=0, expired=0, active=0, events=0, rejected=0)
        atomic_stats(directory / "stats.json", self.values)

    def update(self, **increments):
        with self.lock:
            for key, value in increments.items():
                self.values[key] += value
            atomic_stats(self.directory / "stats.json", self.values)
            return dict(self.values)


class Server(socketserver.ThreadingMixIn, socketserver.UnixStreamServer):
    daemon_threads = True


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_args):
        pass

    def respond(self, status, body):
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)
        self.wfile.flush()
        self.close_connection = True

    def reject(self):
        self.server.state.update(rejected=1)
        self.respond(403, b'{"message":"test route rejected"}')

    def do_POST(self):
        self.reject()

    do_PUT = do_DELETE = do_PATCH = do_HEAD = do_OPTIONS = do_POST

    def do_GET(self):
        url = urlsplit(self.path)
        path = re.sub(r"^/v[0-9]+\.[0-9]+(?=/)", "", url.path)
        if url.scheme or url.netloc or url.fragment:
            self.reject()
            return
        try:
            if path == "/version" and not url.query:
                result = get_json(self.server.engine, "/version")
            elif path == "/containers/json":
                filters = json.dumps({"id": list(self.server.ids)}, separators=(",", ":"))
                result = get_json(self.server.engine, "/containers/json?" + urlencode({"all": "true", "filters": filters}))
                result = [item for item in result if item.get("Id") in self.server.ids
                          and self.server.names[item["Id"]] in (item.get("Names") or [])]
            elif path == "/events":
                self.events()
                return
            else:
                match = re.fullmatch(r"/containers/([0-9a-f]{64})/(json|stats)", path)
                if not match or match[1] not in self.server.ids:
                    self.reject()
                    return
                identifier, kind = match.groups()
                if kind == "json":
                    result = get_json(self.server.engine, path)
                    require(result.get("Id") == identifier and result.get("Name") == self.server.names[identifier], "详情身份不匹配")
                else:
                    from event_proxy import stats_query_allowed
                    if not stats_query_allowed(url.query):
                        self.reject()
                        return
                    result = get_json(self.server.engine, f"/containers/{identifier}/stats?stream=false&one-shot=true")
                    require(result.get("id") == identifier, "指标身份不匹配")
                    self.statistics(identifier, result)
                    return
            self.respond(200, json.dumps(result, separators=(",", ":")).encode())
        except (OSError, ValueError, KeyError):
            self.close_connection = True

    def statistics(self, identifier, result):
        state = self.server.state
        if identifier == self.server.a:
            counts = state.update(a_requests=1)
            if counts["a_requests"] == 2:
                state.update(held=1, active=1)
                try:
                    deadline = time.monotonic() + 12
                    while time.monotonic() < deadline:
                        readable, _, _ = select.select([self.connection], [], [], 0.02)
                        if readable and not self.connection.recv(1, socket.MSG_PEEK):
                            state.update(a_cancelled=1)
                            return
                        if (state.directory / "release").exists():
                            self.respond(200, json.dumps(result, separators=(",", ":")).encode())
                            state.update(a_sent=1)
                            return
                    state.update(expired=1)
                except OSError:
                    state.update(a_cancelled=1)
                finally:
                    state.update(active=-1)
                return
        else:
            state.update(b_requests=1)
        self.respond(200, json.dumps(result, separators=(",", ":")).encode())

    def events(self):
        filters = json.dumps({"type": ["container"], "container": list(self.server.ids)}, separators=(",", ":"))
        path = "/events?" + urlencode({"filters": filters})
        with upstream(self.server.engine, path, streaming=True) as (response, upstream_socket):
            self.send_response(200)
            self.send_header("Transfer-Encoding", "chunked")
            self.end_headers()
            self.close_connection = True
            self.server.state.update(events=1)
            try:
                while True:
                    ready, _, _ = select.select([self.connection, upstream_socket], [], [], 0.1)
                    if self.connection in ready and not self.connection.recv(1, socket.MSG_PEEK):
                        break
                    if upstream_socket not in ready:
                        continue
                    line = response.readline(MAX_RESPONSE + 1)
                    if not line or len(line) > MAX_RESPONSE:
                        break
                    event = json.loads(line)
                    if event.get("Type") == "container" and (event.get("Actor") or {}).get("ID") in self.server.ids:
                        self.wfile.write(f"{len(line):x}\r\n".encode() + line + b"\r\n")
                        self.wfile.flush()
            except (OSError, ValueError):
                pass
            finally:
                self.server.state.update(events=-1)


def main():
    parser = argparse.ArgumentParser()
    for name in ("directory", "project", "token", "a", "b"):
        parser.add_argument(name)
    args = parser.parse_args()
    directory = Path(args.directory)
    private_directory(directory)
    require(re.fullmatch(r"operlith-stats-switch-[a-f0-9]{16}", args.project)
            and re.fullmatch(r"[a-f0-9]{16}", args.token) and args.a != args.b, "项目身份无效")
    engine = Path.home() / ".docker/run/docker.sock"
    require(stat.S_ISSOCK(engine.stat().st_mode), "本机 Docker socket 不存在")
    for service in ("a", "b"):
        verify_container(engine, getattr(args, service), args.project, service, args.token)
    path = directory / "engine.sock"
    require(not path.exists(), "代理 socket 已存在")
    with Server(str(path), Handler) as server:
        path.chmod(0o600)
        server.engine, server.a = engine, args.a
        server.ids = (args.a, args.b)
        server.names = {getattr(args, service): f"/{args.project}-{service}-1" for service in ("a", "b")}
        server.state = State(directory)
        signal.signal(signal.SIGTERM, lambda *_: (_ for _ in ()).throw(KeyboardInterrupt()))
        try:
            server.serve_forever(poll_interval=0.1)
        except KeyboardInterrupt:
            pass
    path.unlink(missing_ok=True)


if __name__ == "__main__":
    main()
