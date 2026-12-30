"""专属列表响应延迟的离线检查。"""

import json
import threading
import unittest
from types import SimpleNamespace
from unittest.mock import patch

from endpoint_hold import claim_response, wait_for_release
from endpoint_proxy import HoldingHandler
import event_proxy

ID = "a" * 64


class State:
    def __init__(self):
        self.lock = threading.RLock()
        self.stop = threading.Event()
        self.values = {"held": 0}
        self.mode = "hold"

    def refresh(self):
        return self.mode, 0

    def increment(self, **changes):
        for key, value in changes.items():
            self.values[key] = self.values.get(key, 0) + value


class HoldTests(unittest.TestCase):
    def test_only_one_real_matching_list_can_be_held(self):
        state = State()
        body = json.dumps([{"Id": ID, "Names": ["/operlith-c0-stream-5372d56d-stream-1"],
                            "Labels": {"com.docker.compose.project": "operlith-c0-stream-5372d56d",
                                       "com.docker.compose.service": "stream",
                                       "operlith.c0.fixture": "stream-5372d56d"}}]).encode()
        self.assertFalse(claim_response(state, "/version", 200, body, ID))
        self.assertFalse(claim_response(state, "/containers/json", 403, body, ID))
        self.assertFalse(claim_response(state, "/containers/json", 200, b"[]", ID))
        self.assertFalse(claim_response(state, "/containers/json", 200, body, "b" * 64))
        self.assertTrue(claim_response(state, "/v1.57/containers/json", 200, body, ID))
        self.assertFalse(claim_response(state, "/containers/json", 200, body, ID))
        self.assertEqual(state.values["held"], 1)

    def test_release_and_timeout_are_distinct(self):
        state = State()
        self.assertFalse(wait_for_release(state, timeout=0))
        state.mode = "online"
        self.assertTrue(wait_for_release(state, timeout=1))

    def test_stop_never_releases_as_success(self):
        state = State()
        state.mode = "online"
        state.stop.set()
        self.assertFalse(wait_for_release(state, timeout=1))

    def test_handler_records_sent_or_cancelled_after_release(self):
        for failure in (False, True):
            state = State()
            handler = HoldingHandler.__new__(HoldingHandler)
            handler.server = SimpleNamespace(state=state, container_id=ID)
            handler.path = "/containers/json"
            with (patch("endpoint_proxy.claim_response", return_value=True),
                  patch("endpoint_proxy.wait_for_release", return_value=True),
                  patch.object(event_proxy.Handler, "respond",
                               side_effect=BrokenPipeError if failure else None)):
                if failure:
                    with self.assertRaises(BrokenPipeError):
                        handler.respond(200, b"[]")
                else:
                    handler.respond(200, b"[]")
            self.assertEqual(state.values["hold_attempts"], 1)
            self.assertEqual(state.values.get("hold_cancelled", 0), int(failure))
            self.assertEqual(state.values.get("hold_sent", 0), int(not failure))


if __name__ == "__main__":
    unittest.main()
