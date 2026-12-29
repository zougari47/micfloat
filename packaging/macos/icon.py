#!/usr/bin/env python3
"""Writes micfloat.icns, the icon of the app for macOS, from the logo.

Run it after a change of assets/logo/micfloat.svg. It needs rsvg-convert.
"""

import pathlib
import struct
import subprocess

HERE = pathlib.Path(__file__).resolve().parent
LOGO = HERE.parent.parent / "assets" / "logo" / "micfloat.svg"
# The names that macOS has for its sizes, in pixels. The two smallest pictures
# for a plain screen are left out: macOS reads them in another format, and makes
# them out of the larger ones.
SIZES = {
    b"ic11": 32,
    b"ic12": 64,
    b"ic07": 128,
    b"ic13": 256,
    b"ic08": 256,
    b"ic14": 512,
    b"ic09": 512,
    b"ic10": 1024,
}
# How much of the picture an icon fills on a Mac. The rest is its shadow and
# the air around it.
FILLED = 824 / 1024


def png(size):
    logo = round(size * FILLED)
    logo += logo % 2
    edge = str((size - logo) // 2)
    command = ["rsvg-convert", "-w", str(logo), "-h", str(logo), "--left", edge, "--top", edge]
    command += ["--page-width", str(size), "--page-height", str(size), str(LOGO)]
    return subprocess.run(command, check=True, capture_output=True).stdout


def main():
    parts = b""
    for name, size in SIZES.items():
        picture = png(size)
        assert struct.unpack(">II", picture[16:24]) == (size, size)
        parts += name + struct.pack(">I", 8 + len(picture)) + picture
    (HERE / "micfloat.icns").write_bytes(b"icns" + struct.pack(">I", 8 + len(parts)) + parts)


main()
