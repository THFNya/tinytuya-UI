"""Local LAN operations: discovery, status polling, commands and live monitoring."""

from __future__ import annotations

import contextlib
import io
import threading
import time
from typing import Any

from .errors import BridgeError, is_tuya_error
from .exchange import exchange_session
from .schema import normalize_local_status
from .tinytuya_loader import get_tinytuya

SUPPORTED_VERSIONS = (3.1, 3.2, 3.3, 3.4, 3.5)
DEFAULT_VERSION = 3.3
DEFAULT_TIMEOUT = 2.5
DEFAULT_RETRIES = 1
DEFAULT_RETRY_DELAY = 0.4

LOCAL_ACTIONS = ("status", "set_value", "set_multiple", "updatedps", "heartbeat", "detect_dps", "product")

# Active live-monitor tokens -> cancellation event.  A separate RPC
# (local.monitor_stop) can cancel a running monitor without closing the bridge.
_MONITOR_LOCK = threading.Lock()
_MONITOR_CANCEL: dict[str, threading.Event] = {}

MAX_MONITOR_FRAMES = 80
MONITOR_HEARTBEAT_INTERVAL = 4.0
MONITOR_STATUS_INTERVAL = 8.0
MONITOR_MIN_DURATION = 5.0
MONITOR_MAX_DURATION = 300.0


def _as_float(value: Any, default: float) -> float:
    try:
        return float(str(value).strip().replace(",", "."))
    except Exception:
        return default


def _as_int(value: Any, default: int) -> int:
    try:
        return int(float(str(value).strip()))
    except Exception:
        return default


def _version_hint(version: float) -> str:
    return f"{version:.1f}"


def _now_iso() -> str:
    return time.strftime("%Y-%m-%dT%H:%M:%S%z")


def _discover(params: dict) -> dict:
    tinytuya = get_tinytuya()
    scantime = _as_float(params.get("scantime"), 4.0)
    scantime = max(1.0, min(20.0, scantime))
    want_ids = params.get("want_ids")
    if isinstance(want_ids, list) and want_ids:
        want_ids = [str(x) for x in want_ids if x]
    else:
        want_ids = None

    # `import tinytuya` does not expose the scanner submodule as an attribute;
    # import it explicitly (after the overlay-aware tinytuya import above).
    import importlib

    scanner = importlib.import_module("tinytuya.scanner")
    captured = io.StringIO()
    started = time.monotonic()
    try:
        with contextlib.redirect_stdout(captured):
            results = scanner.devices(
                verbose=False,
                scantime=scantime,
                color=False,
                poll=False,
                forcescan=False,
                byID=True,
                show_timer=False,
                discover=True,
                wantids=want_ids,
                assume_yes=True,
            )
    except Exception as exc:
        raise BridgeError("discover_failed", f"{type(exc).__name__}: {exc}") from exc
    duration_ms = int((time.monotonic() - started) * 1000)

    devices: list[dict] = []
    raw: dict[str, Any] = {}
    if isinstance(results, dict):
        for key, item in results.items():
            if not isinstance(item, dict):
                continue
            dev_id = str(item.get("gwId") or item.get("id") or key or "")
            entry = {
                "id": dev_id,
                "ip": str(item.get("ip") or ""),
                "version": str(item.get("version") or ""),
                "product_key": str(item.get("productKey") or ""),
                "name": str(item.get("name") or ""),
                "mac": str(item.get("mac") or ""),
                "has_key": bool(item.get("key")),
            }
            devices.append(entry)
            # Do not expose broadcast keys (if any) in raw; only harmless fields.
            raw[dev_id] = {
                k: v
                for k, v in item.items()
                if k in ("ip", "gwId", "version", "productKey", "name", "mac")
            }
    return {"devices": devices, "raw": raw, "duration_ms": duration_ms, "scantime": scantime}


def local_discover(params: dict) -> dict:
    return _discover(params or {})


def local_find(params: dict) -> dict:
    params = params or {}
    device_id = str(params.get("device_id") or "").strip()
    if not device_id:
        raise BridgeError("bad_params", "Missing device_id")
    res = _discover({"scantime": params.get("scantime", 5.0), "want_ids": [device_id]})
    found = next((d for d in res["devices"] if d["id"] == device_id), None)
    return {"found": found, "result": res}


def _make_device(tinytuya, kwargs: dict, preserve_spaces: bool):
    """Create a tinytuya.Device, tolerating older versions without preserve_spaces."""
    try:
        return tinytuya.Device(preserve_spaces=preserve_spaces, **kwargs)
    except TypeError:
        dev = tinytuya.Device(**kwargs)
        if preserve_spaces and hasattr(dev, "set_preserve_spaces"):
            dev.set_preserve_spaces(True)
        return dev


def _tune_device(dev) -> None:
    try:
        dev.set_socketRetryDelay(DEFAULT_RETRY_DELAY)
        dev.set_retry(True)
    except Exception:
        pass


def _build_device(dev_cfg: dict, settings: dict, tinytuya, gateway_cfg: dict | None = None):
    """Build the tinytuya device object.

    For Zigbee/sub-devices (``gateway_cfg`` is present) this returns
    ``(child, gateway)``: the child is addressed by ``cid`` (node_id) and routes
    every request through the parent gateway's IP, local key and protocol
    version.  For ordinary Wi-Fi devices it returns ``(device, None)``.
    """
    dev_id = str(dev_cfg.get("id") or "").strip()
    if not dev_id:
        raise BridgeError("bad_params", "Missing device id")

    timeout = max(0.5, min(30.0, _as_float(settings.get("timeout"), DEFAULT_TIMEOUT)))
    retries = max(1, min(10, _as_int(settings.get("retries"), DEFAULT_RETRIES)))
    preserve_spaces = bool(settings.get("preserve_spaces", False))
    port = max(1, min(65535, _as_int(settings.get("port"), 6668)))

    if isinstance(gateway_cfg, dict):
        gw_id = str(gateway_cfg.get("id") or dev_cfg.get("gateway_id") or "").strip()
        gw_key = str(gateway_cfg.get("local_key") or gateway_cfg.get("key") or "").strip()
        gw_address = str(gateway_cfg.get("ip") or gateway_cfg.get("address") or "").strip()
        cid = str(dev_cfg.get("cid") or dev_cfg.get("node_id") or "").strip()
        if not gw_id:
            raise BridgeError("gateway_missing", "Parent gateway (gateway_id) is unknown for this Zigbee device")
        if not gw_key:
            raise BridgeError("gateway_no_key", f"Local key of the parent gateway {gw_id} is not available")
        if not gw_address or gw_address.lower() in ("auto", "0.0.0.0"):
            raise BridgeError("gateway_no_ip", f"IP address of the parent gateway {gw_id} is not known")
        if not cid:
            raise BridgeError("no_cid", "Zigbee device has no node_id (CID) to address it through the gateway")

        version_raw = settings.get("version") or gateway_cfg.get("version") or DEFAULT_VERSION
        version = _as_float(version_raw, DEFAULT_VERSION)
        if version not in SUPPORTED_VERSIONS:
            raise BridgeError("bad_version", f"Unsupported protocol version: {version_raw}")

        parent_kwargs: dict[str, Any] = dict(
            dev_id=gw_id,
            address=gw_address,
            local_key=gw_key,
            dev_type="default",
            connection_timeout=timeout,
            version=version,
            persist=False,
            connection_retry_limit=retries,
            connection_retry_delay=DEFAULT_RETRY_DELAY,
            port=port,
        )
        parent = _make_device(tinytuya, parent_kwargs, preserve_spaces)
        _tune_device(parent)
        try:
            child_kwargs: dict[str, Any] = dict(
                dev_id=dev_id,
                cid=cid,
                parent=parent,
                connection_timeout=timeout,
            )
            child = _make_device(tinytuya, child_kwargs, preserve_spaces)
            _tune_device(child)
        except Exception:
            try:
                parent.close()
            except Exception:
                pass
            raise
        return child, parent

    local_key = str(dev_cfg.get("local_key") or dev_cfg.get("key") or "").strip()
    address = str(settings.get("address") or dev_cfg.get("ip") or "").strip()
    if not local_key:
        raise BridgeError("no_key", "Local key is not available for this device")
    if not address or address.lower() in ("auto", "0.0.0.0"):
        raise BridgeError("no_ip", "Device IP address is not known")

    version_raw = settings.get("version") or dev_cfg.get("version") or DEFAULT_VERSION
    version = _as_float(version_raw, DEFAULT_VERSION)
    if version not in SUPPORTED_VERSIONS:
        raise BridgeError("bad_version", f"Unsupported protocol version: {version_raw}")

    kwargs: dict[str, Any] = dict(
        dev_id=dev_id,
        address=address,
        local_key=local_key,
        dev_type="default",
        connection_timeout=timeout,
        version=version,
        persist=False,
        connection_retry_limit=retries,
        connection_retry_delay=DEFAULT_RETRY_DELAY,
        port=port,
    )
    dev = _make_device(tinytuya, kwargs, preserve_spaces)
    _tune_device(dev)
    return dev, None


def _effective_for(
    dev,
    parent,
    requested_version: float | None = None,
    gateway_cfg: dict | None = None,
    dev_cfg: dict | None = None,
) -> dict:
    """Describe the connection that was actually used (for the UI and logs)."""
    root = parent if parent is not None else dev
    if parent is not None:
        # Rust classifies gateway children as "zigbee" or "ir_rf" (virtual IR/RF device).
        kind = str((dev_cfg or {}).get("via_kind") or "zigbee")
        if kind not in ("zigbee", "ir_rf", "gateway"):
            kind = "gateway"
        child_type = kind
    else:
        child_type = getattr(dev, "dev_type", "") or ""
    effective: dict[str, Any] = {
        "address": getattr(root, "address", "") or "",
        "version": getattr(root, "version", None),
        "dev_type": child_type,
    }
    if requested_version is not None:
        effective["requested_version"] = f"{requested_version:.1f}"
    if parent is not None:
        effective["via_gateway"] = getattr(parent, "id", "") or (str((gateway_cfg or {}).get("id") or ""))
        effective["cid"] = getattr(dev, "cid", "") or ""
    return effective


def _parse_value_from_text(text: str, type_name: str | None) -> Any:
    """Fallback conversion when the caller sends values as strings."""
    if not isinstance(text, str):
        return text
    t = (type_name or "").lower()
    s = text.strip()
    if t == "boolean":
        return s.lower() in ("1", "true", "yes", "on", "вкл")
    if t in ("value", "integer"):
        try:
            return int(float(s.replace(",", ".")))
        except Exception:
            return s
    if t == "json":
        import json

        return json.loads(s)
    return text


def _dispatch(dev, action: str, params: dict) -> Any:
    if action == "status":
        return dev.status()
    if action == "set_value":
        dp = params.get("dp")
        if dp is None or str(dp) == "":
            raise BridgeError("bad_params", "Missing dp")
        value = params.get("value")
        if "value_text" in params and value is None:
            value = _parse_value_from_text(str(params.get("value_text")), params.get("type"))
        return dev.set_value(str(dp), value)
    if action == "set_multiple":
        data = params.get("data")
        if not isinstance(data, dict) or not data:
            raise BridgeError("bad_params", "Missing data object")
        return dev.set_multiple_values({str(k): v for k, v in data.items()})
    if action == "updatedps":
        index = params.get("index")
        if index is None:
            index = [1]
        if not isinstance(index, list):
            index = [index]
        try:
            index = [int(x) for x in index]
        except Exception:
            raise BridgeError("bad_params", "updatedps expects a list of DP numbers")
        return dev.updatedps(index)
    if action == "heartbeat":
        return dev.heartbeat(nowait=False)
    if action == "detect_dps":
        return dev.detect_available_dps()
    if action == "product":
        if hasattr(dev, "product"):
            return dev.product()
        raise BridgeError("unsupported", "product() is not available in this tinytuya version")
    raise BridgeError("unknown_action", f"Unknown local action: {action}")


AUTO_VERSION_ACTIONS = ("status", "updatedps", "heartbeat", "detect_dps", "product", "monitor")
RETRYABLE_TUYA_ERRORS = {"904", "914", "908"}
MAX_VERSION_ATTEMPTS = 4


def _normalize_version(value: Any, default: float = 0.0) -> float:
    try:
        v = float(str(value).strip().replace(",", "."))
    except Exception:
        return default
    return round(v, 1)


def _attempt_versions(params: dict, settings: dict, dev_cfg: dict, action: str, base_version: Any = None) -> list[float]:
    """Requested protocol version first, then fallbacks for read-only operations.

    Tuya devices often do not expose their LAN protocol version in the cloud, and
    picking the wrong version produces Err 904/914 even when the local key is
    correct.  For read-only actions (status, heartbeat, updatedps, product,
    detect_dps, monitor) it is safe to retry with other versions when the device
    answers with a protocol/key error.  The discovered version is tried first.
    """
    requested = _normalize_version(base_version or settings.get("version") or dev_cfg.get("version") or DEFAULT_VERSION, DEFAULT_VERSION)
    if requested not in SUPPORTED_VERSIONS:
        requested = DEFAULT_VERSION
    attempts: list[float] = [requested]
    if not bool(params.get("auto_version", True)) or action not in AUTO_VERSION_ACTIONS:
        return attempts
    raw = params.get("fallback_versions")
    candidates: list[Any] = list(raw) if isinstance(raw, list) else []
    candidates += [3.4, 3.5, 3.1, 3.2]
    for item in candidates:
        v = _normalize_version(item, 0.0)
        if v in SUPPORTED_VERSIONS and v not in attempts:
            attempts.append(v)
        if len(attempts) >= MAX_VERSION_ATTEMPTS:
            break
    return attempts


def _evaluate_attempt(
    action: str,
    result: Any,
    exc: BaseException | None,
    effective: dict,
    exchange: dict,
    duration_ms: int,
) -> dict:
    out: dict[str, Any] = {
        "action": action,
        "ok": False,
        "response": None,
        "error": None,
        "warning": None,
        "dps": {},
        "exchange": exchange,
        "effective": effective,
        "duration_ms": duration_ms,
        "finished_at": _now_iso(),
        "tried_versions": [],
        "version_switched": False,
    }

    if exc is not None:
        out["error"] = {
            "type": "exception",
            "kind": type(exc).__name__,
            "message": str(exc) or type(exc).__name__,
        }
        return out

    out["response"] = result
    if is_tuya_error(result):
        payload = result.get("Payload")
        out["error"] = {
            "type": "tuya",
            "err": str(result.get("Err") or ""),
            "message": str(result.get("Error") or "Device error"),
            "payload": payload if isinstance(payload, (str, int, float)) else None,
        }
        return out

    if action in ("status", "detect_dps"):
        if result is None:
            out["error"] = {"type": "no_response", "message": "No response payload from device"}
            return out
        dps = normalize_local_status(result) if action == "status" else (result if isinstance(result, dict) else {})
        out["dps"] = dps
        out["ok"] = True
        return out

    if action == "set_value":
        out["ok"] = True
        if result is None:
            out["warning"] = "empty_ack"
        else:
            dps = normalize_local_status(result)
            if dps:
                out["dps"] = dps
        return out

    if action in ("set_multiple", "updatedps"):
        out["ok"] = True
        if result is None:
            out["warning"] = "empty_ack"
        else:
            dps = normalize_local_status(result)
            if dps:
                out["dps"] = dps
        return out

    if action == "heartbeat":
        out["ok"] = True
        return out

    if action == "product":
        out["ok"] = result is not None
        if result is None:
            out["error"] = {"type": "no_response", "message": "No response payload from device"}
        return out

    out["ok"] = True
    return out


def _is_retryable(out: dict) -> bool:
    err = out.get("error") or {}
    return err.get("type") == "tuya" and str(err.get("err") or "") in RETRYABLE_TUYA_ERRORS


def local_run(params: dict) -> dict:
    """Run a local operation and return response, structured exchange log and device details."""
    params = params or {}
    action = str(params.get("action") or "status").strip().lower()
    if action not in LOCAL_ACTIONS:
        raise BridgeError("unknown_action", f"Unknown local action: {action}")
    dev_cfg = params.get("device") if isinstance(params.get("device"), dict) else {}
    settings = params.get("settings") if isinstance(params.get("settings"), dict) else {}
    gateway_cfg = params.get("gateway") if isinstance(params.get("gateway"), dict) else None
    tinytuya = get_tinytuya()

    attempts = _attempt_versions(params, settings, dev_cfg, action)
    tried: list[str] = []
    first_failure: dict | None = None
    last_out: dict | None = None

    for index, ver in enumerate(attempts):
        attempt_settings = dict(settings)
        attempt_settings["version"] = f"{ver:.1f}"
        started = time.monotonic()
        dev = None
        parent = None
        exc: BaseException | None = None
        result: Any = None
        effective: dict[str, Any] = {}

        with exchange_session() as recorder:
            try:
                dev, parent = _build_device(dev_cfg, attempt_settings, tinytuya, gateway_cfg)
                effective = _effective_for(dev, parent, ver, gateway_cfg, dev_cfg)
                result = _dispatch(dev, action, params)
            except BridgeError:
                if parent is not None:
                    try:
                        parent.close()
                    except Exception:
                        pass
                raise
            except Exception as e:  # network errors, timeouts, JSON decoding issues
                exc = e
            finally:
                if dev is not None:
                    try:
                        updated = _effective_for(dev, parent, None, gateway_cfg, dev_cfg)
                        updated["requested_version"] = f"{ver:.1f}"
                        updated["cmd_retcode"] = getattr(parent if parent is not None else dev, "cmd_retcode", None)
                        effective.update({k: v for k, v in updated.items() if v is not None or k not in effective})
                        dev.close()
                    except Exception:
                        pass
                if parent is not None:
                    try:
                        parent.close()
                    except Exception:
                        pass

        duration_ms = int((time.monotonic() - started) * 1000)
        tried.append(f"{ver:.1f}")
        out = _evaluate_attempt(action, result, exc, effective, recorder.to_dict(), duration_ms)
        out["tried_versions"] = list(tried)
        last_out = out

        if out["ok"]:
            # If a fallback version worked, report it so the UI can remember it.
            out["version_switched"] = index > 0
            return out

        if first_failure is None:
            first_failure = out

        if not _is_retryable(out):
            break

    final = first_failure or last_out
    if final is None:  # pragma: no cover - defensive, attempts is never empty
        raise BridgeError("bridge_exception", "No protocol versions were attempted")
    final["tried_versions"] = list(tried)
    final["version_switched"] = False
    return final


def _trim_exchange(exchange: dict) -> dict:
    frames = exchange.get("frames") or []
    if len(frames) > MAX_MONITOR_FRAMES:
        frames = frames[-MAX_MONITOR_FRAMES:]
    return {"frames": list(frames), "notes": list(exchange.get("notes") or [])}


def local_monitor(params: dict, emit=None) -> dict:
    """Listen to a persistent local connection and report DP changes live.

    The device socket is kept open, a lightweight heartbeat is sent every few
    seconds and a status query is made periodically.  Every DP value that appears
    or changes is emitted as a ``monitor.dps`` event (with ``old``/``new``); the
    final result is a regular local result so it can be stored in the Exchange
    log.  Works for Wi-Fi devices and (through the parent gateway, by CID) for
    Zigbee sub-devices.
    """
    params = dict(params or {})
    dev_cfg = params.get("device") if isinstance(params.get("device"), dict) else {}
    settings = params.get("settings") if isinstance(params.get("settings"), dict) else {}
    gateway_cfg = params.get("gateway") if isinstance(params.get("gateway"), dict) else None
    duration = max(MONITOR_MIN_DURATION, min(MONITOR_MAX_DURATION, _as_float(params.get("duration"), 30.0)))
    token = str(params.get("token") or f"monitor-{dev_cfg.get('id', 'device')}")
    cancel = threading.Event()
    with _MONITOR_LOCK:
        _MONITOR_CANCEL[token] = cancel

    def send(stage: str, data: dict) -> None:
        if emit is not None:
            try:
                emit(stage, data)
            except Exception:
                pass

    tinytuya = get_tinytuya()
    base_version = None
    if isinstance(gateway_cfg, dict):
        base_version = settings.get("version") or gateway_cfg.get("version")
    attempts = _attempt_versions(params, settings, dev_cfg, "monitor", base_version=base_version)
    tried: list[str] = []
    first_failure: dict | None = None
    last_out: dict | None = None

    try:
        for index, ver in enumerate(attempts):
            if cancel.is_set():
                break
            attempt_settings = dict(settings)
            attempt_settings["version"] = f"{ver:.1f}"
            started = time.monotonic()
            dev = None
            parent = None
            exc: BaseException | None = None
            effective: dict[str, Any] = {}
            result: dict[str, Any] | None = None
            recorder = None

            with exchange_session() as recorder:
                try:
                    dev, parent = _build_device(dev_cfg, attempt_settings, tinytuya, gateway_cfg)
                    effective = _effective_for(dev, parent, ver, gateway_cfg, dev_cfg)
                    # Keep the socket open with a short read timeout so the loop stays responsive.
                    read_timeout = min(max(_as_float(settings.get("timeout"), DEFAULT_TIMEOUT), 0.5), 1.5)
                    for target in (parent, dev):
                        if target is None:
                            continue
                        try:
                            target.set_socketPersistent(True)
                            target.set_socketTimeout(read_timeout)
                            target.set_socketRetryLimit(1)
                            target.set_socketRetryDelay(DEFAULT_RETRY_DELAY)
                            target.set_retry(True)
                        except Exception:
                            pass
                    baseline = dev.status()
                    status_check = _evaluate_attempt("status", baseline, None, effective, {}, 0)
                    if not status_check["ok"]:
                        result = status_check
                        result["action"] = "monitor"
                        result["effective"] = effective
                        result["duration_ms"] = int((time.monotonic() - started) * 1000)
                    else:
                        current = dict(status_check.get("dps") or {})
                        tried_now = list(tried) + [f"{ver:.1f}"]
                        send(
                            "monitor.started",
                            {
                                "token": token,
                                "duration": duration,
                                "dps": current,
                                "address": effective.get("address") or "",
                                "version": effective.get("version"),
                                "via_gateway": effective.get("via_gateway"),
                                "cid": effective.get("cid"),
                                "tried_versions": tried_now,
                                "at": _now_iso(),
                            },
                        )
                        deadline = time.monotonic() + duration
                        last_heartbeat = time.monotonic()
                        last_status = time.monotonic()
                        updates = 0
                        changes_total = 0
                        expected_cid = str(effective.get("cid") or "")

                        def process(data: Any) -> None:
                            nonlocal updates, changes_total
                            if not isinstance(data, dict):
                                return
                            if parent is not None:
                                cid = data.get("cid")
                                if not cid and isinstance(data.get("data"), dict):
                                    cid = data["data"].get("cid")
                                # Gateway-own answers (or another child's answers) must not leak into the sub-device view.
                                if not cid or str(cid) != expected_cid:
                                    return
                            dps = normalize_local_status(data)
                            if not dps:
                                return
                            changes = []
                            for key, value in dps.items():
                                if key not in current or current[key] != value:
                                    changes.append({"dp": key, "old": current.get(key), "new": value})
                                current[key] = value
                            if changes:
                                updates += 1
                                changes_total += len(changes)
                                send(
                                    "monitor.dps",
                                    {
                                        "token": token,
                                        "dps": {c["dp"]: c["new"] for c in changes},
                                        "changes": changes,
                                        "index": updates,
                                        "at": _now_iso(),
                                    },
                                )

                        while time.monotonic() < deadline and not cancel.is_set():
                            try:
                                incoming = dev.receive()
                            except Exception:
                                incoming = None
                            process(incoming)
                            now = time.monotonic()
                            if now - last_heartbeat >= MONITOR_HEARTBEAT_INTERVAL and not cancel.is_set():
                                last_heartbeat = now
                                try:
                                    dev.heartbeat(nowait=True)
                                except Exception:
                                    pass
                            if now - last_status >= MONITOR_STATUS_INTERVAL and not cancel.is_set():
                                last_status = now
                                try:
                                    process(dev.status())
                                except Exception:
                                    pass

                        duration_ms = int((time.monotonic() - started) * 1000)
                        stop_note = "monitor_cancelled" if cancel.is_set() else None
                        result = {
                            "action": "monitor",
                            "ok": True,
                            "response": {
                                "dps": current,
                                "updates": updates,
                                "changes": changes_total,
                                "listened_ms": duration_ms,
                                "cancelled": cancel.is_set(),
                            },
                            "error": None,
                            "warning": stop_note,
                            "dps": current,
                            "exchange": {},
                            "effective": effective,
                            "duration_ms": duration_ms,
                            "finished_at": _now_iso(),
                            "tried_versions": tried_now,
                            "version_switched": index > 0,
                        }
                except BridgeError:
                    if parent is not None:
                        try:
                            parent.close()
                        except Exception:
                            pass
                    raise
                except Exception as e:
                    exc = e
                finally:
                    if result is None and exc is not None:
                        updated = _effective_for(dev, parent, None, gateway_cfg, dev_cfg) if (dev is not None or parent is not None) else effective
                        updated["requested_version"] = f"{ver:.1f}"
                        base = _evaluate_attempt("monitor", None, exc, updated, {}, int((time.monotonic() - started) * 1000))
                        base["tried_versions"] = list(tried) + [f"{ver:.1f}"]
                        result = base
                    if result is not None:
                        frames_notes = recorder.to_dict() if recorder is not None else {"frames": [], "notes": []}
                        result["exchange"] = _trim_exchange(frames_notes)
                    for target in (dev, parent):
                        if target is None:
                            continue
                        try:
                            target.set_socketPersistent(False)
                        except Exception:
                            pass
                        try:
                            target.close()
                        except Exception:
                            pass

            tried.append(f"{ver:.1f}")
            if result is None:
                result = {
                    "action": "monitor",
                    "ok": False,
                    "response": None,
                    "error": {"type": "no_response", "message": "Monitor ended without a result"},
                    "warning": None,
                    "dps": {},
                    "exchange": {"frames": [], "notes": []},
                    "effective": effective,
                    "duration_ms": int((time.monotonic() - started) * 1000),
                    "finished_at": _now_iso(),
                    "tried_versions": list(tried),
                    "version_switched": False,
                }
            result["tried_versions"] = list(tried)
            last_out = result
            if result.get("ok"):
                return result
            if first_failure is None:
                first_failure = result
            if not _is_retryable(result):
                break
            send("monitor.retry", {"tried_versions": list(tried), "next_version": f"{attempts[index + 1]:.1f}" if index + 1 < len(attempts) else None})

        final = first_failure or last_out
        if final is None:
            final = {
                "action": "monitor",
                "ok": False,
                "response": None,
                "error": {"type": "no_response", "message": "Monitor was cancelled before it started"},
                "warning": None,
                "dps": {},
                "exchange": {"frames": [], "notes": []},
                "effective": {"address": "", "version": None, "dev_type": ""},
                "duration_ms": 0,
                "finished_at": _now_iso(),
                "tried_versions": [],
                "version_switched": False,
            }
        final["tried_versions"] = list(tried)
        final["version_switched"] = False
        return final
    finally:
        with _MONITOR_LOCK:
            _MONITOR_CANCEL.pop(token, None)


def local_monitor_stop(params: dict) -> dict:
    token = str((params or {}).get("token") or "")
    with _MONITOR_LOCK:
        event = _MONITOR_CANCEL.get(token)
    if event is not None:
        event.set()
        return {"stopped": True, "token": token}
    return {"stopped": False, "token": token}
