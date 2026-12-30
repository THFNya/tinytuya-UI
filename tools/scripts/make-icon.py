"""Generate a multi-size Windows .ico for TinyTuya UI.

The artwork mirrors `src/app/src/icon.rs`: a warm orange/red rounded square with
a white smart-home outline and a small local-network hub inside.
"""
from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "src" / "app" / "assets" / "app.ico"

HOUSE = [(0.50, 0.185), (0.18, 0.445), (0.18, 0.805), (0.82, 0.805), (0.82, 0.445)]
HUB = (0.50, 0.535)
LEFT = (0.30, 0.535)
RIGHT = (0.70, 0.535)
BOTTOM = (0.50, 0.705)


def clamp01(v: float) -> float:
    return 0.0 if v < 0.0 else 1.0 if v > 1.0 else v


def mix(a: float, b: float, t: float) -> float:
    return a + (b - a) * t


def dist_segment(px, py, ax, ay, bx, by) -> float:
    vx, vy = bx - ax, by - ay
    wx, wy = px - ax, py - ay
    len2 = vx * vx + vy * vy
    t = clamp01((wx * vx + wy * vy) / len2) if len2 > 0 else 0.0
    cx, cy = ax + vx * t, ay + vy * t
    return math.hypot(px - cx, py - cy)


def dist_polyline(px, py, pts, closed: bool) -> float:
    best = 1e9
    n = len(pts)
    edges = n if closed else n - 1
    for i in range(edges):
        ax, ay = pts[i]
        bx, by = pts[(i + 1) % n]
        best = min(best, dist_segment(px, py, ax, ay, bx, by))
    return best


def stroke_cov(px, py, pts, closed, half, aa) -> float:
    return clamp01(0.5 + (half - dist_polyline(px, py, pts, closed)) / aa)


def circle_cov(px, py, cx, cy, r, aa) -> float:
    return clamp01(0.5 + (r - math.hypot(px - cx, py - cy)) / aa)


def render(size: int) -> bytes:
    s = float(size)
    aa = 1.0 / s
    boost = 0.010 if size <= 20 else 0.005 if size <= 32 else 0.0
    house_half = 0.032 + boost
    line_half = 0.025 + boost * 0.7
    hub_r = 0.078 + boost * 0.5
    leaf_r = 0.050 + boost * 0.5
    radius = 0.235

    rows = bytearray()
    for py in range(size):
        rows.append(0)  # PNG filter type 0
        for px in range(size):
            x = (px + 0.5) / s
            y = (py + 0.5) / s
            qx = abs(x - 0.5) - (0.5 - radius)
            qy = abs(y - 0.5) - (0.5 - radius)
            sd = math.hypot(max(qx, 0.0), max(qy, 0.0)) + min(max(qx, qy), 0.0) - radius
            bg_cov = clamp01(0.5 - sd / aa)
            if bg_cov <= 0.0:
                rows.extend((0, 0, 0, 0))
                continue

            t = clamp01(x * 0.30 + y * 0.70)
            r = mix(255.0, 226.0, t)
            g = mix(181.0, 50.0, t)
            b = mix(40.0, 45.0, t)
            hl = clamp01(1.0 - math.hypot(x - 0.32, y - 0.16) / 0.55) * 0.10
            r, g, b = mix(r, 255.0, hl), mix(g, 255.0, hl), mix(b, 255.0, hl)

            white = stroke_cov(x, y, HOUSE, True, house_half, aa)
            for target in (LEFT, RIGHT, BOTTOM):
                white = max(white, stroke_cov(x, y, [HUB, target], False, line_half, aa))
                white = max(white, circle_cov(x, y, target[0], target[1], leaf_r, aa))
            white = max(white, circle_cov(x, y, HUB[0], HUB[1], hub_r, aa))

            cr = int(round(clamp01(mix(r, 255.0, white) / 255.0) * 255))
            cg = int(round(clamp01(mix(g, 255.0, white) / 255.0) * 255))
            cb = int(round(clamp01(mix(b, 255.0, white) / 255.0) * 255))
            rows.extend((cr, cg, cb, int(round(bg_cov * 255))))
    return bytes(rows)


def png(size: int) -> bytes:
    raw = render(size)

    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def main() -> None:
    sizes = [16, 24, 32, 48, 64, 128, 256]
    images = [png(s) for s in sizes]
    header = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    entries = bytearray()
    for size, img in zip(sizes, images):
        w = 0 if size == 256 else size
        entries.extend(struct.pack("<BBBBHHII", w, w, 0, 0, 1, 32, len(img), offset))
        offset += len(img)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_bytes(header + bytes(entries) + b"".join(images))
    print(f"wrote {OUT} ({OUT.stat().st_size} bytes)")


if __name__ == "__main__":
    main()
