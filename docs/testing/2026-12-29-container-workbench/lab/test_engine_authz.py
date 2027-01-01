"""验证真实插件处理授权请求和控制文件的范围。"""

import http.client
import io
import json
from pathlib import Path
import socket
import tempfile
import threading
import unittest
from unittest.mock import patch

import engine_authz_plugin as plugin


class UnixConnection(http.client.HTTPConnection):
    def __init__(self, path):
        super().__init__("localhost", timeout=3)
        self.path = path

    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(self.timeout)
        self.sock.connect(str(self.path))


class AuthorizationTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(dir="/private/tmp" if Path("/private/tmp").exists() else "/tmp")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.patch = patch.object(plugin, "ROOT", self.root)
        self.patch.start()
        self.addCleanup(self.patch.stop)
        self.identifier = "a" * 64
        (self.root / "container-id").write_text(self.identifier + "\n")
        (self.root / "counts.json").write_text('{"allowed": 0, "denied": 0}')
        self.server = plugin.PluginServer(str(self.root / "plugin.sock"), plugin.PluginHandler)
        self.thread = threading.Thread(target=self.server.serve_forever)
        self.thread.start()
        self.addCleanup(self.stop_server)

    def stop_server(self):
        self.server.shutdown()
        self.thread.join()
        self.server.server_close()

    def post(self, endpoint, request):
        connection = UnixConnection(self.root / "plugin.sock")
        try:
            connection.request("POST", endpoint, json.dumps(request), {"Content-Type": "application/json"})
            response = connection.getresponse()
            self.assertEqual(response.status, 200)
            return json.loads(response.read())
        finally:
            connection.close()

    def request(self, method="GET", uri=None):
        return self.post("/AuthZPlugin.AuthZReq", {
            "RequestMethod": method,
            "RequestUri": uri or f"/v1.51/containers/{self.identifier}/json?size=0",
        })

    def test_activation_consumes_exact_body_before_reply(self):
        # 请求头与正文可以分开到达。回复前必须读完本次正文，不能读取下一段。
        handler = object.__new__(plugin.PluginHandler)
        handler.path = "/Plugin.Activate"
        handler.headers = {"Content-Length": "2"}
        handler.rfile = io.BytesIO(b"{}next")
        handler.wfile = io.BytesIO()
        handler.send_response = lambda status: self.assertEqual(
            (status, handler.rfile.tell()), (200, 2)
        )
        handler.send_header = lambda *_: None
        handler.end_headers = lambda: None
        handler.do_POST()
        self.assertEqual(handler.rfile.read(), b"next")
        self.assertEqual(json.loads(handler.wfile.getvalue()), {"Implements": ["authz"]})

    def test_policy_applies_only_to_bound_detail_request(self):
        self.assertEqual(self.post("/Plugin.Activate", {}), {"Implements": ["authz"]})
        self.assertTrue(self.request()["Allow"])
        plugin.set_policy("deny", self.identifier)
        self.assertFalse(self.request()["Allow"])
        self.assertTrue(self.request("POST")["Allow"])
        self.assertTrue(self.request(uri=f"/containers/{'b' * 64}/json")["Allow"])
        self.assertTrue(self.post("/AuthZPlugin.AuthZRes", {})["Allow"])
        plugin.set_policy("allow", self.identifier)
        self.assertTrue(self.request(uri=f"/containers/{self.identifier}/json")["Allow"])
        counts = json.loads((self.root / "counts.json").read_text())
        self.assertEqual(counts, {"allowed": 2, "denied": 1})

    def test_control_rejects_other_ids_and_actions(self):
        for action, identifier in (("deny", "b" * 64), ("allow", "a"), ("other", self.identifier)):
            with self.subTest(action=action, identifier=identifier):
                with self.assertRaises(ValueError):
                    plugin.set_policy(action, identifier)
        self.assertFalse((self.root / "denied-id").exists())


if __name__ == "__main__":
    unittest.main()
