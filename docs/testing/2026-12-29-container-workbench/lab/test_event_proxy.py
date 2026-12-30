"""事件代理的离线边界测试，不连接 Docker 或启动服务。"""

import io
import json
from pathlib import Path
import queue
import stat
import tempfile
import threading
import unittest
from unittest.mock import Mock, patch
from urllib.parse import parse_qs, urlsplit

import event_proxy as proxy


CONTAINER_ID = "a" * 64


class ProxyTests(unittest.TestCase):
    def test_stats_query_only_allows_single_nonstreaming_sample(self):
        for query in ("stream=false&one-shot=true", "one-shot=1&stream=0", "stream=False&one-shot=True"):
            with self.subTest(query=query):
                self.assertTrue(proxy.stats_query_allowed(query))
        for query in ("", "stream=false", "one-shot=true", "stream=true&one-shot=true",
                      "stream=false&one-shot=false", "stream=false&one-shot=true&extra=1",
                      "stream=false&stream=false", "stream=false&one-shot=true&one-shot=true",
                      "stream=&one-shot=true", "stream=false&one-shot", "stream=false&one-shot=yes"):
            with self.subTest(query=query):
                self.assertFalse(proxy.stats_query_allowed(query))

    def test_stats_read_uses_fixed_id_and_rejects_other_response_ids(self):
        handler = proxy.Handler.__new__(proxy.Handler)
        handler.server = Mock(container_id=CONTAINER_ID, engine="unused")
        handler.server.state.refresh.return_value = ("online", 0)
        handler.respond = Mock()
        path = f"/containers/{CONTAINER_ID}/stats"
        with patch.object(proxy, "get_json", return_value={"id": CONTAINER_ID}) as upstream:
            handler.read_resource(path)
            upstream.assert_called_once_with("unused", proxy.stats_path(CONTAINER_ID), handler.server.state)
            handler.respond.assert_called_once()
        with patch.object(proxy, "get_json", return_value={"id": "b" * 64}):
            with self.assertRaises(ValueError):
                handler.read_resource(path)

    def test_stats_route_rejects_other_ids_and_invalid_queries(self):
        handler = proxy.Handler.__new__(proxy.Handler)
        handler.server = Mock(container_id=CONTAINER_ID)
        handler.server.state.refresh.return_value = ("online", 0)
        handler.reject = Mock()
        handler.read_resource = Mock()
        for path in (f"/containers/{'b' * 64}/stats?stream=false&one-shot=true",
                     f"/containers/{CONTAINER_ID}/stats?stream=true&one-shot=true",
                     f"/containers/{CONTAINER_ID}/stats?stream=false"):
            with self.subTest(path=path):
                handler.path = path
                handler.do_GET()
                handler.reject.assert_called_once()
                handler.read_resource.assert_not_called()
                handler.reject.reset_mock()
        handler.path = f"/containers/{CONTAINER_ID}/stats?stream=false&one-shot=true"
        handler.do_GET()
        handler.server.state.increment.assert_called_once_with(stats_requests=1)
        handler.read_resource.assert_called_once_with(f"/containers/{CONTAINER_ID}/stats")

    def test_upstream_filters_are_fixed_to_the_requested_id(self):
        listing = urlsplit(proxy.list_path(CONTAINER_ID))
        events = urlsplit(proxy.events_path(CONTAINER_ID))
        self.assertEqual(listing.path, "/containers/json")
        self.assertEqual(events.path, "/events")
        self.assertEqual(json.loads(parse_qs(listing.query)["filters"][0]), {"id": [CONTAINER_ID]})
        self.assertEqual(
            json.loads(parse_qs(events.query)["filters"][0]),
            {"type": ["container"], "container": [CONTAINER_ID]},
        )

    def test_identity_requires_exact_id_name_and_all_labels(self):
        detail = {"Id": CONTAINER_ID, "Name": proxy.NAME, "Config": {"Labels": proxy.LABELS}}
        summary = {"Id": CONTAINER_ID, "Names": [proxy.NAME], "Labels": proxy.LABELS}
        self.assertTrue(proxy.matching_detail(detail, CONTAINER_ID))
        self.assertTrue(proxy.matching_summary(summary, CONTAINER_ID))
        for key in proxy.LABELS:
            labels = dict(proxy.LABELS)
            labels.pop(key)
            self.assertFalse(proxy.matching_detail({**detail, "Config": {"Labels": labels}}, CONTAINER_ID))
            self.assertFalse(proxy.matching_summary({**summary, "Labels": labels}, CONTAINER_ID))
        self.assertFalse(proxy.matching_detail({**detail, "Name": "/other"}, CONTAINER_ID))
        self.assertFalse(proxy.matching_summary(summary, "b" * 64))
        self.assertFalse(proxy.matching_detail({**detail, "Config": []}, CONTAINER_ID))

    def test_event_reader_forwards_only_matching_container(self):
        good = {"Type": "container", "Actor": {"ID": CONTAINER_ID}}
        other = {"Type": "container", "Actor": {"ID": "b" * 64}}
        wrong_type = {"Type": "volume", "Actor": {"ID": CONTAINER_ID}}
        lines = [good, other, wrong_type, {"Actor": None}]
        source = io.BytesIO(b"".join(json.dumps(line).encode() + b"\n" for line in lines))
        output = queue.Queue(maxsize=8)
        proxy.read_events(source, output, threading.Event(), CONTAINER_ID)
        self.assertEqual(json.loads(output.get()), good)
        self.assertEqual([output.get(), output.get(), output.get()], [b"", b"", b""])
        self.assertIsNone(output.get())

    def test_modes_and_atomic_stats_fail_closed(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            proxy.ensure_mode(root / "mode")
            state = proxy.State(root)
            self.assertEqual(state.refresh(), ("online", 0))
            for value, expected_epoch in (("mute", 0), ("disconnect", 1), ("online", 1)):
                temporary = root / "next"
                temporary.write_text(value, encoding="ascii")
                temporary.chmod(0o600)
                temporary.replace(root / "mode")
                self.assertEqual(state.refresh(), (value, expected_epoch))
                self.assertEqual(json.loads((root / "stats.json").read_text())["mode"], value)
            (root / "mode").write_text("invalid", encoding="ascii")
            self.assertEqual(state.refresh()[0], "offline")
            (root / "mode").unlink()
            (root / "mode").symlink_to(root / "stats.json")
            self.assertEqual(state.refresh()[0], "offline")

    def test_mode_creation_preserves_valid_file_and_rejects_unsafe_files(self):
        with tempfile.TemporaryDirectory() as directory:
            mode = Path(directory) / "mode"
            proxy.ensure_mode(mode)
            self.assertEqual(stat.S_IMODE(mode.stat().st_mode), 0o600)
            self.assertEqual(proxy.read_mode(mode)[0], "online")
            mode.write_text("mute", encoding="ascii")
            proxy.ensure_mode(mode)
            self.assertEqual(proxy.read_mode(mode)[0], "mute")
            mode.chmod(0o644)
            with self.assertRaises(ValueError):
                proxy.ensure_mode(mode)
            mode.unlink()
            mode.symlink_to(Path(directory) / "missing")
            with self.assertRaises(OSError):
                proxy.ensure_mode(mode)

    def test_offline_counts_active_streams_once_and_mute_is_rechecked(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            proxy.ensure_mode(root / "mode")
            state = proxy.State(root)
            state.increment(event_active=2)
            self.assertEqual(state.event_action(0), "forward")
            (root / "mode").write_text("mute", encoding="ascii")
            self.assertEqual(state.event_action(0), "drop")
            (root / "mode").write_text("offline", encoding="ascii")
            self.assertEqual(state.event_action(0), "stop")
            self.assertEqual(state.values["offline_streams"], 2)
            self.assertEqual(state.event_action(0), "stop")
            self.assertEqual(state.values["offline_streams"], 2)
            (root / "mode").write_text("online", encoding="ascii")
            state.increment(event_active=-2)
            self.assertEqual(state.event_action(0), "forward")
            (root / "mode").write_text("disconnect", encoding="ascii")
            self.assertEqual(state.event_action(0), "stop")

    def test_close_socket_attempts_shutdown_and_close(self):
        sock = Mock()
        sock.shutdown.side_effect = OSError
        proxy.close_socket(sock)
        sock.shutdown.assert_called_once()
        sock.close.assert_called_once()


if __name__ == "__main__":
    unittest.main()
