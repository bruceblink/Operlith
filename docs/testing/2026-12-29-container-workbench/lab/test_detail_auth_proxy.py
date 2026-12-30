"""详情拒绝代理只影响专属容器的精确读取路由。"""

import unittest
from unittest.mock import Mock, patch

import detail_auth_proxy as proxy


class DetailAuthTests(unittest.TestCase):
    def test_denial_only_applies_to_exact_target_inspect(self):
        handler = proxy.DetailAuthHandler.__new__(proxy.DetailAuthHandler)
        handler.server = Mock(container_id="a" * 64)
        handler.server.state.refresh.return_value = ("detail-denied", 0)
        handler.reject = Mock()
        with patch.object(proxy.event_proxy.Handler, "do_GET") as forward:
            for path in ("/containers/json", f"/containers/{'a' * 64}/stats",
                         f"/containers/{'b' * 64}/json", "/events"):
                handler.path = path
                handler.do_GET()
            self.assertEqual(forward.call_count, 4)
            handler.reject.assert_not_called()
            handler.path = f"/v1.57/containers/{'a' * 64}/json"
            handler.do_GET()
            handler.server.state.increment.assert_called_once_with(detail_requests=1)
            handler.reject.assert_called_once_with(403)
            self.assertEqual(forward.call_count, 4)

    def test_online_inspect_is_forwarded(self):
        handler = proxy.DetailAuthHandler.__new__(proxy.DetailAuthHandler)
        handler.server = Mock(container_id="a" * 64)
        handler.server.state.refresh.return_value = ("online", 0)
        handler.reject = Mock()
        handler.path = f"/containers/{'a' * 64}/json"
        with patch.object(proxy.event_proxy.Handler, "do_GET") as forward:
            handler.do_GET()
            forward.assert_called_once()
            handler.reject.assert_not_called()


if __name__ == "__main__":
    unittest.main()
