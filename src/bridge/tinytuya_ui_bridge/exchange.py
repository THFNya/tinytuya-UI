"""Capture of the Tuya LAN protocol exchange from tinytuya's debug logging.

tinytuya logs every outgoing encrypted frame and every received raw frame at
DEBUG level.  Instead of forwarding the raw debug log (which can contain local
keys and session keys), we parse only the frame hex dumps and a small whitelist
of harmless status notes into a structured, UI-friendly session log.
"""

from __future__ import annotations

import datetime as _dt
import logging
import re
import struct
import threading
from typing import Any

PREFIX_55AA = 0x000055AA
PREFIX_6699 = 0x00006699

CMD_NAMES = {
    1: "AP_CONFIG",
    2: "ACTIVE",
    3: "SESS_KEY_NEG_START",
    4: "SESS_KEY_NEG_RESP",
    5: "SESS_KEY_NEG_FINISH",
    6: "UNBIND",
    7: "CONTROL",
    8: "STATUS",
    9: "HEART_BEAT",
    10: "DP_QUERY",
    11: "QUERY_WIFI",
    12: "TOKEN_BIND",
    13: "CONTROL_NEW",
    14: "ENABLE_WIFI",
    15: "WIFI_INFO",
    16: "DP_QUERY_NEW",
    17: "SCENE_EXECUTE",
    18: "UPDATEDPS",
    19: "UDP_NEW",
    20: "AP_CONFIG_NEW",
    35: "BOARDCAST_LPV34",
    37: "REQ_DEVINFO",
    64: "LAN_EXT_STREAM",
}

# Debug messages that are useful to show as log notes.  The second element is a
# short stable kind the UI can translate; messages themselves never include keys.
_NOTE_PATTERNS: list[tuple[re.Pattern[str], str]] = [
    (re.compile(r"^sending payload$"), "tx_payload"),
    (re.compile(r"^sending payload quick$"), "tx_payload"),
    (re.compile(r"^Timeout in _send_receive\(\) - retry (\d+) / (\d+)"), "timeout_retry"),
    (re.compile(r"^Network connection error in _send_receive\(\) - retry (\d+) / (\d+)"), "network_retry"),
    (re.compile(r"^socket unable to connect \((timeout|exception)\) - retry (\d+)/(\d+)"), "connect_retry"),
    (re.compile(r"^Exceeded tinytuya send retry limit"), "retry_limit"),
    (re.compile(r"^received null payload"), "empty_payload"),
    (re.compile(r"^received null payload \(.*?\), fetch new one - (\d+) retries remaining"), "empty_payload_retry"),
    (re.compile(r"^session key negotiation failed"), "session_negotiation_failed"),
    (re.compile(r"^session key negotiation step 2 failed"), "session_negotiation_failed"),
    (re.compile(r"^session key negotiation step 2 returned wrong command"), "session_negotiation_failed"),
    (re.compile(r"^Status request returned an error"), "status_error_hint"),
    (re.compile(r"^_decode_payload\(\) failed!"), "decode_failed"),
    (re.compile(r"^error unpacking or decoding tuya JSON payload"), "decode_failed"),
    (re.compile(r"^Device22 detected and updated"), "device22_detected"),
    (re.compile(r"^status\(\) entry \(dev_type is (.+)\)$"), "status_start"),
]

_ANSI_RE = re.compile(r"\x1b\[[0-9;]*m")
_PREFIX_RE = re.compile(r"^\[[^\]]*\]\s*")
_TX_RE = re.compile(r"^payload(?: \[\d+\])? encrypted=b'([0-9a-fA-F]+)'$")
_TX_HEX_RE = re.compile(r"^payload(?: \[\d+\])? encrypted=(?:0x)?([0-9a-fA-F]{16,})$")
_RX_RE = re.compile(r"^received data=b'([0-9a-fA-F]+)'$")
_RX_HEX_RE = re.compile(r"^received data=(?:0x)?([0-9a-fA-F]{16,})$")


def now_iso() -> str:
    return _dt.datetime.now().astimezone().isoformat(timespec="milliseconds")


def cmd_name(cmd: int | None) -> str:
    if cmd is None:
        return "?"
    return CMD_NAMES.get(cmd, f"CMD_{cmd}")


def parse_frame_bytes(data: bytes) -> dict:
    """Decode the cleartext Tuya frame header for display (no decryption)."""
    info: dict[str, Any] = {
        "length_bytes": len(data),
        "prefix": None,
        "seqno": None,
        "cmd": None,
        "cmd_name": "?",
        "declared_length": None,
        "retcode": None,
        "body_hex": "",
    }
    if len(data) < 16:
        info["body_hex"] = data.hex()
        return info
    prefix = struct.unpack(">I", data[:4])[0]
    info["prefix"] = f"0x{prefix:08X}"
    if prefix == PREFIX_55AA and len(data) >= 16:
        _, seqno, cmd, declared = struct.unpack(">IIII", data[:16])
        info.update(
            seqno=seqno,
            cmd=cmd,
            cmd_name=cmd_name(cmd),
            declared_length=declared,
            body_hex=data[16:].hex(),
        )
        # Received 55AA frames start their body with a 4-byte return code.
        if len(data) >= 20:
            info["retcode"] = struct.unpack(">I", data[16:20])[0]
    elif prefix == PREFIX_6699 and len(data) >= 18:
        _, _unknown, seqno, cmd, declared = struct.unpack(">IHIII", data[:18])
        info.update(
            seqno=seqno,
            cmd=cmd,
            cmd_name=cmd_name(cmd),
            declared_length=declared,
            body_hex=data[18:].hex(),
        )
    else:
        info["body_hex"] = data[16:].hex()
    return info


def _normalise_message(msg: str) -> str:
    msg = _ANSI_RE.sub("", msg)
    msg = _PREFIX_RE.sub("", msg, count=1)
    return msg.strip()


class ExchangeRecorder:
    """Collects one local session. Use as a context manager (thread-local routing)."""

    def __init__(self) -> None:
        self.frames: list[dict] = []
        self.notes: list[dict] = []
        self._message_counts: dict[str, int] = {}

    def handle(self, record: logging.LogRecord) -> None:
        try:
            raw_msg = record.getMessage()
        except Exception:
            return
        msg = _normalise_message(raw_msg)
        ts = _dt.datetime.fromtimestamp(record.created).astimezone().isoformat(timespec="milliseconds")

        m = _TX_RE.match(msg) or _TX_HEX_RE.match(msg)
        if m:
            self._add_frame(ts, "tx", m.group(1))
            return
        m = _RX_RE.match(msg) or _RX_HEX_RE.match(msg)
        if m:
            self._add_frame(ts, "rx", m.group(1))
            return

        for pattern, kind in _NOTE_PATTERNS:
            m = pattern.match(msg)
            if not m:
                continue
            # Collapse repeated identical "sending payload" notes; frames already show them.
            count = self._message_counts.get(kind, 0) + 1
            self._message_counts[kind] = count
            if kind == "tx_payload":
                return
            note: dict[str, Any] = {"t": ts, "kind": kind, "message": msg[:240]}
            groups = [g for g in m.groups() if g is not None]
            if groups:
                note["args"] = groups
            self.notes.append(note)
            return

    def _add_frame(self, ts: str, direction: str, hexstr: str) -> None:
        try:
            data = bytes.fromhex(hexstr)
        except ValueError:
            return
        info = parse_frame_bytes(data)
        entry = {
            "t": ts,
            "dir": direction,
            "frame_hex": data.hex(),
            "length_bytes": info["length_bytes"],
            "prefix": info["prefix"],
            "seqno": info["seqno"],
            "cmd": info["cmd"],
            "cmd_name": info["cmd_name"],
            "declared_length": info["declared_length"],
            "body_hex": info["body_hex"],
        }
        if direction == "rx" and info["prefix"] == "0x000055AA":
            entry["retcode"] = info["retcode"]
        self.frames.append(entry)

    def to_dict(self) -> dict:
        return {"frames": list(self.frames), "notes": list(self.notes)}


class _Router(logging.Handler):
    def emit(self, record: logging.LogRecord) -> None:
        recorder = getattr(_ROUTE, "recorder", None)
        if recorder is not None:
            try:
                recorder.handle(record)
            except Exception:
                pass


_ROUTE = threading.local()
_INSTALLED = False


def _install_router() -> None:
    global _INSTALLED
    if _INSTALLED:
        return
    logger = logging.getLogger("tinytuya")
    logger.setLevel(logging.DEBUG)
    logger.propagate = False
    logger.addHandler(_Router(level=logging.DEBUG))
    _INSTALLED = True


class exchange_session:
    """Context manager that routes tinytuya debug records of this thread to a recorder."""

    def __init__(self) -> None:
        self.recorder = ExchangeRecorder()
        self._previous = None

    def __enter__(self) -> ExchangeRecorder:
        _install_router()
        self._previous = getattr(_ROUTE, "recorder", None)
        _ROUTE.recorder = self.recorder
        return self.recorder

    def __exit__(self, exc_type, exc, tb) -> None:
        _ROUTE.recorder = self._previous
