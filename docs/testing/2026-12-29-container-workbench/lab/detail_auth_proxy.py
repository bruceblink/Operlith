"""只对已核对的专属容器详情注入 HTTP 403。"""

import re
from urllib.parse import urlsplit

import event_proxy


class DetailAuthHandler(event_proxy.Handler):
    def do_GET(self):
        url = urlsplit(self.path)
        path = re.sub(r"^/v[0-9]+\.[0-9]+(?=/)", "", url.path)
        target = f"/containers/{self.server.container_id}/json"
        if (not url.scheme and not url.netloc and not url.fragment and not url.query
                and path == target and self.server.state.refresh()[0] == "detail-denied"):
            self.server.state.increment(detail_requests=1)
            self.reject(403)
            return
        super().do_GET()


if __name__ == "__main__":
    event_proxy.MODES.add("detail-denied")
    event_proxy.Handler = DetailAuthHandler
    event_proxy.main()
