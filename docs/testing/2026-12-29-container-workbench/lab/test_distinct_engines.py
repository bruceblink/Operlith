"""双 Engine 入口的离线路径和身份检查。"""

from pathlib import Path
import os
import runpy
import stat
from types import SimpleNamespace
import unittest
from unittest.mock import patch

LAB = Path(__file__).resolve().parent
entry = runpy.run_path(str(LAB / "run-distinct-engines.py"))
runner = entry["common"]
socket_path = entry["second_socket"]


class DistinctEngineTests(unittest.TestCase):
    def test_only_private_owned_socket_is_accepted(self):
        path = Path("/private/tmp/ol08vm.Test123/lima/engine-b/sock/docker.sock")
        directory = SimpleNamespace(st_mode=stat.S_IFDIR | 0o700, st_uid=os.getuid())
        sock = SimpleNamespace(st_mode=stat.S_IFSOCK | 0o600, st_uid=os.getuid())

        def metadata(item):
            return directory if item == path.parents[3] else sock

        with (patch.object(Path, "lstat", autospec=True, side_effect=metadata),
              patch.object(Path, "resolve", autospec=True, side_effect=lambda item, **_: item)):
            self.assertEqual(socket_path(str(path)), path)
            directory.st_mode = stat.S_IFDIR | 0o755
            with self.assertRaises(ValueError):
                socket_path(str(path))
            directory.st_mode = stat.S_IFDIR | 0o700
            sock.st_uid = os.getuid() + 1
            with self.assertRaises(ValueError):
                socket_path(str(path))
        for value in ("/var/run/docker.sock", "/private/tmp/ol08vm.Test123/../docker.sock",
                      "unix:///private/tmp/ol08vm.Test123/lima/engine-b/sock/docker.sock"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                socket_path(value)

    def test_info_requires_local_arm_linux_identity(self):
        fixture = runner["Fixture"](Path("/unused"), {"HOME": "/unused"})
        with patch.object(fixture, "docker", return_value="engine-id|linux|aarch64|29.10.1|0"):
            self.assertEqual(fixture.info()["containers"], 0)
        for response in ("|linux|aarch64|29.10.1|0", "id|linux|x86_64|29.10.1|0",
                         "id|linux|arm64|29.10.1|unknown"):
            with (self.subTest(response=response), patch.object(fixture, "docker", return_value=response),
                  self.assertRaises(RuntimeError)):
                fixture.info()


if __name__ == "__main__":
    unittest.main()
