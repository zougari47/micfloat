#!/usr/bin/env python3
"""Writes micfloat.ico, the icon of the Windows program, from the logo.

Run it after a change of assets/logo/micfloat.svg. It needs rsvg-convert.
"""

import pathlib
import struct
import subprocess
import zlib

HERE = pathlib.Path(__file__).resolve().parent
LOGO = HERE.parent.parent / "assets" / "logo" / "micfloat.svg"
# What Windows asks for in lists, title bars and the taskbar, at 100%, 125%,
# 150% and 200%, and the large picture of a folder window.
SIZES = [16, 20, 24, 32, 40, 48, 64, 256]


def png(size):
    command = ["rsvg-convert", "-w", str(size), "-h", str(size), str(LOGO)]
    return subprocess.run(command, check=True, capture_output=True).stdout


def rows(data, size):
    """The rows of a PNG file with four bytes for each pixel."""
    at, packed = 8, b""
    while at < len(data):
        length, kind = struct.unpack(">I4s", data[at : at + 8])
        body = data[at + 8 : at + 8 + length]
        if kind == b"IHDR":
            assert struct.unpack(">IIBBBBB", body) == (size, size, 8, 6, 0, 0, 0)
        if kind == b"IDAT":
            packed += body
        at += 12 + length
    raw, step = zlib.decompress(packed), size * 4 + 1
    before, result = bytearray(size * 4), []
    for start in range(0, len(raw), step):
        way, row = raw[start], bytearray(raw[start + 1 : start + step])
        for i in range(len(row)):
            left = row[i - 4] if i >= 4 else 0
            above = before[i]
            corner = before[i - 4] if i >= 4 else 0
            guess = left + above - corner
            paeth = min((left, above, corner), key=lambda value: abs(guess - value))
            row[i] = (row[i] + [0, left, above, (left + above) // 2, paeth][way]) & 255
        result.append(row)
        before = row
    return result


def bitmap(data, size):
    """The older form of a picture in an icon, which every program reads."""
    # The height counts the mask below the picture as well.
    result = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    for row in reversed(rows(data, size)):
        for x in range(0, len(row), 4):
            red, green, blue, solid = row[x : x + 4]
            result += bytes((blue, green, red, solid))
    # An empty mask: how solid a pixel is comes with its colour.
    return result + bytes((size + 31) // 32 * 4 * size)


def main():
    pictures = [png(size) if size == 256 else bitmap(png(size), size) for size in SIZES]
    start = 6 + 16 * len(SIZES)
    head = struct.pack("<HHH", 0, 1, len(SIZES))
    for size, picture in zip(SIZES, pictures):
        # 256 is written as 0.
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(picture), start)
        start += len(picture)
    (HERE / "micfloat.ico").write_bytes(head + b"".join(pictures))


main()
