"""双网卡参考计数与身份校验的离线测试。"""

import unittest
from copy import deepcopy
from unittest.mock import patch

import network_stats_proxy as proxy


class NetworkStatsTests(unittest.TestCase):
    def test_reference_keeps_independent_directions_and_time(self):
        sample = {"id": "target", "read": "2026-12-30T01:00:00Z", "networks": {
            "eth0": {"rx_bytes": 11, "tx_bytes": 7}, "eth1": {"rx_bytes": 5, "tx_bytes": 13}}}
        result = proxy.reference_sample(sample, "target")
        self.assertEqual((result["rx"], result["tx"]), (16, 20))
        self.assertEqual(result["read"], sample["read"])
        self.assertEqual(len(result["interfaces"]), 2)

    def test_rejects_incomplete_wrong_identity_and_overflow(self):
        base = {"id": "target", "read": "time", "networks": {
            "a": {"rx_bytes": 1, "tx_bytes": 2}, "b": {"rx_bytes": 3, "tx_bytes": 4}}}
        for sample, identifier in [
            (base, "other"),
            ({**base, "networks": {"a": {"rx_bytes": 1, "tx_bytes": 2}}}, "target"),
            ({**base, "networks": {"a": {"rx_bytes": 1}, "b": {"rx_bytes": 2, "tx_bytes": 3}}}, "target"),
            ({**base, "networks": {"a": {"rx_bytes": 2**64 - 1, "tx_bytes": 2},
                                  "b": {"rx_bytes": 1, "tx_bytes": 3}}}, "target"),
        ]:
            with self.subTest(identifier=identifier), self.assertRaises(ValueError):
                proxy.reference_sample(sample, identifier)

    def test_labels_require_all_three_identity_fields(self):
        labels = {"com.docker.compose.project": "project", "com.docker.compose.service": "target",
                  "operlith.netstats.fixture": "token"}
        self.assertTrue(proxy.labels_match(labels, "project", "target", "token"))
        for key in labels:
            self.assertFalse(proxy.labels_match({**labels, key: "wrong"}, "project", "target", "token"))

    def test_resource_ownership_and_network_members_are_exact(self):
        project, token = "operlith-netstats-" + "a" * 16, "a" * 16
        containers = dict(zip(proxy.SERVICES, (c * 64 for c in "123")))
        networks = dict(zip(proxy.NETWORKS, (c * 64 for c in "45")))
        responses = {}
        for service, identifier in containers.items():
            keys = proxy.NETWORKS if service == "target" else (service[-1],)
            labels = {"com.docker.compose.project": project, "com.docker.compose.service": service,
                      "operlith.netstats.fixture": token}
            responses["/containers/" + identifier + "/json"] = {
                "Id": identifier, "Name": f"/{project}-{service}-1", "Image": proxy.IMAGE,
                "Config": {"Labels": labels}, "HostConfig": {}, "Mounts": [], "RestartCount": 0,
                "State": {"Running": True, "Paused": False, "Restarting": False},
                "NetworkSettings": {"Networks": {
                    f"{project}_{key}": {"NetworkID": networks[key]} for key in keys}},
            }
        for key, identifier in networks.items():
            responses["/networks/" + identifier] = {
                "Id": identifier, "Name": f"{project}_{key}", "Driver": "bridge",
                "Internal": True, "Scope": "local",
                "Labels": {"com.docker.compose.project": project, "com.docker.compose.network": key,
                           "operlith.netstats.fixture": token},
                "Containers": {containers["target"]: {}, containers["peer_" + key]: {}},
            }

        def verify(data):
            with patch.object(proxy.base, "get_json", side_effect=lambda _, path: data[path]):
                return proxy.verify_resources(None, project, token, containers, networks)

        self.assertEqual(set(verify(responses)), set(proxy.SERVICES))
        for field, value in (("Internal", False), ("Containers", {}), ("Driver", "other")):
            changed = deepcopy(responses)
            changed["/networks/" + networks["a"]][field] = value
            with self.subTest(field=field), self.assertRaises(ValueError):
                verify(changed)


if __name__ == "__main__":
    unittest.main()
