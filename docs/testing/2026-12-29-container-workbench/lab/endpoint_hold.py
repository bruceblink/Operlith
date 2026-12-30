"""只延迟已核对 C0 容器的一次真实列表响应。"""

import json
import re
import time
from urllib.parse import urlsplit

from event_proxy import matching_summary


def claim_response(state, path, status, body, container_id):
    path = re.sub(r"^/v[0-9]+\.[0-9]+(?=/)", "", urlsplit(path).path)
    if path != "/containers/json" or status != 200:
        return False
    try:
        items = json.loads(body)
    except (ValueError, TypeError):
        return False
    if not isinstance(items, list) or len(items) != 1 or not matching_summary(items[0], container_id):
        return False
    with state.lock:
        if state.refresh()[0] != "hold" or state.values["held"]:
            return False
        state.increment(held=1)
    return True


def wait_for_release(state, timeout=12):
    deadline = time.monotonic() + timeout
    while not state.stop.is_set() and time.monotonic() < deadline:
        mode = state.refresh()[0]
        if mode != "hold":
            return mode == "online"
        state.stop.wait(min(0.02, max(0, deadline - time.monotonic())))
    return False
