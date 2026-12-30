"""专属网络事件代理的离线检查。"""

from contextlib import contextmanager
import io
import json
import os
import queue
from pathlib import Path
from unittest.mock import patch
import threading
import unittest

from network_event_proxy import NetworkAccess, network_event, network_identity, optional_network
import event_proxy
from event_proxy import matching_event, read_events

NETWORK_ID = "a" * 64
CONTAINER_ID = "b" * 64


def network():
    return {
        "Id": NETWORK_ID,
        "Name": "operlith-c0-stream-5372d56d_event-net",
        "Internal": True,
        "Driver": "bridge",
        "Scope": "local",
        "Labels": {
            "operlith.c0.project": "operlith-c0-stream-5372d56d",
            "operlith.c0.resource": "event-network-5372d56d",
        },
        "Containers": {},
    }


class NetworkEventTests(unittest.TestCase):
    def test_network_startup_checks_identity_before_serving(self):
        detail = {
            "Id": CONTAINER_ID, "Name": event_proxy.NAME,
            "Config": {"Labels": event_proxy.LABELS},
        }
        @contextmanager
        def upstream(*args, **kwargs):
            response = type("Response", (), {
                "status": 200, "read": lambda _, limit: json.dumps(network()).encode()[:limit],
            })()
            yield response, None

        argv = ["event_proxy.py", "/private/tmp/operlith-c2-events.TEST", CONTAINER_ID,
                "--network-id", NETWORK_ID]
        with (patch("sys.argv", argv), patch.dict(os.environ, {"HOME": "/synthetic"}),
              patch.object(event_proxy, "private_directory"),
              patch.object(event_proxy, "get_json", return_value=detail),
              patch.object(event_proxy, "upstream", upstream),
              patch.object(event_proxy, "ensure_mode", side_effect=RuntimeError("stop before serving"))):
            with self.assertRaisesRegex(RuntimeError, "stop before serving"):
                event_proxy.main()

    def test_identity_requires_exact_id_name_labels_and_no_attachments(self):
        self.assertTrue(network_identity(network(), NETWORK_ID))
        for field, value in [
            ("Id", "c" * 64), ("Name", "other"), ("Labels", {}),
            ("Internal", False), ("Containers", {"c" * 64: {}}),
        ]:
            data = network()
            data[field] = value
            self.assertFalse(network_identity(data, NETWORK_ID), field)

    def test_only_exact_network_and_container_events_are_accepted(self):
        event = {"Type": "network", "Actor": {"ID": NETWORK_ID}}
        self.assertTrue(network_event(event, NETWORK_ID))
        self.assertFalse(network_event(event, "c" * 64))
        self.assertFalse(matching_event(event, CONTAINER_ID))
        self.assertFalse(network_event({"Type": "container", "Actor": {"ID": NETWORK_ID}}, NETWORK_ID))
        self.assertTrue(matching_event({"Type": "container", "Actor": {"ID": CONTAINER_ID}}, CONTAINER_ID))

    def test_empty_list_requires_confirmed_missing_inspect(self):
        access = NetworkAccess(NETWORK_ID)
        self.assertEqual(access.project_list([], missing=True), [])
        with self.assertRaises(ValueError):
            access.project_list([], missing=False)
        self.assertEqual(access.project_list([network()], missing=False)[0]["Id"], NETWORK_ID)
        with self.assertRaises(ValueError):
            access.project_list([network()], missing=True)

    def test_routes_do_not_accept_other_ids_or_queries(self):
        access = NetworkAccess(NETWORK_ID)
        self.assertIsNotNone(access.route("/networks", ""))
        self.assertIsNotNone(access.route("/networks/" + NETWORK_ID, ""))
        self.assertIsNone(access.route("/networks/" + "c" * 64, ""))
        self.assertIsNone(access.route("/networks", "filters=anything"))
        self.assertIsNone(access.route("/containers/json", ""))

    def test_missing_inspect_is_distinct_from_invalid_data(self):
        @contextmanager
        def missing(*args, **kwargs):
            response = type("Response", (), {"status": 404})()
            yield response, None

        self.assertIsNone(optional_network(missing, 100, "unused", NETWORK_ID, None))
        access = NetworkAccess(NETWORK_ID)
        self.assertIsNone(access.read(missing, lambda *_: [], 100, "unused", None, "detail"))
        self.assertEqual(access.read(missing, lambda *_: [], 100, "unused", None, "list"), [])

    def test_network_reader_drops_neighbors_and_removes_extra_fields(self):
        events = [
            {"Type": "network", "Actor": {"ID": NETWORK_ID, "Attributes": {"extra": "private"}}},
            {"Type": "network", "Actor": {"ID": "c" * 64}},
            {"Type": "container", "Actor": {"ID": NETWORK_ID}},
        ]
        source = io.BytesIO(b"".join(json.dumps(event).encode() + b"\n" for event in events))
        output = queue.Queue()
        read_events(source, output, threading.Event(), CONTAINER_ID, NETWORK_ID)
        first = json.loads(output.get_nowait())
        self.assertEqual(first, {"Type": "network", "Actor": {"ID": NETWORK_ID}})
        self.assertEqual([output.get_nowait(), output.get_nowait(), output.get_nowait()], [b"", b"", None])


if __name__ == "__main__":
    unittest.main()
