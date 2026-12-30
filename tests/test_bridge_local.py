"""Integration tests of the bridge against the local fake Tuya device."""

from __future__ import annotations

import unittest
from unittest import mock

from fake_tuya_device import FakeTuyaDevice
from tinytuya_ui_bridge import local_ops

KEY = "0123456789abcdef"


class LocalOpsTests(unittest.TestCase):
    def _run(self, version, action, **extra):
        srv = FakeTuyaDevice("0123456789abcdef" + str(version).replace(".", ""), KEY, version=version, initial_dps={"1": False, "2": 10, "3": "white", "4": 80})
        srv.start()
        try:
            params = {
                "action": action,
                "device": {"id": srv.dev_id, "local_key": KEY, "version": version, "ip": "127.0.0.1"},
                "settings": {"address": "127.0.0.1", "version": version, "timeout": 1.5, "retries": 1, "port": srv.port},
            }
            params.update(extra)
            return local_ops.local_run(params), srv
        finally:
            srv.stop()

    def test_status_v33(self):
        res, _ = self._run(3.3, "status")
        self.assertTrue(res["ok"], res["error"])
        self.assertEqual(res["dps"], {"1": False, "2": 10, "3": "white", "4": 80})
        names = [(f["dir"], f["cmd_name"]) for f in res["exchange"]["frames"]]
        self.assertEqual(names, [("tx", "DP_QUERY"), ("rx", "STATUS")])
        rx = res["exchange"]["frames"][1]
        self.assertEqual(rx["retcode"], 0)
        self.assertEqual(res["effective"]["version"], 3.3)

    def test_status_v34_negotiates_session(self):
        res, _ = self._run(3.4, "status")
        self.assertTrue(res["ok"], res["error"])
        self.assertEqual(res["dps"], {"1": False, "2": 10, "3": "white", "4": 80})
        names = [f["cmd_name"] for f in res["exchange"]["frames"]]
        self.assertEqual(
            names,
            ["SESS_KEY_NEG_START", "SESS_KEY_NEG_RESP", "SESS_KEY_NEG_FINISH", "DP_QUERY_NEW", "STATUS"],
        )
        joined = str(res["exchange"])
        self.assertNotIn(KEY, joined)

    def test_set_value_and_multiple(self):
        for version in (3.3, 3.4):
            res, _ = self._run(version, "set_value", dp="1", value=True)
            self.assertTrue(res["ok"], res["error"])
            self.assertEqual(res["dps"]["1"], True)
            res2, _ = self._run(version, "set_multiple", data={"2": 55, "3": "colour"})
            self.assertTrue(res2["ok"], res2["error"])
            self.assertEqual(res2["dps"]["2"], 55)
            self.assertEqual(res2["dps"]["3"], "colour")

    def test_heartbeat_accepts_empty_ack(self):
        res, _ = self._run(3.3, "heartbeat")
        self.assertTrue(res["ok"], res["error"])
        self.assertIsNone(res["response"])

    def test_updatedps(self):
        res, _ = self._run(3.4, "updatedps", index=[1, 2])
        self.assertTrue(res["ok"], res["error"])
        self.assertEqual(res["dps"]["1"], False)

    def test_no_ip_is_reported(self):
        with self.assertRaises(Exception) as ctx:
            local_ops.local_run({"action": "status", "device": {"id": "x", "local_key": KEY}, "settings": {}})
        self.assertEqual(getattr(ctx.exception, "code", None), "no_ip")

    def test_discover_uses_scanner_submodule_and_sanitises_keys(self):
        # Regression: `tinytuya.scanner` is not an attribute of the package until
        # the submodule is imported explicitly.
        import tinytuya.scanner as scanner

        fake = {
            "gw1": {
                "ip": "192.168.1.50",
                "gwId": "gw1",
                "version": "3.3",
                "productKey": "pk1",
                "name": "Lamp",
                "mac": "aa:bb",
                "key": "super-secret-key",
            }
        }
        with mock.patch.object(scanner, "devices", return_value=fake) as patched:
            res = local_ops.local_discover({"scantime": 1.0, "want_ids": ["gw1"]})
        self.assertTrue(patched.called)
        self.assertEqual(len(res["devices"]), 1)
        dev = res["devices"][0]
        self.assertEqual(dev["id"], "gw1")
        self.assertEqual(dev["ip"], "192.168.1.50")
        self.assertEqual(dev["version"], "3.3")
        self.assertEqual(dev["product_key"], "pk1")
        self.assertTrue(dev["has_key"])
        # Broadcast keys must never be exposed in the discovery response.
        self.assertNotIn("super-secret-key", str(res))
        self.assertNotIn("key", res["raw"]["gw1"])

    def test_readonly_action_retries_other_protocol_versions(self):
        # Requested 3.4 against a real v3.3 device fails with a protocol error (914);
        # a read-only action should retry the fallback version 3.3 and succeed.
        srv = FakeTuyaDevice("fallbackdev00000001", KEY, version=3.3, initial_dps={"1": True, "2": 42})
        srv.start()
        try:
            params = {
                "action": "status",
                "device": {"id": srv.dev_id, "local_key": KEY, "version": 3.4, "ip": "127.0.0.1"},
                "settings": {"address": "127.0.0.1", "version": 3.4, "timeout": 1.5, "retries": 1, "port": srv.port},
                "fallback_versions": ["3.3"],
                "auto_version": True,
            }
            res = local_ops.local_run(params)
            self.assertTrue(res["ok"], res["error"])
            self.assertTrue(res["version_switched"])
            self.assertEqual(res["tried_versions"], ["3.4", "3.3"])
            self.assertEqual(res["effective"]["version"], 3.3)
            self.assertEqual(res["dps"], {"1": True, "2": 42})

            # Without auto_version the same request reports the protocol error.
            params["auto_version"] = False
            res2 = local_ops.local_run(params)
            self.assertFalse(res2["ok"])
            self.assertFalse(res2["version_switched"])
            self.assertEqual(res2["tried_versions"], ["3.4"])
            self.assertEqual(res2["error"]["type"], "tuya")
        finally:
            srv.stop()

    def test_zigbee_subdevice_is_routed_through_parent_gateway_by_cid(self):
        class FakeDevice:
            instances = []

            def __init__(self, **kwargs):
                self.kwargs = kwargs
                self.id = kwargs.get("dev_id")
                self.address = kwargs.get("address")
                self.version = kwargs.get("version")
                self.dev_type = kwargs.get("dev_type", "default")
                self.cid = kwargs.get("cid")
                self.parent = kwargs.get("parent")
                self.cmd_retcode = 0
                self.closed = False
                FakeDevice.instances.append(self)

            def set_socketRetryDelay(self, *_a, **_k):
                pass

            def set_retry(self, *_a, **_k):
                pass

            def status(self):
                return {"dps": {"1": 7, "4": 60}}

            def close(self):
                self.closed = True

        class FakeTinytuya:
            Device = FakeDevice

        params = {
            "action": "status",
            "device": {"id": "sub-1", "cid": "a4c1383c18fd6d77", "gateway_id": "gw-1", "version": "3.3"},
            "gateway": {"id": "gw-1", "local_key": KEY, "version": "3.3", "ip": "192.168.1.50"},
            "settings": {"address": "192.168.1.50", "version": "3.3", "timeout": 1.0, "retries": 1, "port": 6668},
        }
        with mock.patch.object(local_ops, "get_tinytuya", return_value=FakeTinytuya):
            res = local_ops.local_run(params)
        self.assertTrue(res["ok"], res["error"])
        self.assertEqual(res["dps"], {"1": 7, "4": 60})
        self.assertEqual(res["effective"]["address"], "192.168.1.50")
        self.assertEqual(res["effective"]["version"], 3.3)
        self.assertEqual(res["effective"]["dev_type"], "zigbee")
        self.assertEqual(res["effective"]["via_gateway"], "gw-1")
        self.assertEqual(res["effective"]["cid"], "a4c1383c18fd6d77")
        # First the gateway is created (own IP/key/version), then the child with cid + parent.
        self.assertEqual(len(FakeDevice.instances), 2)
        gw, child = FakeDevice.instances
        self.assertEqual(gw.kwargs["dev_id"], "gw-1")
        self.assertEqual(gw.kwargs["address"], "192.168.1.50")
        self.assertEqual(gw.kwargs["local_key"], KEY)
        self.assertEqual(child.kwargs["dev_id"], "sub-1")
        self.assertEqual(child.kwargs["cid"], "a4c1383c18fd6d77")
        self.assertIs(child.kwargs["parent"], gw)
        self.assertNotIn("local_key", child.kwargs)
        self.assertTrue(gw.closed)
        self.assertTrue(child.closed)

    def test_ir_virtual_gateway_child_reports_ir_rf_kind(self):
        class FakeDevice:
            def __init__(self, **kwargs):
                self.kwargs = kwargs
                self.id = kwargs.get("dev_id")
                self.address = kwargs.get("address")
                self.version = kwargs.get("version")
                self.dev_type = kwargs.get("dev_type", "default")
                self.cid = kwargs.get("cid")
                self.parent = kwargs.get("parent")
                self.cmd_retcode = 0

            def set_socketRetryDelay(self, *_a, **_k):
                pass

            def set_retry(self, *_a, **_k):
                pass

            def status(self):
                return {"dps": {"1": "off"}}

            def close(self):
                pass

        class FakeTinytuya:
            Device = FakeDevice

        params = {
            "action": "status",
            "device": {"id": "ac-1", "cid": "9ca60f275e82ee5a", "gateway_id": "ir-gw", "via_kind": "ir_rf"},
            "gateway": {"id": "ir-gw", "local_key": KEY, "version": "3.3", "ip": "192.168.1.60"},
            "settings": {"address": "192.168.1.60", "version": "3.3", "timeout": 1.0, "retries": 1, "port": 6668},
        }
        with mock.patch.object(local_ops, "get_tinytuya", return_value=FakeTinytuya):
            res = local_ops.local_run(params)
        self.assertTrue(res["ok"], res["error"])
        self.assertEqual(res["effective"]["dev_type"], "ir_rf")
        self.assertEqual(res["effective"]["via_gateway"], "ir-gw")
        self.assertEqual(res["effective"]["cid"], "9ca60f275e82ee5a")

    def test_zigbee_gateway_validation_errors(self):
        base = {
            "action": "status",
            "device": {"id": "sub-1", "cid": "cid-1", "gateway_id": "gw-1"},
            "settings": {"version": "3.3"},
        }
        cases = [
            ({"id": "gw-1", "ip": "192.168.1.50"}, "gateway_no_key"),
            ({"id": "gw-1", "local_key": KEY, "ip": ""}, "gateway_no_ip"),
        ]
        for gw, code in cases:
            params = dict(base)
            params["gateway"] = gw
            with self.assertRaises(Exception) as ctx:
                local_ops.local_run(params)
            self.assertEqual(getattr(ctx.exception, "code", None), code)
        params = dict(base)
        params["gateway"] = {"id": "", "local_key": KEY, "ip": "192.168.1.50"}
        params["device"] = {"id": "sub-1", "cid": "cid-1"}
        with self.assertRaises(Exception) as ctx:
            local_ops.local_run(params)
        self.assertEqual(getattr(ctx.exception, "code", None), "gateway_missing")
        params = dict(base)
        params["gateway"] = {"id": "gw-1", "local_key": KEY, "ip": "192.168.1.50"}
        params["device"] = {"id": "sub-1", "cid": "", "gateway_id": "gw-1"}
        with self.assertRaises(Exception) as ctx:
            local_ops.local_run(params)
        self.assertEqual(getattr(ctx.exception, "code", None), "no_cid")

    def test_monitor_emits_old_and_new_dp_values(self):
        class FakeMonitorDevice:
            instances = []

            def __init__(self, **kwargs):
                self.kwargs = kwargs
                self.id = kwargs.get("dev_id")
                self.address = kwargs.get("address")
                self.version = kwargs.get("version")
                self.dev_type = "default"
                self.cid = None
                self.parent = None
                self.status_calls = 0
                self.heartbeats = 0
                self.persistent = False
                self.closed = False
                FakeMonitorDevice.instances.append(self)

            def set_socketPersistent(self, flag):
                self.persistent = bool(flag)

            def set_socketTimeout(self, *_a):
                pass

            def set_socketRetryLimit(self, *_a):
                pass

            def set_socketRetryDelay(self, *_a):
                pass

            def set_retry(self, *_a):
                pass

            def status(self):
                self.status_calls += 1
                if self.status_calls == 1:
                    return {"dps": {"1": 1}}
                if self.status_calls == 2:
                    return {"dps": {"1": 2, "99": 5}}
                return {"dps": {"1": 2, "99": 5}}

            def receive(self):
                return None

            def heartbeat(self, nowait=True):
                self.heartbeats += 1

            def close(self):
                self.closed = True

        class FakeTinytuya:
            Device = FakeMonitorDevice

        events = []
        params = {
            "action": "monitor",
            "duration": 0.05,
            "token": "tok-1",
            "device": {"id": "dev-1", "local_key": KEY, "version": "3.3"},
            "settings": {"address": "127.0.0.1", "version": "3.3", "timeout": 0.5, "retries": 1, "port": 6668},
            "auto_version": False,
        }
        with mock.patch.object(local_ops, "get_tinytuya", return_value=FakeTinytuya), \
             mock.patch.object(local_ops, "MONITOR_MIN_DURATION", 0.05), \
             mock.patch.object(local_ops, "MONITOR_STATUS_INTERVAL", 0.0), \
             mock.patch.object(local_ops, "MONITOR_HEARTBEAT_INTERVAL", 0.0):
            res = local_ops.local_monitor(params, lambda stage, data: events.append((stage, data)))
        self.assertTrue(res["ok"], res["error"])
        self.assertEqual(res["action"], "monitor")
        self.assertEqual(res["dps"]["1"], 2)
        self.assertEqual(res["dps"]["99"], 5)
        self.assertEqual(res["response"]["updates"], 1)
        self.assertEqual(res["response"]["changes"], 2)
        stages = [e[0] for e in events]
        self.assertIn("monitor.started", stages)
        self.assertIn("monitor.dps", stages)
        change_events = [e[1] for e in events if e[0] == "monitor.dps"]
        self.assertTrue(change_events)
        changes = {c["dp"]: c for c in change_events[0]["changes"]}
        self.assertEqual(changes["1"]["old"], 1)
        self.assertEqual(changes["1"]["new"], 2)
        self.assertIsNone(changes["99"]["old"])
        self.assertEqual(changes["99"]["new"], 5)
        dev = FakeMonitorDevice.instances[0]
        self.assertFalse(dev.persistent)  # restored before close
        self.assertTrue(dev.closed)
        # Token is cleaned up after the monitor finishes.
        self.assertEqual(local_ops.local_monitor_stop({"token": "tok-1"})["stopped"], False)

    def test_wrong_key_returns_error_with_exchange(self):
        srv = FakeTuyaDevice("wrongkeydev", KEY, version=3.3)
        srv.start()
        try:
            res = local_ops.local_run(
                {
                    "action": "status",
                    "device": {"id": srv.dev_id, "local_key": "aaaaaaaaaaaaaaaa", "version": 3.3},
                    "settings": {"address": "127.0.0.1", "version": 3.3, "timeout": 1.0, "retries": 1, "port": srv.port},
                }
            )
            self.assertFalse(res["ok"])
            self.assertIsNotNone(res["error"])
            self.assertGreaterEqual(len(res["exchange"]["frames"]), 1)
        finally:
            srv.stop()


if __name__ == "__main__":
    unittest.main()
