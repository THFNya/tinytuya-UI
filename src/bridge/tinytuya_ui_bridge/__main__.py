"""JSON-lines RPC entry point for the TinyTuya UI bridge."""

from __future__ import annotations

import json
import logging
import sys
import threading
import time
import traceback

from . import __version__
from .errors import BridgeError
from .info import ping

_LOG = logging.getLogger("tinytuya_ui_bridge")

_write_lock = threading.Lock()
_proto_out = None


def _emit(payload: dict) -> None:
    global _proto_out
    data = json.dumps(payload, ensure_ascii=False, separators=(",", ":"), default=str).encode("utf-8") + b"\n"
    with _write_lock:
        out = _proto_out or sys.stdout.buffer
        try:
            out.write(data)
            out.flush()
        except Exception:
            pass


def emit_event(request_id, stage: str, data: dict) -> None:
    _emit({"event": stage, "request_id": request_id, "data": data})


def _resolve(method: str):
    """Import handler modules lazily so a missing/broken tinytuya only affects tinytuya calls."""
    if method == "ping":
        return ping
    if method == "shutdown":
        return lambda params: {"bye": True}
    if method.startswith("cloud."):
        from . import cloud_ops

        mapping = {
            "cloud.sync": cloud_ops.cloud_sync,
            "cloud.refresh_device": cloud_ops.cloud_refresh_device,
            "cloud.status": cloud_ops.cloud_status,
            "cloud.command": cloud_ops.cloud_command,
            "cloud.logs": cloud_ops.cloud_logs,
        }
        if method in mapping:
            return mapping[method]
    if method.startswith("local."):
        from . import local_ops

        mapping = {
            "local.discover": local_ops.local_discover,
            "local.find": local_ops.local_find,
            "local.status": local_ops.local_run,
            "local.command": local_ops.local_run,
            "local.monitor": local_ops.local_monitor,
            "local.monitor_stop": local_ops.local_monitor_stop,
        }
        if method in mapping:
            return mapping[method]
    return None


def _handle_request(req: dict) -> None:
    req_id = req.get("id")
    method = str(req.get("method") or "")
    params = req.get("params")
    if not isinstance(params, dict):
        params = {}
    try:
        handler = _resolve(method)
        if handler is None:
            raise BridgeError("unknown_method", f"Unknown method: {method}")
        if method in ("cloud.sync", "local.monitor"):
            result = handler(params, lambda stage, data: emit_event(req_id, stage, data))
        else:
            result = handler(params)
        _emit({"id": req_id, "ok": True, "result": result})
    except BridgeError as exc:
        _emit({"id": req_id, "ok": False, "error": exc.to_dict()})
    except Exception as exc:  # unexpected bug: keep the bridge alive, report traceback tail
        _LOG.error("Unhandled error in %s: %s\n%s", method, exc, traceback.format_exc())
        _emit(
            {
                "id": req_id,
                "ok": False,
                "error": {
                    "code": "bridge_exception",
                    "message": f"{type(exc).__name__}: {exc}",
                    "traceback": traceback.format_exc()[-2000:],
                },
            }
        )


def _worker(req: dict) -> None:
    _handle_request(req)
    if req.get("method") == "shutdown":
        time.sleep(0.05)
        try:
            sys.stdin.close()
        except Exception:
            pass
        import os

        os._exit(0)


def main() -> int:
    global _proto_out
    _proto_out = sys.stdout.buffer
    # Anything that prints (tinytuya wizard-style helpers, scanner banners, warnings)
    # must never reach the protocol stream.
    sys.stdout = sys.stderr
    try:
        sys.stderr.reconfigure(encoding="utf-8", errors="replace")
    except Exception:
        pass
    logging.basicConfig(
        stream=sys.stderr,
        level=logging.WARNING,
        format="%(asctime)s %(levelname)s %(name)s: %(message)s",
    )
    _LOG.info("TinyTuya UI bridge %s started (python %s)", __version__, sys.version.split()[0])

    stdin = sys.stdin.buffer
    while True:
        try:
            line = stdin.readline()
        except Exception:
            break
        if not line:
            break
        line = line.strip()
        if not line:
            continue
        try:
            req = json.loads(line.decode("utf-8"))
        except Exception as exc:
            _emit({"id": None, "ok": False, "error": {"code": "bad_json", "message": str(exc)}})
            continue
        if not isinstance(req, dict):
            _emit({"id": None, "ok": False, "error": {"code": "bad_request", "message": "Request must be an object"}})
            continue
        if req.get("method") == "ping":
            # ping is cheap and synchronous; handle immediately so startup never races.
            _handle_request(req)
            continue
        thread = threading.Thread(target=_worker, args=(req,), daemon=True, name=f"req-{req.get('id')}")
        thread.start()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
