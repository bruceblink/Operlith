"""专属容器附属资源的固定只读路由与响应字段筛选。"""

from dataclasses import dataclass
from datetime import datetime
import re
from urllib.parse import urlencode
import json

PROJECT = "operlith-c0-stream-5372d56d"
CONTAINER_NAME = "/" + PROJECT + "-stream-1"
NETWORK_NAME = PROJECT + "_resources-net"
VOLUME_NAME = PROJECT + "_resources-vol"
IMAGE_TAG = "alpine:3.20"
MOUNT_PATH = "/operlith-c0-empty"
NETWORK_LABELS = {
    "com.docker.compose.project": PROJECT,
    "com.docker.compose.network": "resources-net",
    "operlith.c0.resource": "network-5372d56d",
}
VOLUME_LABELS = {
    "com.docker.compose.project": PROJECT,
    "com.docker.compose.volume": "resources-vol",
    "operlith.c0.resource": "volume-5372d56d",
}


def filtered_path(path, filters):
    return path + "?" + urlencode({"filters": json.dumps(filters, separators=(",", ":"))})


def labels_match(value, expected):
    return isinstance(value, dict) and all(value.get(k) == v for k, v in expected.items())


def timestamp(value):
    """检查 RFC 3339 时间，保留引擎返回的原始精度。"""
    if not isinstance(value, str) or len(value) > 64 or not re.fullmatch(
        r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})",
        value,
    ):
        raise ValueError("资源时间格式无效")
    try:
        datetime.fromisoformat(value.replace("Z", "+00:00"))
    except ValueError:
        raise ValueError("资源时间无效") from None
    return value


def integer(value):
    return type(value) is int and -(2**63) <= value < 2**63


@dataclass(frozen=True)
class Route:
    kind: str
    listing: bool
    upstream: str


@dataclass(frozen=True)
class ResourceAccess:
    container_id: str
    image_id: str
    network_id: str

    def route(self, path, query):
        if query:
            return None
        routes = {
            "/images/json": Route("image", True, filtered_path(
                "/images/json", {"reference": [IMAGE_TAG]})),
            "/networks": Route("network", True, filtered_path(
                "/networks", {"id": [self.network_id], "label": [
                    "com.docker.compose.project=" + PROJECT,
                    "operlith.c0.resource=network-5372d56d",
                ]})),
            "/volumes": Route("volume", True, filtered_path(
                "/volumes", {"name": [VOLUME_NAME], "label": [
                    "com.docker.compose.project=" + PROJECT,
                    "operlith.c0.resource=volume-5372d56d",
                ]})),
            f"/images/{self.image_id}/json": Route("image", False, f"/images/{self.image_id}/json"),
            f"/networks/{self.network_id}": Route("network", False, f"/networks/{self.network_id}"),
            f"/volumes/{VOLUME_NAME}": Route("volume", False, f"/volumes/{VOLUME_NAME}"),
        }
        return routes.get(path)

    def project(self, route, data):
        if route.listing:
            items = data.get("Volumes") if route.kind == "volume" and isinstance(data, dict) else data
            if not isinstance(items, list) or len(items) != 1:
                raise ValueError("专属资源列表不匹配")
            item = self.project_item(route.kind, items[0], True)
            return {"Volumes": [item]} if route.kind == "volume" else [item]
        return self.project_item(route.kind, data, False)

    def project_item(self, kind, data, listing):
        if not isinstance(data, dict):
            raise ValueError("专属资源响应无效")
        if kind == "image":
            return self.project_image(data, listing)
        if kind == "network":
            if (data.get("Id") != self.network_id or data.get("Name") != NETWORK_NAME
                or not labels_match(data.get("Labels"), NETWORK_LABELS)
                or data.get("Internal") is not True):
                raise ValueError("专属网络不匹配")
            attached = data.get("Containers")
            if attached is not None and (
                not isinstance(attached, dict) or any(key != self.container_id for key in attached)
            ):
                raise ValueError("专属网络包含其他容器")
            result = {
                "Id": self.network_id, "Name": NETWORK_NAME, "Labels": NETWORK_LABELS.copy(),
                "Internal": True,
            }
            if data.get("Driver") == "bridge":
                result["Driver"] = "bridge"
            if data.get("Scope") == "local":
                result["Scope"] = "local"
            for key in ("Attachable", "Ingress"):
                if type(data.get(key)) is bool:
                    result[key] = data[key]
            if data.get("Created") is not None:
                result["Created"] = timestamp(data["Created"])
            if attached is not None:
                result["Containers"] = {key: {} for key in attached}
            return result
        if kind == "volume":
            if (data.get("Name") != VOLUME_NAME or data.get("Driver") != "local"
                or not labels_match(data.get("Labels"), VOLUME_LABELS)):
                raise ValueError("专属数据卷不匹配")
            result = {
                "Name": VOLUME_NAME, "Driver": "local", "Mountpoint": "",
                "Options": {}, "Labels": VOLUME_LABELS.copy(),
            }
            if data.get("Scope") == "local":
                result["Scope"] = "local"
            if data.get("CreatedAt") is not None:
                result["CreatedAt"] = timestamp(data["CreatedAt"])
            return result
        raise ValueError("资源类型无效")

    def project_image(self, data, listing):
        tags = data.get("RepoTags")
        if data.get("Id") != self.image_id or not isinstance(tags, list) or IMAGE_TAG not in tags:
            raise ValueError("专属镜像不匹配")
        result = {"Id": self.image_id, "RepoTags": [IMAGE_TAG]}
        if listing:
            # 列表的 Created 是 Unix 秒。必填计数缺失时拒绝响应。
            for key in ("Created", "Size", "SharedSize", "Containers"):
                if not integer(data.get(key)):
                    raise ValueError("镜像列表缺少有效计数")
                result[key] = data[key]
            result.update(ParentId="", RepoDigests=[], Labels={})
        else:
            # 详情的 Created 是 RFC 3339 时间，且允许缺失。
            if data.get("Created") is not None:
                result["Created"] = timestamp(data["Created"])
            if data.get("Size") is not None:
                if not integer(data["Size"]):
                    raise ValueError("镜像大小无效")
                result["Size"] = data["Size"]
            for key in ("Architecture", "Os"):
                if isinstance(data.get(key), str) and re.fullmatch(r"[a-z0-9_-]{1,32}", data[key]):
                    result[key] = data[key]
        return result


def discover_resources(detail, container_id, project):
    """仅从已通过容器身份检查的详情启用完整的专属资源组合。"""
    if not isinstance(detail, dict) or project != PROJECT:
        return None
    config = detail.get("Config")
    settings = detail.get("NetworkSettings")
    mounts = detail.get("Mounts")
    if (
        detail.get("Id") != container_id or detail.get("Name") != CONTAINER_NAME
        or not isinstance(config, dict) or config.get("Image") != IMAGE_TAG
        or not labels_match(config.get("Labels"), {
            "com.docker.compose.project": PROJECT, "com.docker.compose.service": "stream",
            "operlith.c0.fixture": "stream-5372d56d",
        })
        or not isinstance(settings, dict) or not isinstance(mounts, list) or len(mounts) != 1
    ):
        return None
    networks = settings.get("Networks")
    mount = mounts[0]
    if not isinstance(networks, dict) or set(networks) != {NETWORK_NAME} or not isinstance(mount, dict):
        return None
    network = networks[NETWORK_NAME]
    image_id = detail.get("Image")
    network_id = network.get("NetworkID") if isinstance(network, dict) else None
    if (
        not isinstance(image_id, str) or not re.fullmatch(r"sha256:[0-9a-f]{64}", image_id)
        or not isinstance(network_id, str) or not re.fullmatch(r"[0-9a-f]{64}", network_id)
        or mount.get("Type") != "volume" or mount.get("Name") != VOLUME_NAME
        or mount.get("Destination") != MOUNT_PATH or mount.get("RW") is not False
    ):
        return None
    return ResourceAccess(container_id, image_id, network_id)
