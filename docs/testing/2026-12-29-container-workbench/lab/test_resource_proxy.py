"""专属资源代理的离线边界测试，不连接 Docker。"""

import copy
import json
import unittest
from unittest.mock import Mock, patch
from urllib.parse import parse_qs, urlsplit

import event_proxy as proxy
import resource_proxy as resources


CONTAINER = "a" * 64
NETWORK = "b" * 64
IMAGE = "sha256:" + "c" * 64
PROJECT = proxy.PROJECT
NETWORK_NAME = PROJECT + "_resources-net"
VOLUME_NAME = PROJECT + "_resources-vol"


def detail():
    return {
        "Id": CONTAINER,
        "Name": proxy.NAME,
        "Image": IMAGE,
        "Config": {"Image": "alpine:3.20", "Labels": proxy.LABELS},
        "NetworkSettings": {"Networks": {NETWORK_NAME: {"NetworkID": NETWORK}}},
        "Mounts": [{
            "Type": "volume", "Name": VOLUME_NAME,
            "Destination": "/operlith-c0-empty", "RW": False,
        }],
    }


def access():
    return resources.discover_resources(detail(), CONTAINER, PROJECT)


def network():
    return {
        "Id": NETWORK, "Name": NETWORK_NAME, "Driver": "bridge",
        "Scope": "local", "Internal": True, "Attachable": False, "Ingress": False,
        "Created": "2026-09-28T00:00:02Z",
        "Labels": {
            "com.docker.compose.project": PROJECT,
            "com.docker.compose.network": "resources-net",
            "operlith.c0.resource": "network-5372d56d",
        },
        "Containers": {CONTAINER: {"Name": proxy.NAME[1:]}},
        "Options": {"secret": "must-not-return"},
    }


def volume():
    return {
        "Name": VOLUME_NAME, "Driver": "local", "Scope": "local",
        "CreatedAt": "2026-09-28T00:00:02Z",
        "Mountpoint": "/private/host/path",
        "Labels": {
            "com.docker.compose.project": PROJECT,
            "com.docker.compose.volume": "resources-vol",
            "operlith.c0.resource": "volume-5372d56d",
        },
        "Options": {"secret": "must-not-return"},
    }


def image():
    return {
        "Id": IMAGE, "ParentId": "sha256:" + "d" * 64,
        "RepoTags": ["alpine:3.20", "private.example/secret:tag"],
        "RepoDigests": ["private.example/secret@sha256:" + "d" * 64],
        "Created": 1760000000, "Size": 42, "SharedSize": -1, "Containers": -1,
        "Labels": {"private": "must-not-return"},
        "Config": {"Env": ["TOKEN=must-not-return"]},
    }


def image_inspect():
    return {
        "Id": IMAGE, "RepoTags": ["alpine:3.20", "private.example/secret:tag"],
        "Created": "2026-09-28T00:00:02.123456789Z", "Size": 42,
        "Architecture": "arm64", "Os": "linux",
        "Config": {"Env": ["TOKEN=must-not-return"]},
    }


class ResourceTests(unittest.TestCase):
    def test_baseline_and_incomplete_or_changed_attachments_are_disabled(self):
        baseline = detail()
        baseline["NetworkSettings"] = {"Networks": {}}
        baseline["Mounts"] = []
        self.assertIsNone(resources.discover_resources(baseline, CONTAINER, PROJECT))
        for change in ("image", "network", "mount", "writable", "container"):
            value = copy.deepcopy(detail())
            if change == "image":
                value["Config"]["Image"] = "other:latest"
            elif change == "network":
                value["NetworkSettings"]["Networks"][NETWORK_NAME]["NetworkID"] = "other"
            elif change == "mount":
                value["Mounts"][0]["Name"] = "other"
            elif change == "writable":
                value["Mounts"][0]["RW"] = True
            else:
                value["Id"] = "d" * 64
            with self.subTest(change=change):
                self.assertIsNone(resources.discover_resources(value, CONTAINER, PROJECT))

    def test_routes_use_only_fixed_filters_and_exact_ids(self):
        scoped = access()
        for path, filter_key, expected in (
            ("/images/json", "reference", "alpine:3.20"),
            ("/networks", "id", NETWORK),
            ("/volumes", "name", VOLUME_NAME),
        ):
            route = scoped.route(path, "")
            self.assertTrue(route.listing)
            query = parse_qs(urlsplit(route.upstream).query)
            filters = json.loads(query["filters"][0])
            self.assertEqual(filters[filter_key], [expected])
            self.assertIsNone(scoped.route(path, "filters=untrusted"))
        for path in (
            f"/images/{IMAGE}/json", f"/networks/{NETWORK}", f"/volumes/{VOLUME_NAME}",
        ):
            self.assertFalse(scoped.route(path, "").listing)
            self.assertIsNone(scoped.route(path, "x=1"))
        for path in ("/images/other/json", "/networks/other", "/volumes/other",
                     "/images/create", "/volumes/../other"):
            self.assertIsNone(scoped.route(path, ""))

    def test_responses_require_exact_identity_and_remove_unneeded_fields(self):
        scoped = access()
        cases = (
            ("/images/json", [image()]),
            (f"/images/{IMAGE}/json", image_inspect()),
            ("/networks", [network()]),
            (f"/networks/{NETWORK}", network()),
            ("/volumes", {"Volumes": [volume()], "Warnings": ["must-not-return"]}),
            (f"/volumes/{VOLUME_NAME}", volume()),
        )
        for path, response in cases:
            with self.subTest(path=path):
                output = scoped.project(scoped.route(path, ""), response)
                self.assertNotIn("must-not-return", json.dumps(output))
                self.assertNotIn("/private/host/path", json.dumps(output))
        bad_network = network()
        bad_network["Labels"].pop("operlith.c0.resource")
        bad_volume = volume()
        bad_volume["Name"] = "other"
        bad_image = image()
        bad_image["Id"] = "sha256:" + "d" * 64
        for path, response in (
            ("/networks", [bad_network]),
            (f"/volumes/{VOLUME_NAME}", bad_volume),
            (f"/images/{IMAGE}/json", bad_image),
        ):
            with self.subTest(path=path), self.assertRaises(ValueError):
                scoped.project(scoped.route(path, ""), response)

    def test_bollard_required_fields_and_distinct_created_formats(self):
        scoped = access()
        listing = scoped.project(scoped.route("/images/json", ""), [image()])[0]
        self.assertEqual(
            {key: listing[key] for key in (
                "Id", "ParentId", "RepoTags", "RepoDigests", "Created", "Size",
                "SharedSize", "Labels", "Containers",
            )},
            {"Id": IMAGE, "ParentId": "", "RepoTags": ["alpine:3.20"], "RepoDigests": [],
             "Created": 1760000000, "Size": 42, "SharedSize": -1, "Labels": {}, "Containers": -1},
        )
        inspected = scoped.project(scoped.route(f"/images/{IMAGE}/json", ""), image_inspect())
        self.assertEqual(inspected["Created"], "2026-09-28T00:00:02.123456789Z")
        self.assertEqual(inspected["Size"], 42)
        self.assertNotIn("Config", inspected)
        projected_volume = scoped.project(scoped.route(f"/volumes/{VOLUME_NAME}", ""), volume())
        self.assertEqual(projected_volume["Driver"], "local")
        self.assertEqual(projected_volume["Mountpoint"], "")
        self.assertEqual(projected_volume["Options"], {})
        self.assertEqual(projected_volume["CreatedAt"], "2026-09-28T00:00:02Z")
        projected_network = scoped.project(scoped.route(f"/networks/{NETWORK}", ""), network())
        self.assertEqual(projected_network["Created"], "2026-09-28T00:00:02Z")
        self.assertIs(projected_network["Attachable"], False)

    def test_missing_or_wrong_required_measurements_are_not_invented(self):
        scoped = access()
        for key in ("Created", "Size", "SharedSize", "Containers"):
            bad = image()
            del bad[key]
            with self.subTest(key=key), self.assertRaises(ValueError):
                scoped.project(scoped.route("/images/json", ""), [bad])
        bad = image_inspect()
        bad["Created"] = 1760000000
        with self.assertRaises(ValueError):
            scoped.project(scoped.route(f"/images/{IMAGE}/json", ""), bad)
        bad = volume()
        del bad["Driver"]
        with self.assertRaises(ValueError):
            scoped.project(scoped.route(f"/volumes/{VOLUME_NAME}", ""), bad)

    def test_network_with_unrelated_container_is_rejected(self):
        value = network()
        value["Containers"]["d" * 64] = {"Name": "other"}
        scoped = access()
        with self.assertRaises(ValueError):
            scoped.project(scoped.route(f"/networks/{NETWORK}", ""), value)

    def test_malformed_tags_and_unlabelled_volume_are_rejected(self):
        scoped = access()
        bad_image = image()
        bad_image["RepoTags"] = "alpine:3.20"
        bad_volume = volume()
        bad_volume["Labels"].pop("operlith.c0.resource")
        for path, value in (
            (f"/images/{IMAGE}/json", bad_image),
            (f"/volumes/{VOLUME_NAME}", bad_volume),
        ):
            with self.subTest(path=path), self.assertRaises(ValueError):
                scoped.project(scoped.route(path, ""), value)

    def test_list_error_only_intercepts_allowed_lists(self):
        handler = proxy.Handler.__new__(proxy.Handler)
        handler.server = Mock(container_id=CONTAINER, resources=access())
        handler.server.state.refresh.return_value = ("list-error", 0)
        handler.reject = Mock()
        handler.respond = Mock()
        handler.read_extra_resource = Mock()
        handler.read_resource = Mock()
        for path in ("/images/json", "/networks", "/volumes", "/containers/json"):
            with self.subTest(path=path):
                handler.path = path
                handler.respond.reset_mock()
                handler.server.state.increment.reset_mock()
                handler.do_GET()
                handler.respond.assert_called_once()
                self.assertEqual(handler.respond.call_args.args[0], 599)
                handler.server.state.increment.assert_any_call(list_requests=1)
                handler.server.state.increment.assert_any_call(list_errors=1)
        handler.read_extra_resource.assert_not_called()
        handler.read_resource.assert_not_called()
        handler.reject.assert_not_called()
        handler.respond.reset_mock()
        handler.path = f"/volumes/{VOLUME_NAME}"
        handler.do_GET()
        handler.read_extra_resource.assert_called_once()
        handler.path = "/volumes/other"
        handler.do_GET()
        handler.reject.assert_called_once()
        handler.respond.assert_not_called()

    def test_handler_counts_and_uses_fixed_upstream(self):
        handler = proxy.Handler.__new__(proxy.Handler)
        scoped = access()
        handler.server = Mock(container_id=CONTAINER, engine="unused", resources=scoped)
        handler.server.state.refresh.return_value = ("online", 0)
        handler.reject = Mock()
        handler.respond = Mock()
        handler.path = "/networks"
        with patch.object(proxy, "get_json", side_effect=[detail(), [network()]]) as upstream:
            handler.do_GET()
            self.assertEqual(upstream.call_args_list[0].args,
                             ("unused", f"/containers/{CONTAINER}/json", handler.server.state))
            self.assertEqual(upstream.call_args_list[1].args,
                             ("unused", scoped.route("/networks", "").upstream, handler.server.state))
        handler.server.state.increment.assert_called_once_with(list_requests=1)
        handler.path = f"/networks/{'d' * 64}"
        handler.do_GET()
        handler.reject.assert_called_once()

    def test_changed_container_attachment_blocks_resource_read(self):
        handler = proxy.Handler.__new__(proxy.Handler)
        handler.server = Mock(container_id=CONTAINER, engine="unused", resources=access())
        handler.server.state.refresh.return_value = ("online", 0)
        handler.path = "/volumes"
        handler.disconnect = Mock()
        handler.respond = Mock()
        changed = detail()
        changed["Mounts"] = []
        with patch.object(proxy, "get_json", return_value=changed) as upstream:
            handler.do_GET()
            upstream.assert_called_once_with(
                "unused", f"/containers/{CONTAINER}/json", handler.server.state)
        handler.disconnect.assert_called_once()
        handler.respond.assert_not_called()


if __name__ == "__main__":
    unittest.main()
