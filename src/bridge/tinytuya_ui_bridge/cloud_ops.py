"""Cloud operations built on top of tinytuya.Cloud."""

from __future__ import annotations

import datetime as _dt
import time
import uuid
from typing import Any, Callable

from .errors import BridgeError, classify_exception, cloud_error, is_tuya_error, text_of
from .schema import (
    build_mapping,
    extract_cloud_dps,
    normalize_base_device,
    normalize_schema,
)
from .tinytuya_loader import get_tinytuya

CLOUD_TIMEOUT_SECONDS = 30
_HTTP_PATCHED = False

REGIONS = ("eu", "us", "us-e", "eu-w", "in", "sg", "cn")


def _utcnow() -> str:
    return _dt.datetime.now(_dt.timezone.utc).isoformat(timespec="seconds").replace("+00:00", "Z")


def _patch_requests_timeout() -> None:
    """tinytuya calls requests without a timeout; add a sane default so the UI never hangs."""
    global _HTTP_PATCHED
    if _HTTP_PATCHED:
        return
    try:
        import requests

        original = requests.Session.request

        def request_with_timeout(self, method, url, **kwargs):
            if kwargs.get("timeout") is None:
                kwargs["timeout"] = CLOUD_TIMEOUT_SECONDS
            return original(self, method, url, **kwargs)

        requests.Session.request = request_with_timeout  # type: ignore[assignment]
        _HTTP_PATCHED = True
    except Exception:
        # requests is required by tinytuya for cloud features; if it is missing the
        # real error will surface when Cloud() is created.
        pass


def normalize_credentials(creds: Any) -> dict:
    if not isinstance(creds, dict):
        raise BridgeError("bad_params", "Missing cloud credentials")
    region = str(creds.get("region") or "").strip().lower()
    if region not in REGIONS:
        raise BridgeError("bad_region", f"Unsupported region: {region or '(empty)'}")
    api_key = str(creds.get("api_key") or "").strip()
    api_secret = str(creds.get("api_secret") or "").strip()
    if not api_key or not api_secret:
        raise BridgeError("missing_credentials", "API Access ID and API Access Secret are required")
    return {
        "region": region,
        "api_key": api_key,
        "api_secret": api_secret,
        "api_device_id": str(creds.get("api_device_id") or "").strip(),
    }


def make_cloud(creds: Any):
    """Create a tinytuya.Cloud instance and verify that an access token was obtained."""
    _patch_requests_timeout()
    tinytuya = get_tinytuya()
    c = normalize_credentials(creds)
    try:
        cloud = tinytuya.Cloud(
            apiRegion=c["region"],
            apiKey=c["api_key"],
            apiSecret=c["api_secret"],
            apiDeviceID=c["api_device_id"] or None,
            new_sign_algorithm=True,
        )
    except BridgeError:
        raise
    except Exception as exc:
        raise classify_exception(exc) from exc
    if not getattr(cloud, "token", None):
        err = getattr(cloud, "error", None)
        raise cloud_error(err or {"msg": "Unable to obtain Tuya Cloud token"}, "authentication")
    return cloud


def _call(cloud, fn: Callable, *args, **kwargs):
    """Run a tinytuya Cloud call, converting exceptions to BridgeError."""
    try:
        return fn(*args, **kwargs)
    except BridgeError:
        raise
    except Exception as exc:
        raise classify_exception(exc) from exc


def _raise_if_error(result: Any, context: str = "cloud") -> None:
    if result is None:
        raise BridgeError("cloud_error", f"Empty response from Tuya Cloud ({context})", hint="network")
    if is_tuya_error(result):
        raise cloud_error(result, context)
    if isinstance(result, dict) and result.get("success") is False:
        raise cloud_error(result, context)


def _error_text(result: Any) -> str:
    return text_of(result) or "Unknown error"


def _error_code(result: Any) -> str:
    if isinstance(result, dict):
        for key in ("code", "Err"):
            if result.get(key) is not None:
                return str(result[key])
    return ""


def _nonfatal_error(field: str, result: Any, hint: str | None = None) -> dict:
    return {
        "field": field,
        "code": _error_code(result),
        "message": _error_text(result),
        "hint": hint or "",
    }


def _enrich_device(cloud, record: dict, options: dict) -> None:
    """Fetch specifications and status for one device, storing raw and normalised data."""
    tinytuya = get_tinytuya()
    dev_id = record["id"]
    errors: list[dict] = []

    def call(field: str, fn: Callable, ctx: str):
        try:
            resp = _call(cloud, fn)
        except BridgeError as exc:
            errors.append({"field": field, "code": exc.code, "message": exc.message, "hint": exc.hint or ""})
            return None
        if is_tuya_error(resp) or (isinstance(resp, dict) and resp.get("success") is False):
            errors.append(_nonfatal_error(field, resp))
            return None
        return resp

    # --- core: DP specification (defines the device schema) ---
    spec = call("dps", lambda: cloud.getdps(dev_id), "device specification")
    if isinstance(spec, dict):
        record["spec"] = spec
        result = spec.get("result")
        if isinstance(result, dict):
            record["schema"] = normalize_schema(result)
            record["raw_schema"] = build_mapping(result)
            if not record.get("category") and result.get("category"):
                record["category"] = str(result.get("category"))

    # --- optional extended cloud data ---
    if options.get("functions", True):
        funcs = call("functions", lambda: cloud.getfunctions(dev_id), "functions")
        if funcs is not None:
            record["functions"] = funcs
    else:
        record["functions"] = None

    if options.get("properties", True):
        props = call("properties", lambda: cloud.getproperties(dev_id), "properties")
        if props is not None:
            record["properties"] = props
    else:
        record["properties"] = None

    if options.get("status", True):
        status = call("status", lambda: cloud.getstatus(dev_id), "device status")
        if status is not None:
            record["cloud_status"] = status
            record["cloud_dps"] = extract_cloud_dps(status)
    else:
        record["cloud_status"] = None
        record["cloud_dps"] = {}

    if options.get("online", True):
        try:
            online = _call(cloud, cloud.getconnectstatus, dev_id)
            if isinstance(online, bool):
                record["online_cloud"] = online
            elif is_tuya_error(online) or (isinstance(online, dict) and online.get("success") is False):
                errors.append(_nonfatal_error("online", online))
                record["online_cloud"] = None
            else:
                record["online_cloud"] = None
        except BridgeError as exc:
            errors.append({"field": "online", "code": exc.code, "message": exc.message, "hint": exc.hint or ""})
            record["online_cloud"] = None

    # Prefer the raw cloud `online` flag as a fallback when connect status failed.
    if record.get("online_cloud") is None:
        raw = record.get("raw_device") or {}
        if isinstance(raw.get("online"), bool):
            record["online_cloud"] = raw["online"]

    record["errors"] = errors
    record["fetched_at"] = _utcnow()


def cloud_sync(params: dict, emit: Callable[[str, dict], None] | None = None) -> dict:
    """Fetch the whole device list and enrich every device with cloud information."""
    creds = params.get("credentials")
    opts = params.get("options") if isinstance(params.get("options"), dict) else {}
    options = {
        "functions": bool(opts.get("functions", True)),
        "properties": bool(opts.get("properties", True)),
        "status": bool(opts.get("status", True)),
        "online": bool(opts.get("online", True)),
    }

    cloud = make_cloud(creds)
    started = time.monotonic()
    devices = _call(cloud, cloud.getdevices)
    _raise_if_error(devices, "device list")
    if not isinstance(devices, list):
        raise BridgeError("cloud_error", "Unexpected device list format from Tuya Cloud", details=devices)

    raw = getattr(cloud, "getdevices_raw", None)
    if not isinstance(raw, dict):
        raw = {}
    raw_by_id: dict[str, dict] = {}
    raw_list = raw.get("result") if isinstance(raw.get("result"), list) else []
    for item in raw_list:
        if isinstance(item, dict) and item.get("id"):
            raw_by_id[str(item["id"])] = item

    # De-duplicate by device id (the cloud API can return the same device twice
    # when a device is shared between several users).
    unique: list[dict] = []
    seen: set[str] = set()
    for dev in devices:
        if not isinstance(dev, dict):
            continue
        dev_id = str(dev.get("id") or "")
        if not dev_id or dev_id in seen:
            continue
        seen.add(dev_id)
        unique.append(dev)

    total = len(unique)
    if emit:
        emit("sync.started", {"total": total})

    result_devices: list[dict] = []
    delay_ms = opts.get("delay_ms", 0)
    try:
        delay = max(0, min(2000, int(delay_ms or 0))) / 1000.0
    except Exception:
        delay = 0.0

    for index, dev in enumerate(unique, start=1):
        dev_id = str(dev.get("id") or "")
        record = normalize_base_device(dev, raw_by_id.get(dev_id))
        if not record["id"]:
            continue
        if emit:
            emit("sync.device.progress", {"index": index, "total": total, "device_id": dev_id, "name": record["name"]})
        _enrich_device(cloud, record, options)
        result_devices.append(record)
        if emit:
            emit("sync.device", {"index": index, "total": total, "device": record})
        if delay and index < total:
            time.sleep(delay)

    return {
        "devices": result_devices,
        "raw": {"getdevices": raw},
        "fetched_at": _utcnow(),
        "total": total,
        "duration_ms": int((time.monotonic() - started) * 1000),
        "options": options,
    }


def cloud_refresh_device(params: dict) -> dict:
    """Re-fetch cloud info for a single device."""
    creds = params.get("credentials")
    device = params.get("device")
    if not isinstance(device, dict) or not device.get("id"):
        raise BridgeError("bad_params", "Missing device")
    opts = params.get("options") if isinstance(params.get("options"), dict) else {}
    options = {
        "functions": bool(opts.get("functions", True)),
        "properties": bool(opts.get("properties", True)),
        "status": bool(opts.get("status", True)),
        "online": bool(opts.get("online", True)),
    }
    cloud = make_cloud(creds)
    record = dict(device)
    record["errors"] = []
    _enrich_device(cloud, record, options)
    return {"device": record, "fetched_at": _utcnow()}


def cloud_status(params: dict) -> dict:
    """Fetch the current cloud status and online flag for one device."""
    creds = params.get("credentials")
    device_id = str(params.get("device_id") or "").strip()
    if not device_id:
        raise BridgeError("bad_params", "Missing device_id")
    cloud = make_cloud(creds)
    out: dict[str, Any] = {"device_id": device_id, "errors": []}
    try:
        status = _call(cloud, cloud.getstatus, device_id)
        if is_tuya_error(status) or (isinstance(status, dict) and status.get("success") is False):
            out["errors"].append(_nonfatal_error("status", status))
        else:
            out["cloud_status"] = status
            out["cloud_dps"] = extract_cloud_dps(status)
    except BridgeError as exc:
        out["errors"].append({"field": "status", "code": exc.code, "message": exc.message, "hint": exc.hint or ""})
    try:
        online = _call(cloud, cloud.getconnectstatus, device_id)
        if isinstance(online, bool):
            out["online_cloud"] = online
        else:
            out["errors"].append(_nonfatal_error("online", online))
    except BridgeError as exc:
        out["errors"].append({"field": "online", "code": exc.code, "message": exc.message, "hint": exc.hint or ""})
    out["fetched_at"] = _utcnow()
    return out


def cloud_command(params: dict) -> dict:
    """Send a cloud command. ``payload`` is the JSON body passed to Cloud.sendcommand()."""
    creds = params.get("credentials")
    device_id = str(params.get("device_id") or "").strip()
    payload = params.get("payload")
    if not device_id:
        raise BridgeError("bad_params", "Missing device_id")
    if not isinstance(payload, dict) or not payload:
        raise BridgeError("bad_params", "Missing command payload")
    cloud = make_cloud(creds)
    resp = _call(cloud, cloud.sendcommand, device_id, payload)
    if is_tuya_error(resp) or (isinstance(resp, dict) and resp.get("success") is False):
        raise cloud_error(resp, "command")
    return {"response": resp, "sent": payload}


def cloud_logs(params: dict) -> dict:
    """Fetch device activity logs from the cloud."""
    creds = params.get("credentials")
    device_id = str(params.get("device_id") or "").strip()
    if not device_id:
        raise BridgeError("bad_params", "Missing device_id")
    try:
        days = max(1, min(7, int(params.get("days") or 1)))
    except Exception:
        days = 1
    try:
        size = max(0, min(500, int(params.get("size") or 100)))
    except Exception:
        size = 100
    cloud = make_cloud(creds)
    resp = _call(
        cloud,
        cloud.getdevicelog,
        device_id,
        start=-days,
        size=size,
        max_fetches=5,
    )
    _raise_if_error(resp, "device log")
    result = resp.get("result") if isinstance(resp, dict) else None
    logs = result.get("logs") if isinstance(result, dict) and isinstance(result.get("logs"), list) else []
    return {"response": resp, "logs": logs, "days": days, "fetched_at": _utcnow()}
