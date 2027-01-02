"""检查专属事件暂存、顺序和有界重放。"""

import io
import json
from pathlib import Path
import socket
import tempfile
import threading
import unittest
from unittest.mock import patch

import event_proxy
from replay_proxy import EventWriter, FRAMES, MAX_BATCH_BYTES, ReplayState, replay, trigger

ID = "a" * 64


def event(action, identifier=ID):
    return (json.dumps({"Type": "container", "Action": action, "Actor": {"ID": identifier}})
            + "\n").encode()


class ReplayTests(unittest.TestCase):
    def setUp(self):
        self.modes = patch.object(event_proxy, "MODES", event_proxy.MODES | {"hold"})
        self.modes.start()
        self.temp = tempfile.TemporaryDirectory()
        self.root = Path(self.temp.name)
        for name, value in (("mode", "hold"), ("replay", "idle")):
            path = self.root / name
            path.write_text(value, encoding="ascii")
            path.chmod(0o600)
        self.state = ReplayState(self.root)

    def tearDown(self):
        self.temp.cleanup()
        self.modes.stop()

    def capture(self):
        output = io.BytesIO()
        writer = EventWriter(output, self.state, ID)
        writer.write(event("pause"))
        self.state.increment(forwarded=1)
        writer.write(event("unpause"))
        self.state.increment(forwarded=1)
        return output

    def test_only_verified_unpause_is_withheld(self):
        output = io.BytesIO()
        writer = EventWriter(output, self.state, ID)
        writer.write(event("pause", "b" * 64))
        self.assertEqual(self.state.values["replay_captured"], 0)
        writer.write(event("pause"))
        self.state.increment(forwarded=1)
        writer.write(event("unpause", "b" * 64))
        writer.write(event("unpause"))
        self.state.increment(forwarded=1)
        self.assertEqual(output.getvalue(), event("pause", "b" * 64) + event("pause")
                         + event("unpause", "b" * 64))
        self.assertEqual(self.state.values["forwarded"], 1)
        self.assertEqual(self.state.values["captured_unpause"], 1)
        self.assertEqual(self.state.values["replay_captured"], 2)

    def test_replay_is_ordered_bounded_and_counted_once(self):
        self.capture()
        self.state.increment(held=1)
        (self.root / "replay").write_text("run", encoding="ascii")
        output = io.BytesIO()
        writer = EventWriter(output, self.state, ID)
        sizes = []
        original = writer.batch

        def batch(data):
            sizes.append(len(data))
            original(data)

        with (patch.object(writer, "batch", side_effect=batch),
              patch.object(event_proxy, "downstream_closed", return_value=False)):
            replay(writer, self.state, threading.Event(), object())
        self.assertTrue(output.getvalue() == (event("unpause") + event("pause")) * (FRAMES // 2))
        self.assertTrue(all(size <= MAX_BATCH_BYTES for size in sizes))
        self.assertEqual(self.state.values["replayed"], FRAMES)
        self.assertEqual(self.state.values["replay_done"], 1)
        self.assertEqual(self.state.values["replay_failed"], 0)
        self.assertIsNone(self.state.claim())

    def test_incomplete_pause_cannot_seed_replay_after_disconnect(self):
        output = io.BytesIO()
        writer = EventWriter(output, self.state, ID)
        for result in (None, 0, 32):
            with self.subTest(result=result), patch.object(output, "write", return_value=result):
                with self.assertRaises(OSError):
                    writer.write(event("pause"))
                saved = json.loads((self.root / "stats.json").read_bytes())
                self.assertEqual(saved["replay_captured"], 0)
                self.assertEqual(saved["forwarded"], 0)
                self.assertEqual(self.state.frames, [])
        self.capture()
        saved = json.loads((self.root / "stats.json").read_bytes())
        self.assertEqual(saved["replay_captured"], 2)
        self.assertEqual(saved["forwarded"], 1)

    def test_partial_socket_write_never_counts_a_complete_batch(self):
        self.capture()
        self.state.increment(held=1)
        (self.root / "replay").write_text("run", encoding="ascii")
        sender, receiver = socket.socketpair()
        with sender, receiver, sender.makefile("wb", buffering=0) as output:
            # 固定首批只写半帧，不依赖各系统对发送缓冲区大小的取整规则。
            sender.settimeout(2)
            receiver.settimeout(2)
            write = output.write
            with patch.object(output, "write", side_effect=lambda data: write(data[:32])) as short:
                replay(EventWriter(output, self.state, ID), self.state, threading.Event(), sender)
                short.assert_called_once()
            sender.shutdown(socket.SHUT_WR)
            received = b"".join(iter(lambda: receiver.recv(8192), b""))
        batch = (event("unpause") + event("pause")) * 256
        self.assertEqual(received, batch[:32])
        self.assertEqual(self.state.values["replayed"], 0)
        self.assertEqual(self.state.values["replay_done"], 0)
        self.assertEqual(self.state.values["replay_failed"], 1)

    def test_invalid_trigger_and_missing_pair_fail_closed(self):
        path = self.root / "replay"
        path.chmod(0o644)
        with self.assertRaises(ValueError):
            trigger(self.root)
        path.chmod(0o600)
        path.write_text("run", encoding="ascii")
        replay(EventWriter(io.BytesIO(), self.state, ID), self.state, threading.Event(), object())
        self.assertEqual(self.state.values["replayed"], 0)
        self.assertEqual(self.state.values["replay_failed"], 1)


if __name__ == "__main__":
    unittest.main()
