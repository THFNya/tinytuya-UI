"""A minimal local Tuya device simulator used by the bridge tests.

It implements the parts of the LAN protocol needed by tinytuya for v3.3 and
v3.4 devices (DP_QUERY, CONTROL, HEARTBEAT, UPDATEDPS and the v3.4 session key
negotiation).  It is intentionally test-only and is not shipped in the release
archive.
"""

from __future__ import annotations

import hmac as _hmac
import json
import socket
import struct
import threading
import time
from hashlib import sha256
from types import SimpleNamespace

from tinytuya.core import command_types as CT
from tinytuya.core import header as H
from tinytuya.core.crypto_helper import AESCipher
from tinytuya.core.message_helper import TuyaMessage, pack_message

TRAILER_NO_HMAC = 8  # crc32 + suffix
TRAILER_HMAC = 36  # 32-byte HMAC-SHA256 + suffix


def _recv_exact(conn: socket.socket, n: int) -> bytes:
    buf = b""
    while len(buf) < n:
        chunk = conn.recv(n - len(buf))
        if not chunk:
            raise ConnectionError("closed")
        buf += chunk
    return buf


class FakeTuyaDevice:
    def __init__(self, dev_id: str, local_key: str, version: float = 3.3, initial_dps: dict | None = None):
        self.dev_id = dev_id
        self.local_key = local_key.encode("latin1")
        self.version = float(version)
        self.dps = dict(initial_dps or {"1": False, "2": 10, "3": "white", "4": 80})
        self._sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self._sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self._sock.bind(("127.0.0.1", 0))
        self._sock.listen(5)
        self.port = self._sock.getsockname()[1]
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._serve, daemon=True)
        self.connections = 0
        self.requests: list[tuple[int, dict | None]] = []
        self.debug = False
        self._session_key: bytes | None = None
        self._local_nonce: bytes | None = None
        self._remote_nonce: bytes | None = None

    def start(self) -> "FakeTuyaDevice":
        self._thread.start()
        return self

    def stop(self) -> None:
        self._stop.set()
        try:
            self._sock.close()
        except OSError:
            pass

    def __enter__(self):
        return self.start()

    def __exit__(self, *exc):
        self.stop()

    def _serve(self) -> None:
        while not self._stop.is_set():
            try:
                conn, _ = self._sock.accept()
            except OSError:
                break
            self.connections += 1
            try:
                self._handle_conn(conn)
            except Exception:
                if self.debug:
                    import traceback

                    traceback.print_exc()
            finally:
                try:
                    conn.close()
                except OSError:
                    pass

    # ----- framing helpers -------------------------------------------------
    def _read_frame(self, conn: socket.socket):
        head = _recv_exact(conn, 16)
        if head[:4] == H.PREFIX_6699_BIN:
            raise NotImplementedError("v3.5 simulator is not implemented")
        prefix, seqno, cmd, length = struct.unpack(H.MESSAGE_HEADER_FMT_55AA, head)
        rest = _recv_exact(conn, length)
        trailer = TRAILER_HMAC if self.version >= 3.4 else TRAILER_NO_HMAC
        payload = rest[: len(rest) - trailer]
        return SimpleNamespace(seqno=seqno, cmd=cmd, payload=payload)

    def _send_frame(self, conn: socket.socket, seqno: int, cmd: int, payload: bytes, hmac_key=None) -> None:
        # Device -> client frames carry a 4-byte return code at the start of the body.
        body = b"\x00\x00\x00\x00" + payload
        msg = TuyaMessage(seqno, cmd, 0, body, 0, True, H.PREFIX_55AA_VALUE, False)
        conn.sendall(pack_message(msg, hmac_key=hmac_key))

    def _encode_response(self, payload: bytes, cmd: int, key: bytes, with_header: bool = True) -> bytes:
        cipher = AESCipher(key)
        add_header = with_header and self.version >= 3.2 and cmd not in H.NO_PROTOCOL_HEADER_CMDS
        header = f"{self.version:.1f}".encode("latin1") + H.PROTOCOL_3x_HEADER
        if self.version >= 3.4:
            # v3.4+ encrypts the version header along with the payload.
            return cipher.encrypt(header + payload if add_header else payload, False)
        data = cipher.encrypt(payload, False)
        return header + data if add_header else data

    # ----- connection handling --------------------------------------------
    def _handle_conn(self, conn: socket.socket) -> None:
        self._session_key = None
        if self.version >= 3.4:
            if not self._handshake(conn):
                return
        while True:
            try:
                msg = self._read_frame(conn)
            except Exception:
                return
            if self.version >= 3.4:
                plain = AESCipher(self._session_key).decrypt(msg.payload, False, decode_text=False)
                if plain.startswith(H.PROTOCOL_VERSION_BYTES_34):
                    plain = plain[len(H.PROTOCOL_34_HEADER):]
            elif self.version >= 3.2:
                payload = msg.payload
                if payload.startswith(H.PROTOCOL_VERSION_BYTES_33):
                    payload = payload[len(H.PROTOCOL_33_HEADER):]
                plain = AESCipher(self.local_key).decrypt(payload, False, decode_text=False)
            else:
                plain = msg.payload
                if plain.startswith(H.PROTOCOL_VERSION_BYTES_31):
                    plain = plain[len(H.PROTOCOL_VERSION_BYTES_31) + 16:]
                    plain = AESCipher(self.local_key).decrypt(plain, False, decode_text=False)
            try:
                data = json.loads(plain.decode("utf-8")) if plain else {}
            except Exception:
                data = None
            self.requests.append((msg.cmd, data if isinstance(data, dict) else None))
            self._respond(conn, msg, data if isinstance(data, dict) else {})

    def _handshake(self, conn: socket.socket) -> bool:
        msg = self._read_frame(conn)
        if msg.cmd != CT.SESS_KEY_NEG_START:
            return False
        nonce = AESCipher(self.local_key).decrypt(msg.payload, False, decode_text=False)
        self._local_nonce = bytes(nonce)[:16]
        self._remote_nonce = bytes(range(16, 32))
        payload = self._remote_nonce + _hmac.new(self.local_key, self._local_nonce, sha256).digest()
        enc = AESCipher(self.local_key).encrypt(payload, False)
        self._send_frame(conn, msg.seqno, CT.SESS_KEY_NEG_RESP, enc, hmac_key=self.local_key)

        msg3 = self._read_frame(conn)
        if msg3.cmd != CT.SESS_KEY_NEG_FINISH:
            return False
        finish_plain = AESCipher(self.local_key).decrypt(msg3.payload, False, decode_text=False)
        expected = _hmac.new(self.local_key, self._remote_nonce, sha256).digest()
        if finish_plain[:32] != expected:
            return False
        xor_key = bytes(a ^ b for a, b in zip(self._local_nonce, self._remote_nonce))
        self._session_key = AESCipher(self.local_key).encrypt(xor_key, False, pad=False)
        return True

    def _respond(self, conn: socket.socket, msg, data: dict) -> None:
        cmd = msg.cmd
        seqno = msg.seqno
        key = self._session_key if self.version >= 3.4 else self.local_key
        hmac_key = key if self.version >= 3.4 else None

        if cmd == CT.HEART_BEAT:
            self._send_frame(conn, seqno, CT.HEART_BEAT, b"", hmac_key=hmac_key)
            return
        if cmd in (CT.DP_QUERY, CT.DP_QUERY_NEW, CT.UPDATEDPS):
            body = {"dps": self.dps, "t": int(time.time())}
            payload = self._encode_response(json.dumps(body, separators=(",", ":")).encode(), CT.STATUS, key)
            self._send_frame(conn, seqno, CT.STATUS, payload, hmac_key=hmac_key)
            return
        if cmd in (CT.CONTROL, CT.CONTROL_NEW):
            dps = {}
            if isinstance(data, dict):
                if isinstance(data.get("data"), dict) and isinstance(data["data"].get("dps"), dict):
                    dps = data["data"]["dps"]
                elif isinstance(data.get("dps"), dict):
                    dps = data["dps"]
            for k, v in dps.items():
                self.dps[str(k)] = v
            body = {"dps": self.dps, "t": int(time.time())}
            payload = self._encode_response(json.dumps(body, separators=(",", ":")).encode(), CT.STATUS, key)
            self._send_frame(conn, seqno, CT.STATUS, payload, hmac_key=hmac_key)
            return
        self._send_frame(conn, seqno, cmd, b"", hmac_key=hmac_key)
