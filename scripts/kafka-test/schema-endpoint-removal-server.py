"""仅供专属 Compose 测试使用的 Schema Registry HTTP 响应。"""

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import threading


LOCK = threading.Lock()
RELEASE = threading.Event()
FIXTURE = "operlith-schema-endpoint-removal"
STATE = {"fixture": FIXTURE, "subjects": 0,
         "details": 0, "waiting": False, "finished": False, "released": False}


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, *_args):
        pass

    def respond(self, status, value):
        body = json.dumps(value, separators=(",", ":")).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        try:
            self.wfile.write(body)
            self.wfile.flush()
        except (BrokenPipeError, ConnectionResetError):
            pass

    def do_GET(self):
        if self.path == "/health":
            self.respond(200, {"status": "healthy"})
        elif self.path == "/_test/status":
            with LOCK:
                state = dict(STATE)
            self.respond(200, state)
        elif self.path == "/subjects":
            with LOCK:
                STATE["subjects"] += 1
                count = STATE["subjects"]
                if count == 2:
                    STATE["waiting"] = True
            if count == 2:
                released = RELEASE.wait(4)
                self.respond(200 if released else 504, ["orders-value"])
                with LOCK:
                    STATE["waiting"] = False
                    STATE["finished"] = True
            else:
                self.respond(200 if count == 1 else 409, ["orders-value"])
        elif self.path in ("/subjects/orders-value/versions",
                           "/subjects/orders-value/versions/1"):
            with LOCK:
                STATE["details"] += 1
            if self.path.endswith("/1"):
                self.respond(200, {"subject": "orders-value", "version": 1, "id": 1,
                                   "schemaType": "JSON", "schema": '{"type":"object"}'})
            else:
                self.respond(200, [1])
        else:
            self.respond(404, {})

    def do_POST(self):
        if self.path != "/_test/release":
            self.respond(404, {})
            return
        with LOCK:
            allowed = STATE["waiting"] and not STATE["released"]
            if allowed:
                STATE["released"] = True
                RELEASE.set()
        self.respond(200 if allowed else 409, {"fixture": FIXTURE, "released": allowed})


if __name__ == "__main__":
    ThreadingHTTPServer(("0.0.0.0", 8080), Handler).serve_forever()
