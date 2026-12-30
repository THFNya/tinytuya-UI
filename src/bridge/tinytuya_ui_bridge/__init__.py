"""TinyTuya UI Python bridge.

The bridge is a small JSON-lines RPC server that exposes the parts of the
tinytuya library used by the desktop UI.  It is started by the Rust application
with the embedded Python runtime shipped in ``components.zip``.

Protocol (one JSON object per line, UTF-8):
  request : {"id": 1, "method": "ping", "params": {...}}
  response: {"id": 1, "ok": true, "result": {...}}
            {"id": 1, "ok": false, "error": {"code": "...", "message": "...", ...}}
  event   : {"event": "sync.device", "request_id": 1, "data": {...}}
"""

__version__ = "0.1.0"
