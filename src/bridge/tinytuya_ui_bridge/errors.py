"""Error helpers for the TinyTuya UI bridge."""

from __future__ import annotations

from typing import Any


class BridgeError(Exception):
    """An error that is safe and useful to show in the UI."""

    def __init__(self, code: str, message: str, hint: str | None = None, details: Any = None):
        super().__init__(message)
        self.code = str(code or "error")
        self.message = str(message or "Unknown error")
        self.hint = hint
        self.details = details

    def to_dict(self) -> dict:
        out: dict[str, Any] = {"code": self.code, "message": self.message}
        if self.hint:
            out["hint"] = self.hint
        if self.details is not None:
            out["details"] = self.details
        return out


def is_tuya_error(value: Any) -> bool:
    """Return True for tinytuya's error_json() dictionaries."""
    return isinstance(value, dict) and "Error" in value and "Err" in value


def text_of(value: Any) -> str:
    """Extract a readable message from an arbitrary tinytuya/API response."""
    if value is None:
        return ""
    if isinstance(value, str):
        return value
    if isinstance(value, dict):
        parts: list[str] = []
        for key in ("msg", "message", "Error", "error", "Payload", "payload"):
            item = value.get(key)
            if item:
                parts.append(text_of(item))
        if parts:
            return "; ".join(parts)
        try:
            import json

            return json.dumps(value, ensure_ascii=False)[:800]
        except Exception:
            return str(value)[:800]
    if isinstance(value, BaseException):
        return f"{type(value).__name__}: {value}"
    return str(value)


def cloud_hint(text: str) -> str | None:
    """Classify common Tuya cloud errors into a stable hint code for the UI."""
    t = (text or "").lower()
    if not t:
        return None
    if any(x in t for x in ("sign invalid", "invalid sign", "signature", "invalid client", "client_id", "clientid", "client id", "access id", "accessid", "secret")):
        return "credentials"
    if any(x in t for x in ("permission", "not authorized", "unauthorized", "no permission", "access denied")):
        return "permission"
    if any(x in t for x in ("token", "login", "session")):
        return "token"
    if any(x in t for x in ("frequency", "too many", "rate limit", "quota", "limit exceeded")):
        return "rate_limit"
    if any(x in t for x in ("timeout", "timed out", "max retries", "connection", "network", "resolve", "proxy")):
        return "network"
    if "not support" in t:
        return "not_supported"
    if any(x in t for x in ("does not exist", "not exist", "not found", "not bind", "not belong")):
        return "not_found"
    return None


def cloud_error(value: Any, context: str = "cloud") -> BridgeError:
    """Build a BridgeError from tinytuya Cloud errors."""
    text = text_of(value) or "Tuya Cloud returned an error"
    hint = cloud_hint(text)
    if hint is None:
        hint = "permission" if context == "device list" else None
    return BridgeError("cloud_error", text, hint=hint, details=value if isinstance(value, (dict, list)) else None)


def classify_exception(exc: BaseException) -> BridgeError:
    """Classify an arbitrary exception raised while talking to the cloud."""
    name = type(exc).__name__
    text = f"{name}: {exc}"
    low = str(exc).lower()
    if "timed out" in low or "timeout" in low or name in ("Timeout", "ConnectTimeout", "ReadTimeout"):
        return BridgeError("cloud_network", text, hint="network")
    if any(x in low for x in ("connection", "max retries", "name resolution", "ssl", "proxy", "network")):
        return BridgeError("cloud_network", text, hint="network")
    return BridgeError("bridge_exception", text)
