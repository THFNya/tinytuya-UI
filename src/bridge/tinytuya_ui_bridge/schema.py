"""Normalisation of Tuya device/specification/status data for the UI."""

from __future__ import annotations

import json
from typing import Any


def parse_values(raw: Any) -> Any:
    """Tuya returns the ``values`` member as a JSON-encoded string; decode it."""
    if isinstance(raw, str):
        text = raw.strip()
        if not text:
            return {}
        try:
            return json.loads(text)
        except Exception:
            return raw
    if raw is None:
        return {}
    return raw


def _as_bool(value: Any) -> bool:
    if isinstance(value, bool):
        return value
    if isinstance(value, (int, float)):
        return value != 0
    if isinstance(value, str):
        return value.strip().lower() in ("1", "true", "yes", "on")
    return bool(value)


def _dp_int(value: Any) -> int | None:
    try:
        if isinstance(value, bool):
            return None
        if isinstance(value, int):
            return value
        if isinstance(value, str) and value.strip().lstrip("-").isdigit():
            return int(value.strip())
    except Exception:
        pass
    return None


def normalize_schema(spec_result: Any) -> list[dict]:
    """Merge ``status`` and ``functions`` lists into one schema per DP.

    Each item contains the numeric/string DP key, the cloud ``code``, data type,
    decoded ``values`` and flags telling whether the DP is reported and/or
    controllable.  Ordering is: numeric DPs ascending, then string keys.
    """
    if not isinstance(spec_result, dict):
        return []

    items: dict[str, dict] = {}
    order: list[str] = []

    def add(entries: Any, in_status: bool, in_functions: bool) -> None:
        if not isinstance(entries, list):
            return
        for entry in entries:
            if not isinstance(entry, dict):
                continue
            code = entry.get("code")
            if code is None or str(code) == "":
                code = entry.get("id")
            if code is None:
                continue
            code = str(code)
            dp_raw = entry.get("dp_id", entry.get("id"))
            if dp_raw is None or str(dp_raw) == "":
                dp_key = code
                dp_num = _dp_int(code)
            else:
                dp_num = _dp_int(dp_raw)
                dp_key = str(dp_num) if dp_num is not None else str(dp_raw).strip()
                if dp_key == "":
                    dp_key = code
            if dp_key not in items:
                items[dp_key] = {
                    "dp": dp_key,
                    "dp_id": dp_num,
                    "code": code,
                    "codes": [code],
                    "type": None,
                    "values": {},
                    "values_raw": None,
                    "in_status": False,
                    "in_functions": False,
                    "raw": [],
                }
                order.append(dp_key)
            item = items[dp_key]
            if code not in item["codes"]:
                item["codes"].append(code)
            if in_status:
                item["in_status"] = True
            if in_functions:
                item["in_functions"] = True
            type_name = entry.get("type")
            # Prefer the definition that carries useful values information.
            if item["type"] is None or (not item["values"] and type_name):
                item["type"] = type_name
                item["values"] = parse_values(entry.get("values"))
                item["values_raw"] = entry.get("values")
            item["raw"].append(entry)

    add(spec_result.get("status"), True, False)
    add(spec_result.get("functions"), False, True)

    def sort_key(key: str):
        num = _dp_int(key)
        if num is not None:
            return (0, num, key)
        return (1, 0, key)

    out = [items[k] for k in sorted(order, key=sort_key)]
    for item in out:
        if not item["codes"]:
            item["codes"] = [item["code"]]
        if not item["code"]:
            item["code"] = item["codes"][0]
    return out


def build_mapping(spec_result: Any) -> dict:
    """Build the same code->DP mapping that tinytuya's Cloud.getmapping() uses."""
    mapping: dict[str, dict] = {}
    if not isinstance(spec_result, dict):
        return mapping
    for list_name in ("status", "functions"):
        entries = spec_result.get(list_name)
        if not isinstance(entries, list):
            continue
        for entry in entries:
            if not isinstance(entry, dict) or "code" not in entry:
                continue
            code = entry.get("code")
            key = code if "dp_id" not in entry or entry.get("dp_id") is None else str(entry.get("dp_id"))
            if str(key) in mapping:
                existing = mapping[str(key)]
                # Remember aliases / additional capabilities from the second list.
                if code and code not in existing.get("codes", []):
                    existing.setdefault("codes", [existing.get("code", code)]).append(code)
                if list_name == "functions":
                    existing["in_functions"] = True
                else:
                    existing["in_status"] = True
                continue
            data = {
                "code": code,
                "type": entry.get("type"),
                "values": parse_values(entry.get("values")),
                "in_status": list_name == "status",
                "in_functions": list_name == "functions",
                "codes": [code],
            }
            if str(entry.get("type", "")).lower() == "json":
                data["raw_values"] = entry.get("values")
            mapping[str(key)] = data
    return mapping


def extract_cloud_dps(status_response: Any) -> dict:
    """Extract a ``code -> value`` map from a Cloud.getstatus() response."""
    if not isinstance(status_response, dict):
        return {}
    result = status_response.get("result")
    if isinstance(result, dict):
        if isinstance(result.get("dps"), dict):
            return {str(k): v for k, v in result["dps"].items()}
        # iot-03 sometimes wraps the list into {"status": [...]}.
        if isinstance(result.get("status"), list):
            result = result["status"]
        else:
            return {}
    if isinstance(result, list):
        out: dict[str, Any] = {}
        for entry in result:
            if not isinstance(entry, dict):
                continue
            code = entry.get("code")
            if code is None:
                continue
            out[str(code)] = entry.get("value")
        return out
    return {}


def normalize_local_dps(response: Any) -> dict:
    """Extract runtime DPs from a local tinytuya status response."""
    if not isinstance(response, dict):
        return {}
    dps = response.get("dps")
    if isinstance(dps, dict):
        return {str(k): v for k, v in dps.items()}
    data = response.get("data")
    if isinstance(data, dict) and isinstance(data.get("dps"), dict):
        return {str(k): v for k, v in data["dps"].items()}
    return {}


def normalize_local_status(response: Any) -> dict:
    """Return data point values keyed by DP id, merging v3.4-style wrappers."""
    dps = normalize_local_dps(response)
    return dps


def _str(value: Any) -> str:
    if value is None:
        return ""
    if isinstance(value, bool):
        return "true" if value else "false"
    return str(value)


def normalize_base_device(dev: Any, raw_device: Any = None) -> dict:
    """Convert a Cloud.getdevices() entry plus its raw cloud record into the app model."""
    dev = dev if isinstance(dev, dict) else {}
    raw = raw_device if isinstance(raw_device, dict) else {}

    def pick(*keys: str) -> Any:
        for source in (dev, raw):
            for key in keys:
                if key in source and source[key] not in (None, ""):
                    return source[key]
        return None

    local_key = pick("key", "local_key") or ""
    version = pick("version") or ""
    ip = _str(raw.get("ip") or dev.get("ip") or "")
    last_ip = _str(pick("last_ip"))
    name = _str(pick("name")).strip()
    sub = _as_bool(dev.get("sub", raw.get("sub", False)))
    online_raw = raw.get("online")
    online_cloud = online_raw if isinstance(online_raw, bool) else None

    uid = pick("uid")
    if uid is None and isinstance(raw.get("owner_id"), str):
        uid = raw.get("owner_id")

    record = {
        "id": _str(pick("id")),
        "name": name,
        "local_key": _str(local_key),
        "mac": _str(pick("mac")),
        "uuid": _str(pick("uuid")),
        "sn": _str(pick("sn")),
        "category": _str(pick("category")),
        "product_name": _str(pick("product_name")),
        "product_id": _str(pick("product_id")),
        "biz_type": _str(pick("biz_type")),
        "model": _str(pick("model")),
        "sub": sub,
        "icon": _str(pick("icon")),
        "version": _str(version),
        "last_ip": last_ip,
        "ip": ip,
        "node_id": _str(pick("node_id")),
        "gateway_id": _str(pick("gateway_id")),
        "uid": _str(uid),
        "online_cloud": online_cloud,
        "cloud_status": None,
        "cloud_dps": {},
        "functions": None,
        "properties": None,
        "spec": None,
        "schema": [],
        "raw_schema": {},
        "errors": [],
        "raw_device": raw if raw else None,
        "fetched_at": "",
    }
    return record
