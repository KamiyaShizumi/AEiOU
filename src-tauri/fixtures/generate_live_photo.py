# SPDX-License-Identifier: GPL-3.0-or-later
"""Create the two synthetic Live Photo metadata cases. No device is used."""

from pathlib import Path
import struct
import subprocess

from PIL import Image

FIXTURES = Path(__file__).resolve().parent
MATCH = "dee30bce-71d1-46f4-995a-a0666b769fb3"
OTHER = "6038da74-ab56-408d-8d50-84d691584158"


def directory_entry(tag: int, kind: int, count: int, value: int) -> bytes:
    return struct.pack(">HHII", tag, kind, count, value)


def make_jpeg() -> None:
    marker = b"Apple iOS\0" + struct.pack(">H", 1) + b"MM"
    asset = MATCH.upper().encode() + b"\0"
    maker_ifd = struct.pack(">H", 1) + directory_entry(17, 2, len(asset), 32) + bytes(4)
    maker = marker + maker_ifd + asset

    exif = b"Exif\0\0MM" + struct.pack(">HI", 42, 8)
    exif += struct.pack(">H", 1) + directory_entry(0x8769, 4, 1, 26) + bytes(4)
    exif += struct.pack(">H", 1) + directory_entry(0x927C, 7, len(maker), 44) + bytes(4)
    with Image.open(FIXTURES / "synthetic-portrait.jpg") as image:
        image.convert("RGB").save(FIXTURES / "synthetic-live.jpg", quality=82, exif=exif + maker)


def make_movies() -> None:
    movie = FIXTURES / "synthetic-live.mov"
    subprocess.run([
        "ffmpeg", "-hide_banner", "-loglevel", "error", "-y", "-f", "lavfi",
        "-i", "color=c=0x1b5779:s=160x120:r=12:d=1", "-an", "-c:v", "mpeg4",
        "-movflags", "use_metadata_tags", "-metadata",
        f"com.apple.quicktime.content.identifier={MATCH}", str(movie),
    ], check=True)
    data = movie.read_bytes()
    assert data.count(MATCH.encode()) == 1
    (FIXTURES / "synthetic-live-unmatched.mov").write_bytes(data.replace(MATCH.encode(), OTHER.encode()))
    # Make the matched clip span multiple AFC transfer chunks while remaining playable.
    filler = bytes(640 * 1024)
    movie.write_bytes(data + struct.pack(">I4s", len(filler) + 8, b"free") + filler)


if __name__ == "__main__":
    make_jpeg()
    make_movies()
