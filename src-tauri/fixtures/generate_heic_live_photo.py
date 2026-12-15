# SPDX-License-Identifier: GPL-3.0-or-later
"""Build two HEIC fixtures from a generated single-frame HEVC sample."""

import struct
import subprocess
from pathlib import Path
from tempfile import TemporaryDirectory

FIXTURES = Path(__file__).resolve().parent
ASSET = b"6038da74-ab56-408d-8d50-84d691584158"


def packed(format_string: str, *fields) -> bytes:
    return struct.pack(">" + format_string, *fields)


def atom(kind: bytes, payload: bytes) -> bytes:
    return packed("I4s", len(payload) + 8, kind) + payload


def full(kind: bytes, payload: bytes, version: int = 0) -> bytes:
    return atom(kind, bytes([version, 0, 0, 0]) + payload)


def extract_sample(source: str = "color=c=0x286957:s=128x96:r=1") -> tuple[bytes, bytes]:
    with TemporaryDirectory(dir=FIXTURES) as temporary:
        movie = Path(temporary) / "color.mov"
        subprocess.run([
            "ffmpeg", "-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i",
            source, "-frames:v", "1", "-pix_fmt", "yuv420p",
            "-c:v", "libx265", "-x265-params", "pools=none:frame-threads=1:log-level=error",
            "-tag:v", "hvc1", "-an", str(movie),
        ], check=True)
        data = movie.read_bytes()

    start = data.index(b"hvcC") - 4
    length = struct.unpack_from(">I", data, start)[0]
    assert length >= 31
    config = data[start:start + length]
    offset = 0
    while offset < len(data):
        size, kind = struct.unpack_from(">I4s", data, offset)
        assert 8 <= size <= len(data) - offset
        if kind == b"mdat":
            return config, data[offset + 8:offset + size]
        offset += size
    raise ValueError("The synthetic clip has no HEVC sample")


def exif_block() -> bytes:
    # Reuse only the TIFF layout of the AEiOU-generated JPEG fixture.
    jpeg = (FIXTURES / "synthetic-live.jpg").read_bytes()
    start = jpeg.index(b"Exif\0\0")
    segment_size = struct.unpack_from(">H", jpeg, start - 2)[0]
    exif = jpeg[start:start + segment_size - 2]
    old = b"DEE30BCE-71D1-46F4-995A-A0666B769FB3"
    assert exif.count(old) == 1
    return packed("I", 6) + exif.replace(old, ASSET.upper())


def fixture(config: bytes, sample: bytes, exif: bytes, size=(128, 96), rotation=None) -> bytes:
    header = atom(b"ftyp", b"heic" + bytes(4) + b"mif1heic")

    def information(item: int, kind: bytes) -> bytes:
        return full(b"infe", packed("HH4s", item, 0, kind) + b"\0", version=2)

    def meta(image_start: int) -> bytes:
        info = information(1, b"hvc1")
        if exif:
            info += information(2, b"Exif")
        item_count = 2 if exif else 1

        def location(item: int, offset: int, size: int) -> bytes:
            return packed("HHHII", item, 0, 1, offset, size)

        locations = location(1, image_start, len(sample))
        if exif:
            locations += location(2, image_start + len(sample), len(exif))
        orientation = b"" if rotation is None else atom(b"irot", bytes([rotation]))
        ids = bytes([0x81, 2, 3]) if rotation is None else bytes([0x81, 2, 3, 0x84])
        properties = atom(b"ipco", config + full(b"ispe", packed("II", *size))
                          + full(b"pixi", bytes([3, 8, 8, 8])) + orientation)
        associations = full(b"ipma", packed("IHB", 1, 1, len(ids)) + ids)
        refs = full(b"iref", atom(b"cdsc", packed("HHH", 2, 1, 1))) if exif else b""
        return full(b"meta",
                    full(b"hdlr", bytes(4) + b"pict" + bytes(12) + b"\0")
                    + full(b"pitm", packed("H", 1))
                    + full(b"iinf", packed("H", item_count) + info)
                    + full(b"iloc", packed("BBH", 0x44, 0, item_count) + locations)
                    + refs + atom(b"iprp", properties + associations))

    image_start = len(header) + len(meta(0)) + 8
    return header + meta(image_start) + atom(b"mdat", sample + exif)


def rotated_fixture() -> bytes:
    source = ("color=black:s=320x224:r=1,drawbox=0:0:160:112:red:t=fill,"
              "drawbox=160:0:160:112:green:t=fill,drawbox=0:112:160:112:blue:t=fill,"
              "drawbox=160:112:160:112:yellow:t=fill")
    config, sample = extract_sample(source)
    return fixture(config, sample, b"", (320, 224), 1)


if __name__ == "__main__":
    config, sample = extract_sample()
    (FIXTURES / "synthetic-live.heic").write_bytes(fixture(config, sample, exif_block()))
    (FIXTURES / "synthetic-live-no-id.heic").write_bytes(fixture(config, sample, b""))
    (FIXTURES / "synthetic-rotated.heic").write_bytes(rotated_fixture())
