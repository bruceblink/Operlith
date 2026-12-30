"""独立内部网络的固定只读路径与事件筛选。"""

from dataclasses import dataclass
import json
import re
from urllib.parse import urlencode

NAME = "operlith-c0-stream-5372d56d_event-net"
LABELS = {
    "operlith.c0.project": "operlith-c0-stream-5372d56d",
    "operlith.c0.resource": "event-network-5372d56d",
}


def network_identity(data, network_id, inspect=True):
    if not isinstance(data, dict) or not re.fullmatch(r"[0-9a-f]{64}", network_id):
        return False
    labels = data.get("Labels")
    return (
        data.get("Id") == network_id and data.get("Name") == NAME
        and data.get("Internal") is True and data.get("Driver") == "bridge"
        and data.get("Scope") == "local" and isinstance(labels, dict)
        and all(labels.get(key) == value for key, value in LABELS.items())
        and (not inspect or ("Containers" in data and data["Containers"] in ({}, None)))
    )


def network_event(data, network_id):
    return (
        isinstance(data, dict) and data.get("Type") == "network"
        and isinstance(data.get("Actor"), dict) and data["Actor"].get("ID") == network_id
    )


def filtered_path(path, filters):
    return path + "?" + urlencode({"filters": json.dumps(filters, separators=(",", ":"))})


def optional_network(upstream, limit, engine, network_id, state):
    with upstream(engine, f"/networks/{network_id}", state, allow_missing=True) as (response, _):
        if response.status == 404:
            return None
        body = response.read(limit + 1)
        if len(body) > limit:
            raise ValueError("响应超过上限")
        return json.loads(body)


@dataclass(frozen=True)
class NetworkAccess:
    network_id: str

    def __post_init__(self):
        if not re.fullmatch(r"[0-9a-f]{64}", self.network_id):
            raise ValueError("需要完整网络 ID")

    def route(self, path, query):
        if query:
            return None
        if path == "/networks":
            return "list"
        if path == "/networks/" + self.network_id:
            return "detail"
        return None

    def list_path(self):
        return filtered_path("/networks", {
            "id": [self.network_id],
            "label": [key + "=" + value for key, value in LABELS.items()],
        })

    def events_path(self):
        return filtered_path("/events", {"type": ["network"], "network": [self.network_id]})

    def project_list(self, items, missing):
        if not isinstance(items, list) or len(items) != (0 if missing else 1):
            raise ValueError("专属网络列表与详情不一致")
        if missing:
            return []
        return [self.project_detail(items[0], inspect=False)]

    def project_detail(self, data, inspect=True):
        if not network_identity(data, self.network_id, inspect):
            raise ValueError("专属网络身份不匹配或仍有容器")
        return {
            "Id": self.network_id, "Name": NAME, "Internal": True,
            "Driver": "bridge", "Scope": "local", "Labels": LABELS.copy(),
            "Containers": {},
        }

    def read(self, upstream, get_json, limit, engine, state, route):
        detail = optional_network(upstream, limit, engine, self.network_id, state)
        if detail is not None:
            detail = self.project_detail(detail)
        if route == "list":
            items = get_json(engine, self.list_path(), state)
            return self.project_list(items, missing=detail is None)
        return detail
