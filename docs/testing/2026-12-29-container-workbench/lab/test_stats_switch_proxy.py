"""专属代理的离线身份与取消检查。"""

import json
from pathlib import Path
import socket
import tempfile
import threading
import unittest
from unittest.mock import patch

import stats_switch_proxy as proxy


class ProxyTests(unittest.TestCase):
    def test_identity_requires_exact_project_service_and_image(self):
        identifier = "a" * 64
        project, token = "operlith-stats-switch-0123456789abcdef", "0123456789abcdef"
        data = {"Id": identifier, "Name": f"/{project}-a-1", "Image": proxy.IMAGE,
                "State": {"Running": True, "Paused": False}, "Mounts": [],
                "HostConfig": {"NetworkMode": "none"},
                "Config": {"Labels": {"com.docker.compose.project": project,
                                     "com.docker.compose.service": "a", "operlith.stats-switch": token}}}
        with patch.object(proxy, "get_json", return_value=data):
            proxy.verify_container(Path("/unused"), identifier, project, "a", token)
            with self.assertRaises(ValueError):
                proxy.verify_container(Path("/unused"), identifier, project, "b", token)
            with self.assertRaises(ValueError):
                proxy.verify_container(Path("/unused"), identifier, project, "a", "wrong")
            data["Mounts"] = [{"Type": "bind"}]
            with self.assertRaises(ValueError):
                proxy.verify_container(Path("/unused"), identifier, project, "a", token)

    def test_held_response_observes_client_disconnect(self):
        with tempfile.TemporaryDirectory() as directory:
            state = proxy.State(Path(directory))
            state.update(a_requests=1)
            client, server = socket.socketpair()
            handler = proxy.Handler.__new__(proxy.Handler)
            handler.connection = server
            handler.server = type("Server", (), {"state": state, "a": "a"})()
            worker = threading.Thread(target=handler.statistics, args=("a", {}))
            worker.start()
            try:
                client.close()
                worker.join(timeout=2)
                self.assertFalse(worker.is_alive())
                stats = json.loads((Path(directory) / "stats.json").read_text())
                self.assertEqual(stats["a_cancelled"], 1)
                self.assertEqual(stats["active"], 0)
                self.assertEqual(stats["a_sent"], 0)
            finally:
                client.close()
                server.close()


if __name__ == "__main__":
    unittest.main()
