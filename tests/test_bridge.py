"""Unit tests for the TinyTuya UI Python bridge (run with unittest)."""

from __future__ import annotations

import json
import os
import tempfile
import unittest

from tinytuya_ui_bridge import cloud_ops, exchange, schema
from tinytuya_ui_bridge.errors import BridgeError, cloud_hint


SPEC_RESULT = {
    "category": "dj",
    "functions": [
        {"code": "switch_led", "dp_id": 20, "type": "Boolean", "values": "{}"},
        {"code": "work_mode", "dp_id": 21, "type": "Enum", "values": "{\"range\":[\"white\",\"colour\",\"scene\",\"music\"]}"},
        {"code": "bright_value", "dp_id": 22, "type": "Integer", "values": "{\"min\":10,\"max\":1000,\"scale\":0,\"step\":1}"},
        {"code": "colour_data", "dp_id": 24, "type": "Json", "values": "{}"},
    ],
    "status": [
        {"code": "switch_led", "dp_id": 20, "type": "Boolean", "values": "{}"},
        {"code": "work_mode", "dp_id": 21, "type": "Enum", "values": "{\"range\":[\"white\",\"colour\",\"scene\",\"music\"]}"},
        {"code": "bright_value", "dp_id": 22, "type": "Integer", "values": "{\"min\":10,\"max\":1000,\"scale\":0,\"step\":1}"},
        {"code": "temp_value", "dp_id": 23, "type": "Integer", "values": "{\"min\":0,\"max\":1000,\"scale\":0,\"step\":1}"},
        {"code": "colour_data", "dp_id": 24, "type": "Json", "values": "{}"},
    ],
}

RAW_DEVICE = {
    "id": "bf1234567890abcdef",
    "name": "Living room lamp",
    "local_key": "0123456789abcdef",
    "ip": "192.168.1.50",
    "mac": "aa:bb:cc:dd:ee:ff",
    "online": True,
    "product_id": "prod123",
    "product_name": "Smart Bulb",
    "category": "dj",
    "version": "3.4",
    "last_ip": "192.168.1.49",
    "uid": "uid-1",
    "sub": False,
    "icon": "https://example.invalid/icon.png",
    "active_time": 1700000000,
    "update_time": 1700000100,
}


class FakeCloud:
    def __init__(self):
        self.token = "token"
        self.error = None
        self.calls = []
        self.getdevices_raw = {"success": True, "result": [RAW_DEVICE, {"id": "missing-key-device", "name": "Plug", "local_key": "fedcba9876543210"}]}
        self.fail_dps_for = {"plug"}

    def _devices(self):
        return [
            {
                "name": "Living room lamp",
                "id": RAW_DEVICE["id"],
                "key": RAW_DEVICE["local_key"],
                "mac": RAW_DEVICE["mac"],
                "uuid": "uuid-1",
                "sn": "sn-1",
                "category": "dj",
                "product_name": "Smart Bulb",
                "product_id": "prod123",
                "biz_type": 0,
                "model": "L1",
                "sub": False,
                "icon": "https://example.invalid/icon.png",
                "version": "3.4",
                "last_ip": "192.168.1.49",
            },
            {
                "name": "Plug",
                "id": "plug",
                "key": "fedcba9876543210",
                "mac": "",
                "category": "cz",
                "product_name": "Smart Plug",
                "product_id": "prod456",
                "version": "3.3",
            },
            {"name": "Living room lamp (duplicate)", "id": RAW_DEVICE["id"], "key": "x"},
            {"name": "", "id": "", "key": ""},
        ]

    def getdevices(self, verbose=False):
        self.calls.append("getdevices")
        return self._devices()

    def getdps(self, deviceid=None):
        self.calls.append(("getdps", deviceid))
        if deviceid == "plug":
            return {"success": False, "code": 2009, "msg": "not support this device"}
        return {"success": True, "result": SPEC_RESULT}

    def getfunctions(self, deviceid=None):
        self.calls.append(("getfunctions", deviceid))
        return {"success": True, "result": {"functions": SPEC_RESULT["functions"]}}

    def getproperties(self, deviceid=None):
        self.calls.append(("getproperties", deviceid))
        return {"success": True, "result": {"category": "dj", "functions": SPEC_RESULT["functions"], "status": SPEC_RESULT["status"]}}

    def getstatus(self, deviceid=None):
        self.calls.append(("getstatus", deviceid))
        if deviceid == "plug":
            return {"success": True, "result": [{"code": "switch_1", "value": True}]}
        return {"success": True, "result": [{"code": "switch_led", "value": True}, {"code": "bright_value", "value": 500}]}

    def getconnectstatus(self, deviceid=None):
        self.calls.append(("getconnectstatus", deviceid))
        return deviceid == RAW_DEVICE["id"]

    def sendcommand(self, deviceid=None, commands=None, uri="iot-03/devices/"):
        self.calls.append(("sendcommand", deviceid, commands))
        return {"success": True, "result": True}

    def getdevicelog(self, deviceid=None, start=None, **kwargs):
        self.calls.append(("getdevicelog", deviceid, start, kwargs))
        return {"success": True, "result": {"logs": [{"event_id": "1", "event_time": 1700000000000, "event_type": 7, "event_data": "{\"code\":\"switch_led\",\"value\":true}"}], "has_next": False}}


class SchemaTests(unittest.TestCase):
    def test_normalize_schema_merges_status_and_functions(self):
        items = schema.normalize_schema(SPEC_RESULT)
        self.assertEqual([i["dp"] for i in items], ["20", "21", "22", "23", "24"])
        sw = items[0]
        self.assertTrue(sw["in_status"] and sw["in_functions"])
        self.assertEqual(sw["code"], "switch_led")
        self.assertEqual(sw["type"], "Boolean")
        self.assertIsInstance(sw["values"], dict)
        # temp_value is report-only
        temp = items[3]
        self.assertTrue(temp["in_status"])
        self.assertFalse(temp["in_functions"])
        self.assertEqual(temp["values"]["max"], 1000)
        # Enum range decoded
        self.assertEqual(items[1]["values"]["range"], ["white", "colour", "scene", "music"])

    def test_normalize_schema_string_dp_and_sorting(self):
        spec = {
            "functions": [{"code": "night_light", "type": "Boolean", "values": "{}"}],
            "status": [
                {"code": "alpha", "type": "String", "values": "{\"maxlen\":10}"},
                {"code": "switch", "dp_id": "2", "type": "Boolean", "values": "{}"},
                {"code": "switch", "dp_id": 10, "type": "Boolean", "values": "{}"},
            ],
        }
        items = schema.normalize_schema(spec)
        self.assertEqual([i["dp"] for i in items], ["2", "10", "alpha", "night_light"])
        self.assertEqual(items[2]["dp_id"], None)
        self.assertEqual(items[3]["in_functions"], True)

    def test_build_mapping(self):
        mapping = schema.build_mapping(SPEC_RESULT)
        self.assertIn("22", mapping)
        self.assertEqual(mapping["22"]["code"], "bright_value")
        self.assertTrue(mapping["22"]["in_functions"])
        self.assertIn("24", mapping)
        self.assertEqual(mapping["24"]["raw_values"], "{}")

    def test_extract_cloud_dps_variants(self):
        self.assertEqual(schema.extract_cloud_dps({"result": [{"code": "a", "value": 1}]}), {"a": 1})
        self.assertEqual(schema.extract_cloud_dps({"result": {"dps": {"1": True}}}), {"1": True})
        self.assertEqual(schema.extract_cloud_dps({"result": {"status": [{"code": "x", "value": "y"}]}}), {"x": "y"})
        self.assertEqual(schema.extract_cloud_dps(None), {})

    def test_normalize_base_device(self):
        dev = {"name": " Lamp ", "id": "d1", "key": "k", "mac": "m", "version": 3.3}
        raw = {"local_key": "k2", "ip": "10.0.0.2", "online": False, "uid": "u1", "extra": 1}
        rec = schema.normalize_base_device(dev, raw)
        self.assertEqual(rec["name"], "Lamp")
        self.assertEqual(rec["local_key"], "k")
        self.assertEqual(rec["ip"], "10.0.0.2")
        self.assertIs(rec["online_cloud"], False)
        self.assertEqual(rec["uid"], "u1")
        self.assertEqual(rec["raw_device"]["extra"], 1)
        rec2 = schema.normalize_base_device({"id": "d2"}, {"local_key": "k2", "online": True})
        self.assertEqual(rec2["local_key"], "k2")
        self.assertIs(rec2["online_cloud"], True)


class CloudOpsTests(unittest.TestCase):
    def setUp(self):
        self._orig_make_cloud = cloud_ops.make_cloud
        cloud_ops.make_cloud = lambda creds: FakeCloud()

    def tearDown(self):
        cloud_ops.make_cloud = self._orig_make_cloud

    def test_cloud_sync(self):
        events = []
        res = cloud_ops.cloud_sync(
            {"credentials": {"region": "eu", "api_key": "k", "api_secret": "s"}},
            lambda stage, data: events.append((stage, data)),
        )
        self.assertEqual(res["total"], 2)
        self.assertEqual(len(res["devices"]), 2)
        lamp, plug = res["devices"]
        self.assertEqual(lamp["id"], RAW_DEVICE["id"])
        self.assertEqual(lamp["local_key"], "0123456789abcdef")
        self.assertEqual(lamp["ip"], "192.168.1.50")
        self.assertEqual(lamp["last_ip"], "192.168.1.49")
        self.assertIs(lamp["online_cloud"], True)
        self.assertEqual(len(lamp["schema"]), 5)
        self.assertEqual(lamp["cloud_dps"], {"switch_led": True, "bright_value": 500})
        self.assertEqual(lamp["errors"], [])
        self.assertEqual(lamp["raw_device"]["product_name"], "Smart Bulb")
        # Plug: specification not supported, but status/online still work
        self.assertEqual(plug["schema"], [])
        self.assertIs(plug["online_cloud"], False)
        self.assertEqual(plug["cloud_dps"], {"switch_1": True})
        self.assertTrue(any(e["field"] == "dps" and "not support" in e["message"] for e in plug["errors"]))
        stages = [e[0] for e in events]
        self.assertIn("sync.started", stages)
        self.assertEqual(stages.count("sync.device"), 2)
        self.assertEqual(len(res["raw"]["getdevices"]["result"]), 2)

    def test_cloud_sync_without_extended_calls(self):
        res = cloud_ops.cloud_sync(
            {"credentials": {"region": "eu", "api_key": "k", "api_secret": "s"}},
            None,
        )
        self.assertEqual(len(res["devices"]), 2)

    def test_cloud_command_and_logs(self):
        res = cloud_ops.cloud_command(
            {
                "credentials": {"region": "eu", "api_key": "k", "api_secret": "s"},
                "device_id": "d1",
                "payload": {"commands": [{"code": "switch_led", "value": True}]},
            }
        )
        self.assertTrue(res["response"]["success"])
        logs = cloud_ops.cloud_logs(
            {"credentials": {"region": "eu", "api_key": "k", "api_secret": "s"}, "device_id": "d1", "days": 2}
        )
        self.assertEqual(len(logs["logs"]), 1)
        self.assertEqual(logs["days"], 2)

    def test_bad_region(self):
        with self.assertRaises(BridgeError) as ctx:
            cloud_ops.normalize_credentials({"region": "mars", "api_key": "k", "api_secret": "s"})
        self.assertEqual(ctx.exception.code, "bad_region")

    def test_missing_credentials(self):
        with self.assertRaises(BridgeError) as ctx:
            cloud_ops.normalize_credentials({"region": "eu", "api_key": "", "api_secret": "s"})
        self.assertEqual(ctx.exception.code, "missing_credentials")


class ExchangeParserTests(unittest.TestCase):
    def test_parse_55aa_frame(self):
        # header: prefix 55aa, seq 1, cmd 10 (DP_QUERY), length 8; body 8 zero bytes (crc+suffix style)
        import struct

        frame = struct.pack(">4I", 0x55AA, 1, 10, 8) + b"\x00" * 8
        info = exchange.parse_frame_bytes(frame)
        self.assertEqual(info["prefix"], "0x000055AA")
        self.assertEqual(info["seqno"], 1)
        self.assertEqual(info["cmd"], 10)
        self.assertEqual(info["cmd_name"], "DP_QUERY")
        self.assertEqual(info["length_bytes"], 24)
        self.assertEqual(info["declared_length"], 8)

    def test_parse_6699_frame(self):
        import struct

        frame = struct.pack(">IHIII", 0x6699, 0, 7, 8, 20) + b"\x00" * 20
        info = exchange.parse_frame_bytes(frame)
        self.assertEqual(info["prefix"], "0x00006699")
        self.assertEqual(info["seqno"], 7)
        self.assertEqual(info["cmd_name"], "STATUS")
        self.assertIsNone(info["retcode"])

    def test_recorder_ignores_secret_log_lines_and_parses_frames(self):
        rec = exchange.ExchangeRecorder()
        import logging
        import struct

        tx = struct.pack(">4I", 0x55AA, 1, 10, 8) + b"\x00" * 8
        logger = logging.getLogger("test.exchange.recorder")
        logger.setLevel(logging.DEBUG)
        logger.propagate = False
        logger.addHandler(logging.NullHandler())
        rec.handle(logger.makeRecord("x", logging.DEBUG, __file__, 0, "[dev] " + "payload encrypted=%r", (tx.hex().encode(),), None))
        rec.handle(logger.makeRecord("x", logging.DEBUG, __file__, 0, "[dev] received data=%r", (tx.hex().encode(),), None))
        rec.handle(logger.makeRecord("x", logging.DEBUG, __file__, 0, "Session key negotiate success! session key: b'secretsecretsecr'", (), None))
        rec.handle(logger.makeRecord("x", logging.DEBUG, __file__, 0, "Timeout in _send_receive() - retry 1 / 2", (), None))
        out = rec.to_dict()
        self.assertEqual(len(out["frames"]), 2)
        self.assertEqual(out["frames"][0]["dir"], "tx")
        self.assertEqual(out["frames"][1]["dir"], "rx")
        self.assertEqual(out["frames"][1]["retcode"], 0)
        # secret-bearing lines are never included; only whitelisted notes
        dumped = json.dumps(out)
        self.assertNotIn("secretsecretsecr", dumped)
        self.assertEqual([n["kind"] for n in out["notes"]], ["timeout_retry"])


class HintTests(unittest.TestCase):
    def test_hints(self):
        self.assertEqual(cloud_hint("sign invalid"), "credentials")
        self.assertEqual(cloud_hint("Cloud _gettoken() failed: 'clientId is invalid'"), "credentials")
        self.assertEqual(cloud_hint("permission denied"), "permission")
        self.assertEqual(cloud_hint("too many requests"), "rate_limit")
        self.assertEqual(cloud_hint("Read timed out"), "network")
        self.assertEqual(cloud_hint("not support this device"), "not_supported")
        self.assertIsNone(cloud_hint("something else"))


if __name__ == "__main__":
    unittest.main()
