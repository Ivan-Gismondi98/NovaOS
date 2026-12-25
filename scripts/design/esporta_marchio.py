#!/usr/bin/env python3
"""Esporta PNG, ICO e BMP dai master SVG del marchio.

Richiede resvg 0.51.0 nel PATH o nella variabile RESVG. Per il resto usa solo
la libreria standard. I file in branding/export/ non si modificano a mano.
"""

import os
import shutil
import struct
import subprocess
import sys
import zlib
from pathlib import Path

RESVG_VERSION = "0.51.0"
BRANDING = Path(__file__).resolve().parents[2] / "docs/design/branding"
SOURCE, OUTPUT = BRANDING / "logo", BRANDING / "export"
ICON_SIZES = (16, 20, 24, 32, 40, 48, 64, 96, 128, 256, 512, 1024)
BOOT_BACKGROUND = "#020717"


def render(resvg, name, target, width, background=None):
    target.parent.mkdir(parents=True, exist_ok=True)
    command = [resvg, "--width", str(width)]
    if background:
        command += ["--background", background]
    subprocess.run([*command, str(SOURCE / f"{name}.svg"), str(target)], check=True)


def read_png(path):
    """Decodifica un PNG RGBA a 8 bit non interlacciato."""
    data = path.read_bytes()
    offset, packed = 8, b""
    while offset < len(data):
        length, kind = struct.unpack(">I4s", data[offset : offset + 8])
        body = data[offset + 8 : offset + 8 + length]
        if kind == b"IHDR":
            width, height, depth, color, _, _, interlace = struct.unpack(">IIBBBBB", body)
            if (depth, color, interlace) != (8, 6, 0):
                raise ValueError(f"{path}: formato PNG non previsto")
        elif kind == b"IDAT":
            packed += body
        offset += length + 12
    raw, stride = zlib.decompress(packed), width * 4
    previous, rows = bytearray(stride), []
    for row in range(height):
        start = row * (stride + 1)
        mode, line = raw[start], bytearray(raw[start + 1 : start + 1 + stride])
        for i in range(stride):
            left = line[i - 4] if i >= 4 else 0
            up = previous[i]
            corner = previous[i - 4] if i >= 4 else 0
            if mode == 1:
                line[i] = (line[i] + left) & 255
            elif mode == 2:
                line[i] = (line[i] + up) & 255
            elif mode == 3:
                line[i] = (line[i] + (left + up) // 2) & 255
            elif mode == 4:
                guess = left + up - corner
                nearest = min((left, up, corner), key=lambda value: abs(guess - value))
                line[i] = (line[i] + nearest) & 255
        rows.append(bytes(line))
        previous = line
    return width, height, rows


def write_bmp(source, target):
    """Scrive un BMP a 24 bit senza compressione, adatto a UEFI."""
    width, height, rows = read_png(source)
    padding = b"\0" * (-width * 3 % 4)
    pixels = bytearray()
    for row in reversed(rows):
        for i in range(0, len(row), 4):
            pixels += bytes((row[i + 2], row[i + 1], row[i]))
        pixels += padding
    header = struct.pack("<2sIHHI", b"BM", 54 + len(pixels), 0, 0, 54)
    info = struct.pack("<IiiHHIIiiII", 40, width, height, 1, 24, 0, len(pixels), 2835, 2835, 0, 0)
    target.write_bytes(header + info + pixels)


def write_ico(sources, target):
    images = [path.read_bytes() for path in sources]
    offset = 6 + 16 * len(images)
    header = struct.pack("<HHH", 0, 1, len(images))
    for data in images:
        width, height = struct.unpack(">II", data[16:24])
        header += struct.pack("<BBBBHHII", width % 256, height % 256, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    target.write_bytes(header + b"".join(images))


def main():
    resvg = os.environ.get("RESVG") or shutil.which("resvg")
    if not resvg:
        print("resvg non trovato: vedere docs/design/branding/README.md", file=sys.stderr)
        return 1
    version = subprocess.run([resvg, "--version"], capture_output=True, text=True, check=True)
    if version.stdout.split()[-1] != RESVG_VERSION:
        print(f"serve resvg {RESVG_VERSION}, trovato {version.stdout.strip()}", file=sys.stderr)
        return 1

    for size in ICON_SIZES:
        render(resvg, "icona-applicazione", OUTPUT / f"icona/{size}.png", size)
        render(resvg, "simbolo-semplificato", OUTPUT / f"simbolo/{size}.png", size)
    for size in (256, 512, 1024):
        render(resvg, "icona-applicazione-scura", OUTPUT / f"icona-scura/{size}.png", size)
    for tone in ("fondo-chiaro", "fondo-scuro"):
        render(resvg, f"completo-{tone}", OUTPUT / f"logo/completo-{tone}.png", 1640)
        render(resvg, f"orizzontale-{tone}", OUTPUT / f"logo/orizzontale-{tone}.png", 1304)
        render(resvg, f"verticale-{tone}", OUTPUT / f"logo/verticale-{tone}.png", 800)
    render(resvg, "anteprima-sociale", OUTPUT / "web/anteprima-sociale.png", 1280)
    render(resvg, "icona-applicazione", OUTPUT / "web/icona-180.png", 180)
    shutil.copyfile(SOURCE / "icona-applicazione.svg", OUTPUT / "web/favicon.svg")
    write_ico([OUTPUT / f"icona/{size}.png" for size in (16, 32, 48)], OUTPUT / "web/favicon.ico")

    for label, name in (("colore", "simbolo-semplificato"), ("mono", "monocromatico-chiaro")):
        for size in (128, 256):
            temporary = OUTPUT / f"avvio/{label}-{size}.png"
            render(resvg, name, temporary, size, BOOT_BACKGROUND)
            write_bmp(temporary, temporary.with_suffix(".bmp"))
            temporary.unlink()
    print(f"Esportati {sum(1 for path in OUTPUT.rglob('*') if path.is_file())} file in {OUTPUT}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
