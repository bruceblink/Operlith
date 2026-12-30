"""私有 Engine 停启控制的离线检查，不连接 VM 或 Docker。"""

import json
import os
from pathlib import Path
import runpy
import stat
import tempfile
import unittest
from unittest.mock import Mock, patch

LAB = Path(__file__).resolve().parent
module = runpy.run_path(str(LAB / "daemon_control.py"))
Controller = module["DaemonControl"]
globals_ = Controller.stop_daemon.__globals__


class DaemonControlTests(unittest.TestCase):
    def test_private_control_files(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "request"
            module["replace_private"](path, "stop\n")
            self.assertEqual(stat.S_IMODE(path.stat().st_mode), 0o600)
            self.assertEqual(module["private_read"](path), "stop\n")
            module["replace_private"](path, "start\n")
            self.assertEqual(module["private_read"](path), "start\n")
            path.chmod(0o644)
            with self.assertRaises(RuntimeError):
                module["private_read"](path)
            path.unlink()
            path.symlink_to("missing")
            with self.assertRaises(RuntimeError):
                module["private_read"](path)

    def test_stop_requires_inactive_socket_and_same_boot(self):
        controller = Controller.__new__(Controller)
        controller.fixture = Mock(id="owned")
        controller.fixture.verify.return_value = "owned"
        controller.fixture.info.return_value = {"containers": 1}
        controller.initial = {"boot": "same"}
        controller.evidence = {}
        controller.needs_start = False
        controller.status, controller.guest = Mock(), Mock()
        controller.snapshot = Mock(return_value={"state": "inactive", "socket_state": "inactive",
                                                 "main_pid": 0, "boot": "same"})
        with patch.dict(globals_, ping=Mock(return_value=False)):
            controller.stop_daemon()
        self.assertTrue(controller.needs_start)
        self.assertTrue(controller.evidence["socket_unavailable"])
        controller.guest.assert_called_once_with("sudo", "-n", "systemctl", "stop", "docker.service", "docker.socket")
        controller.snapshot.return_value["boot"] = "different"
        with patch.dict(globals_, ping=Mock(return_value=False)), self.assertRaises(RuntimeError):
            controller.stop_daemon()

    def test_close_restores_after_failed_stop(self):
        controller = Controller.__new__(Controller)
        controller.thread = None
        controller.needs_start = True
        controller.guest = Mock()
        controller.fixture = Mock(engine="unused")
        with tempfile.TemporaryDirectory() as directory:
            controller.root = Path(directory) / "absent"
            with patch.dict(globals_, ping=Mock(return_value=True)):
                controller.close(Path(directory))
        controller.guest.assert_called_once_with("sudo", "-n", "systemctl", "start", "docker.socket", "docker.service")


if __name__ == "__main__":
    unittest.main()
