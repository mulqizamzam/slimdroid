#!/usr/bin/env python3
"""Generates a valid macOS .icns icon (embedded PNG chunks) for Slimdroid using stdlib only."""
import math
import struct
import sys
import zlib


def encode_png(width: int, height: int, rgba_bytes: bytes) -> bytes:
    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack("!I", len(data))
            + tag
            + data
            + struct.pack("!I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    raw = bytearray()
    stride = width * 4
    for y in range(height):
        raw.append(0)
        raw.extend(rgba_bytes[y * stride : (y + 1) * stride])

    ihdr = struct.pack("!IIBBBBB", width, height, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", ihdr)
        + chunk(b"IDAT", zlib.compress(bytes(raw), 6))
        + chunk(b"IEND", b"")
    )


def rounded_rect_sdf(px: float, py: float, bx: float, by: float, r: float) -> float:
    qx = abs(px) - bx + r
    qy = abs(py) - by + r
    return math.hypot(max(qx, 0.0), max(qy, 0.0)) + min(max(qx, qy), 0.0) - r


def clamp(v: float, lo: float = 0.0, hi: float = 1.0) -> float:
    return max(lo, min(hi, v))


def render_rgba(size: int) -> bytes:
    buf = bytearray(size * size * 4)
    half = size / 2.0
    box_half = size * 0.42
    corner_r = size * 0.19

    for y in range(size):
        ny = (y - half) / half
        py = y - half
        for x in range(size):
            nx = (x - half) / half
            px = x - half
            idx = (y * size + x) * 4

            d_bg = rounded_rect_sdf(px, py, box_half, box_half, corner_r)
            if d_bg > 1.5:
                continue

            alpha_bg = clamp(0.5 - d_bg / 2.0)

            t = clamp((nx * 0.4 + ny * 0.6 + 1.0) * 0.5)
            r = 15 + 14 * t
            g = 23 + 38 * t
            b = 42 + 65 * t

            glow = math.exp(-((nx - 0.35) ** 2 + (ny + 0.35) ** 2) * 3.5)
            r += 35 * glow
            g += 120 * glow
            b += 165 * glow

            d_phone = rounded_rect_sdf(px, py, size * 0.16, size * 0.25, size * 0.045)
            if abs(d_phone) < size * 0.022:
                edge = clamp(1.0 - abs(d_phone) / (size * 0.022))
                r = r * (1 - edge) + 56 * edge
                g = g * (1 - edge) + 189 * edge
                b = b * (1 - edge) + 248 * edge
            elif d_phone < 0:
                r = r * 0.35 + 10
                g = g * 0.35 + 15
                b = b * 0.35 + 26

                def seg_dist(ax, ay, bx, by):
                    vx, vy = bx - ax, by - ay
                    wx, wy = nx - ax, ny - ay
                    proj = clamp((wx * vx + wy * vy) / (vx * vx + vy * vy))
                    return math.hypot(nx - (ax + proj * vx), ny - (ay + proj * vy))

                dc = min(
                    seg_dist(-0.12, 0.01, -0.02, 0.11),
                    seg_dist(-0.02, 0.11, 0.13, -0.10),
                )
                if dc < 0.045:
                    m = clamp((0.045 - dc) / 0.015)
                    r = r * (1 - m) + 52 * m
                    g = g * (1 - m) + 211 * m
                    b = b * (1 - m) + 153 * m

            if -2.5 < d_bg <= 0.5:
                r = min(255.0, r + 35)
                g = min(255.0, g + 55)
                b = min(255.0, b + 80)

            buf[idx] = int(clamp(r, 0, 255))
            buf[idx + 1] = int(clamp(g, 0, 255))
            buf[idx + 2] = int(clamp(b, 0, 255))
            buf[idx + 3] = int(alpha_bg * 255)
    return bytes(buf)


def downsample_half(rgba: bytes, size: int) -> bytes:
    ns = size // 2
    out = bytearray(ns * ns * 4)
    for y in range(ns):
        for x in range(ns):
            r = g = b = a = 0
            for dy in (0, 1):
                for dx in (0, 1):
                    idx = ((y * 2 + dy) * size + (x * 2 + dx)) * 4
                    r += rgba[idx]
                    g += rgba[idx + 1]
                    b += rgba[idx + 2]
                    a += rgba[idx + 3]
            oi = (y * ns + x) * 4
            out[oi] = r // 4
            out[oi + 1] = g // 4
            out[oi + 2] = b // 4
            out[oi + 3] = a // 4
    return bytes(out)


def write_icns(out_icns: str) -> None:
    # Build standard Apple ICNS PNG entries: 512, 256, 128, 64, 32, 16
    rgba_512 = render_rgba(512)
    rgba_256 = downsample_half(rgba_512, 512)
    rgba_128 = downsample_half(rgba_256, 256)
    rgba_64 = downsample_half(rgba_128, 128)
    rgba_32 = downsample_half(rgba_64, 64)
    rgba_16 = downsample_half(rgba_32, 32)

    entries = [
        (b"ic09", encode_png(512, 512, rgba_512)),
        (b"ic08", encode_png(256, 256, rgba_256)),
        (b"ic13", encode_png(256, 256, rgba_256)),  # 128@2x
        (b"ic07", encode_png(128, 128, rgba_128)),
        (b"ic12", encode_png(64, 64, rgba_64)),     # 32@2x
        (b"icp6", encode_png(64, 64, rgba_64)),
        (b"ic11", encode_png(32, 32, rgba_32)),     # 16@2x
        (b"icp5", encode_png(32, 32, rgba_32)),
        (b"icp4", encode_png(16, 16, rgba_16)),
    ]

    body = bytearray()
    for tag, png in entries:
        body.extend(tag)
        body.extend(struct.pack(">I", len(png) + 8))
        body.extend(png)

    total = len(body) + 8
    with open(out_icns, "wb") as f:
        f.write(b"icns")
        f.write(struct.pack(">I", total))
        f.write(body)


if __name__ == "__main__":
    out = sys.argv[1] if len(sys.argv) > 1 else "Slimdroid.icns"
    if out.endswith(".png"):
        with open(out, "wb") as f:
            f.write(encode_png(512, 512, render_rgba(512)))
    else:
        write_icns(out)
