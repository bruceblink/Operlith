"""仅供专属 C0 容器事件恢复测试。固定本地上游，只提供有限的只读接口。"""

import argparse
from contextlib import ExitStack, contextmanager
import http.client
import json
import os
from pathlib import Path
import queue
import re
import select
import signal
import socket
import socketserver
import stat
import tempfile
import threading
from http.server import BaseHTTPRequestHandler
from urllib.parse import parse_qsl, urlencode, urlsplit

from resource_proxy import ResourceAccess, discover_resources
from network_event_proxy import NetworkAccess, network_event, optional_network

PROJECT = "operlith-c0-stream-5372d56d"
NAME = "/operlith-c0-stream-5372d56d-stream-1"
LABELS = {
    "com.docker.compose.project": PROJECT,
    "com.docker.compose.service": "stream",
    "operlith.c0.fixture": "stream-5372d56d",
}
MODES = {"online", "offline", "denied", "mute", "disconnect", "list-error"}
MAX_RESPONSE = 4 * 1024 * 1024
MAX_EVENT = 64 * 1024


def private_directory(path):
    """控制目录必须已经存在，且不可经过符号链接。"""
    if not re.fullmatch(r"/private/tmp/operlith-c2-events\.[A-Za-z0-9]+", str(path)):
        raise ValueError("需要专属测试目录")
    info = path.lstat()
    if (
        path.resolve() != path
        or not stat.S_ISDIR(info.st_mode)
        or info.st_uid != os.getuid()
        or stat.S_IMODE(info.st_mode) != 0o700
    ):
        raise ValueError("测试目录必须由当前用户拥有且权限为 0700")


def matching_labels(labels):
    return isinstance(labels, dict) and all(labels.get(k) == v for k, v in LABELS.items())


def matching_detail(data, container_id):
    return (
        isinstance(data, dict)
        and data.get("Id") == container_id
        and data.get("Name") == NAME
        and isinstance(data.get("Config"), dict)
        and matching_labels(data["Config"].get("Labels"))
    )


def matching_summary(data, container_id):
    return (
        isinstance(data, dict)
        and data.get("Id") == container_id
        and NAME in (data.get("Names") or [])
        and matching_labels(data.get("Labels"))
    )


def matching_event(data, container_id):
    return (
        isinstance(data, dict)
        and data.get("Type") == "container"
        and isinstance(data.get("Actor"), dict)
        and data["Actor"].get("ID") == container_id
    )


def close_socket(sock):
    try:
        sock.shutdown(socket.SHUT_RDWR)
    except OSError:
        pass
    try:
        sock.close()
    except OSError:
        pass


@contextmanager
def upstream(engine, path, state=None, streaming=False, allow_missing=False):
    """路径由调用方构造。保留 socket 以便退出时中断阻塞读取。"""
    sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    response = None
    if state:
        state.track(sock)
    try:
        sock.settimeout(10)
        sock.connect(str(engine))
        sock.sendall(
            f"GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n".encode()
        )
        response = http.client.HTTPResponse(sock)
        response.begin()
        if response.status != 200 and not (allow_missing and response.status == 404):
            raise ValueError("上游请求未成功")
        if streaming:
            sock.settimeout(None)
        yield response, sock
    finally:
        if response:
            response.close()
        close_socket(sock)
        if state:
            state.untrack(sock)


def get_json(engine, path, state=None):
    with upstream(engine, path, state) as (response, _):
        body = response.read(MAX_RESPONSE + 1)
        if len(body) > MAX_RESPONSE:
            raise ValueError("响应超过上限")
        return json.loads(body)


def atomic_stats(path, values):
    fd, temporary = tempfile.mkstemp(prefix=".stats-", dir=path.parent)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as file:
            json.dump(values, file, sort_keys=True)
            file.write("\n")
        os.replace(temporary, path)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def read_mode(path):
    """拒绝链接、非普通文件、非本机所有者和过长内容。"""
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    try:
        info = os.fstat(fd)
        if (
            not stat.S_ISREG(info.st_mode)
            or info.st_uid != os.getuid()
            or stat.S_IMODE(info.st_mode) != 0o600
            or info.st_size > 32
        ):
            raise ValueError("模式文件权限无效")
        value = os.read(fd, 33).decode("ascii").strip()
        if value not in MODES:
            raise ValueError("模式无效")
        return value, (info.st_dev, info.st_ino, info.st_mtime_ns)
    finally:
        os.close(fd)


def ensure_mode(path):
    """首次创建私有 online 文件，已有文件必须通过相同校验。"""
    try:
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    except FileExistsError:
        read_mode(path)
        return
    with os.fdopen(fd, "w", encoding="ascii") as file:
        os.fchmod(file.fileno(), 0o600)
        file.write("online\n")


class State:
    def __init__(self, directory):
        self.directory = directory
        self.lock = threading.RLock()
        self.stop = threading.Event()
        self.sockets = set()
        self.mode_key = None
        self.epoch = 0
        self.values = {
            "mode": "online", "event_subscriptions": 0, "event_active": 0,
            "forwarded": 0, "dropped": 0, "list_requests": 0,
            "detail_requests": 0, "stats_requests": 0, "denied": 0, "offline_requests": 0,
            "offline_streams": 0, "list_errors": 0,
            "network_forwarded": 0,
        }
        self.refresh()
        with self.lock:
            self.save()

    def save(self):
        atomic_stats(self.directory / "stats.json", self.values)

    def refresh(self):
        with self.lock:
            try:
                mode, key = read_mode(self.directory / "mode")
            except (OSError, ValueError, UnicodeError):
                mode, key = "offline", "invalid"
            changed = mode != self.values["mode"] or key != self.mode_key
            if changed:
                previous_mode = self.values["mode"]
                self.values["mode"] = mode
                self.mode_key = key
                if mode == "disconnect":
                    self.epoch += 1
                if mode == "offline":
                    if previous_mode != "offline":
                        self.values["offline_streams"] += self.values["event_active"]
                    for sock in tuple(self.sockets):
                        close_socket(sock)
                self.save()
            return self.values["mode"], self.epoch

    def event_action(self, epoch):
        mode, current_epoch = self.refresh()
        if mode in ("offline", "denied") or current_epoch != epoch:
            return "stop"
        return "drop" if mode == "mute" else "forward"

    def increment(self, **changes):
        with self.lock:
            for key, delta in changes.items():
                self.values[key] += delta
            self.save()

    def track(self, sock):
        with self.lock:
            if self.stop.is_set():
                close_socket(sock)
                raise OSError("代理正在退出")
            self.sockets.add(sock)

    def untrack(self, sock):
        with self.lock:
            self.sockets.discard(sock)

    def shutdown(self):
        self.stop.set()
        with self.lock:
            for sock in tuple(self.sockets):
                close_socket(sock)

    def monitor(self):
        while not self.stop.wait(0.05):
            self.refresh()


def list_path(container_id):
    filters = json.dumps({"id": [container_id]}, separators=(",", ":"))
    return "/containers/json?" + urlencode({"all": "true", "filters": filters})


def events_path(container_id):
    filters = json.dumps(
        {"type": ["container"], "container": [container_id]}, separators=(",", ":")
    )
    return "/events?" + urlencode({"filters": filters})


def stats_path(container_id):
    return f"/containers/{container_id}/stats?stream=false&one-shot=true"


def stats_query_allowed(query):
    """只接受 Docker 的非流式单次采样参数。"""
    try:
        pairs = parse_qsl(query, keep_blank_values=True, strict_parsing=True, max_num_fields=2)
    except ValueError:
        return False
    if len(pairs) != 2 or len(dict(pairs)) != 2:
        return False
    values = dict(pairs)
    false_values = {"0", "f", "F", "false", "FALSE", "False"}
    true_values = {"1", "t", "T", "true", "TRUE", "True"}
    return values.get("stream") in false_values and values.get("one-shot") in true_values


def downstream_closed(sock):
    try:
        readable, _, _ = select.select([sock], [], [], 0)
        return bool(readable) and not sock.recv(1, socket.MSG_PEEK)
    except OSError:
        return True


def read_events(response, output, stopping, container_id, network_id=None):
    """后台读取解码后的 HTTP 行，队列有界。"""
    try:
        while not stopping.is_set():
            line = response.readline(MAX_EVENT + 1)
            if not line or len(line) > MAX_EVENT or not line.endswith(b"\n"):
                break
            try:
                event = json.loads(line)
                allowed = network_event(event, network_id) if network_id else matching_event(event, container_id)
            except (ValueError, TypeError):
                allowed = False
            if allowed and network_id:
                item = json.dumps({"Type": "network", "Actor": {"ID": network_id}}).encode() + b"\n"
            else:
                item = line if allowed else b""
            while not stopping.is_set():
                try:
                    output.put(item, timeout=0.05)
                    break
                except queue.Full:
                    pass
    except (OSError, http.client.HTTPException, ValueError):
        pass
    finally:
        while not stopping.is_set():
            try:
                output.put(None, timeout=0.05)
                break
            except queue.Full:
                pass


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_):
        pass

    def setup(self):
        super().setup()
        self.server.state.track(self.connection)

    def finish(self):
        try:
            super().finish()
        except OSError:
            pass
        finally:
            self.server.state.untrack(self.connection)

    def respond(self, status, body):
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)
        self.close_connection = True

    def reject(self, status=404):
        self.server.state.increment(denied=1)
        self.respond(status, b'{"message":"C2 test request rejected"}')

    def disconnect(self):
        self.close_connection = True
        close_socket(self.connection)

    def unsupported(self):
        self.reject(405)

    do_POST = do_PUT = do_DELETE = do_PATCH = do_HEAD = unsupported
    do_OPTIONS = do_CONNECT = do_TRACE = unsupported

    def do_GET(self):
        state = self.server.state
        try:
            url = urlsplit(self.path)
            if url.scheme or url.netloc or url.fragment:
                self.reject()
                return
            path = re.sub(r"^/v[0-9]+\.[0-9]+(?=/)", "", url.path)
            detail = f"/containers/{self.server.container_id}/json"
            stats = f"/containers/{self.server.container_id}/stats"
            resources = getattr(self.server, "resources", None)
            network = getattr(self.server, "network", None)
            if not isinstance(network, NetworkAccess):
                network = None
            network_route = network.route(path, url.query) if network else None
            route = resources.route(path, url.query) if isinstance(resources, ResourceAccess) else None
            if network and path == "/networks":
                route = None
            if path not in ("/version", "/containers/json", detail, stats, "/events") and not route and not network_route:
                self.reject()
                return
            if path == stats and not stats_query_allowed(url.query):
                self.reject()
                return
            if path == "/containers/json":
                state.increment(list_requests=1)
            elif path == detail:
                state.increment(detail_requests=1)
            elif path == stats:
                state.increment(stats_requests=1)
            elif network_route or route:
                listing = network_route == "list" if network_route else route.listing
                state.increment(**{"list_requests" if listing else "detail_requests": 1})
            mode, epoch = state.refresh()
            if mode == "offline":
                state.increment(offline_requests=1)
                self.disconnect()
                return
            if mode == "list-error" and path == "/containers/json":
                state.increment(list_errors=1)
                self.respond(599, b'{"message":"C2 synthetic unclassified response"}')
                return
            if path == "/events":
                if mode == "denied":
                    self.reject(403)
                else:
                    self.events(epoch)
                return
            if network_route:
                self.read_network(network, network_route)
                return
            if route:
                self.read_extra_resource(resources, route)
                return
            self.read_resource(path)
        except (OSError, ValueError, TypeError, http.client.HTTPException):
            self.disconnect()

    def read_resource(self, path):
        server = self.server
        if path == "/containers/json":
            data = get_json(server.engine, list_path(server.container_id), server.state)
            if not isinstance(data, list):
                raise ValueError("列表格式错误")
            data = [item for item in data if matching_summary(item, server.container_id)]
        elif path == "/version":
            data = get_json(server.engine, "/version", server.state)
        elif path == f"/containers/{server.container_id}/stats":
            data = get_json(server.engine, stats_path(server.container_id), server.state)
            if not isinstance(data, dict) or data.get("id") != server.container_id:
                raise ValueError("指标容器身份不匹配")
        else:
            data = get_json(server.engine, path, server.state)
            if not matching_detail(data, server.container_id):
                raise ValueError("容器身份不匹配")
        if server.state.refresh()[0] == "offline":
            self.disconnect()
            return
        self.respond(200, json.dumps(data, separators=(",", ":")).encode())

    def read_extra_resource(self, resources, route):
        server = self.server
        detail = get_json(server.engine, f"/containers/{server.container_id}/json", server.state)
        if (not matching_detail(detail, server.container_id)
            or discover_resources(detail, server.container_id, PROJECT) != resources):
            raise ValueError("专属资源关联已变化")
        data = get_json(server.engine, route.upstream, server.state)
        data = resources.project(route, data)
        if server.state.refresh()[0] == "offline":
            self.disconnect()
            return
        self.respond(200, json.dumps(data, separators=(",", ":")).encode())

    def read_network(self, network, route):
        server = self.server
        data = network.read(upstream, get_json, MAX_RESPONSE, server.engine, server.state, route)
        if server.state.refresh()[0] == "offline":
            self.disconnect()
            return
        if data is None:
            self.respond(404, b'{"message":"network not found"}')
        else:
            self.respond(200, json.dumps(data, separators=(",", ":")).encode())

    def events(self, epoch):
        server = self.server
        state = server.state
        stopping = threading.Event()
        output = queue.Queue(maxsize=64)
        with ExitStack() as stack:
            sources = [(events_path(server.container_id), None)]
            if server.network:
                sources.append((server.network.events_path(), server.network.network_id))
            streams = [
                (*stack.enter_context(upstream(server.engine, path, state, True)), network_id)
                for path, network_id in sources
            ]
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Connection", "close")
            self.end_headers()
            self.wfile.flush()
            self.close_connection = True
            state.increment(event_subscriptions=1, event_active=1)
            readers = []
            for response, _, network_id in streams:
                reader = threading.Thread(
                    target=read_events, args=(response, output, stopping, server.container_id, network_id),
                    daemon=True,
                )
                reader.start()
                readers.append(reader)
            try:
                while not state.stop.is_set():
                    if state.event_action(epoch) == "stop":
                        break
                    if downstream_closed(self.connection):
                        break
                    try:
                        line = output.get(timeout=0.05)
                    except queue.Empty:
                        continue
                    # 等待队列期间模式可能已变化，转发前再次核对。
                    action = state.event_action(epoch)
                    if action == "stop":
                        break
                    if line is None:
                        break
                    if not line or action == "drop":
                        state.increment(dropped=1)
                        continue
                    self.connection.settimeout(2)
                    self.wfile.write(line)
                    self.wfile.flush()
                    if server.network and network_event(json.loads(line), server.network.network_id):
                        state.increment(forwarded=1, network_forwarded=1)
                    else:
                        state.increment(forwarded=1)
            finally:
                stopping.set()
                # HTTPResponse 由读取线程使用；先中断上游再等待它退出。
                for _, sock, _ in streams:
                    close_socket(sock)
                for reader in readers:
                    reader.join(timeout=1)
                state.increment(event_active=-1)


class Server(socketserver.ThreadingUnixStreamServer):
    daemon_threads = True
    block_on_close = False

    def handle_error(self, _request, _client_address):
        # 不记录请求路径、响应或上游异常内容。
        pass


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("container_id")
    parser.add_argument("--network-id")
    args = parser.parse_args()
    directory, container_id = args.directory, args.container_id
    try:
        private_directory(directory)
        if not re.fullmatch(r"[0-9a-f]{64}", container_id):
            raise ValueError("需要完整的小写容器 ID")
        endpoint = directory / "engine.sock"
        if os.path.lexists(endpoint):
            raise ValueError("测试 socket 已存在")
        home = os.environ.get("HOME", "")
        if not home.startswith("/") or any(char in home for char in "\n\r\0"):
            raise ValueError("HOME 无效")
        engine = Path(home) / ".docker/run/docker.sock"
        detail = get_json(engine, f"/containers/{container_id}/json")
        if not matching_detail(detail, container_id):
            raise ValueError("C0 容器身份不匹配")
        network = NetworkAccess(args.network_id) if args.network_id else None
        if network:
            network.project_detail(optional_network(upstream, MAX_RESPONSE, engine, network.network_id, None))
        ensure_mode(directory / "mode")
    except (OSError, ValueError, TypeError, http.client.HTTPException):
        parser.error("私有目录、固定本地引擎或 C0 容器身份核对失败")

    state = State(directory)
    previous_umask = os.umask(0o077)
    inode = None
    try:
        with Server(str(endpoint), Handler) as server:
            inode = endpoint.lstat().st_ino
            endpoint.chmod(0o600)
            server.state, server.engine, server.container_id = state, engine, container_id
            server.resources = discover_resources(detail, container_id, PROJECT)
            server.network = network
            server.timeout = 0.1
            signal.signal(signal.SIGTERM, lambda *_: state.stop.set())
            monitor = threading.Thread(target=state.monitor, daemon=True)
            monitor.start()
            print("C2 专属只读事件代理已启动", flush=True)
            try:
                while not state.stop.is_set():
                    server.handle_request()
            except KeyboardInterrupt:
                pass
            finally:
                state.shutdown()
                monitor.join(timeout=1)
    finally:
        os.umask(previous_umask)
        if inode is not None:
            try:
                info = endpoint.lstat()
                if stat.S_ISSOCK(info.st_mode) and info.st_ino == inode:
                    endpoint.unlink()
            except FileNotFoundError:
                pass


if __name__ == "__main__":
    main()
