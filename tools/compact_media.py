"""Offline helpers for the 960x540 compact build. Never edits input files."""
from __future__ import annotations

import io
import struct
import sys
import zlib
from pathlib import Path
from PIL import Image

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from vita_asset_pipeline.opus import CRC_TABLE, nopus_packets, nopus_to_ogg, ogg_crc, opus_samples


def compact_image(data: bytes) -> tuple[Image.Image, tuple[int, int], int]:
    magic, version, lw, lh, width, height, encoding, size = struct.unpack_from('<4s7I', data)
    assert (magic, version) == (b'KIMG', 1)
    payload = data[32:32 + size]
    assert len(payload) == size
    if encoding in (3, 4):
        # DDS + DX10 describe the existing linear BC7 blocks; no swizzle or colour conversion.
        words = [124, 0x81007, height, width, len(payload), 0, 1] + [0] * 11
        words += [32, 4, int.from_bytes(b'DX10', 'little'), 0, 0, 0, 0, 0]
        words += [0x1000, 0, 0, 0, 0]
        header = b'DDS ' + struct.pack('<31I', *words) + struct.pack('<5I', 98, 3, 0, 1, 0)
        image = Image.open(io.BytesIO(header + payload)).convert('RGBA')
    else:
        image = Image.open(io.BytesIO(payload)).convert('RGBA')
    assert image.size == (width, height)
    return image, (lw, lh), encoding


def fit_size(width: int, height: int) -> tuple[int, int]:
    factor = min(1.0, 960 / width, 540 / height)
    return max(1, round(width * factor)), max(1, round(height * factor))


def encode_portable(image: Image.Image, logical: tuple[int, int], *, srgb: bool = True,
                    force_png: bool = False, strips: int = 1, quality: int = 88) -> tuple[bytes, dict]:
    """Use lossless PNG for alpha/UI/masks and baseline JPEG for opaque photos."""
    image = image.convert('RGBA')
    assert strips > 0 and image.height % strips == 0
    old_size = image.size
    rows = image.height // strips
    width, height = fit_size(image.width, rows)
    if (width, height) != (image.width, rows):
        result = Image.new('RGBA', (width, height * strips))
        for k in range(strips):
            # Pillow resizes RGBA in premultiplied space, avoiding transparent fringes.
            piece = image.crop((0, k * rows, image.width, (k + 1) * rows))
            result.paste(piece.resize((width, height), Image.Resampling.LANCZOS), (0, k * height))
        image = result
    output = io.BytesIO()
    has_alpha = image.getchannel('A').getextrema() != (255, 255)
    use_png = has_alpha or force_png or not srgb or strips > 1
    if use_png:
        image.save(output, 'PNG', compress_level=6)
        encoding = 2 if srgb else 7
        fmt = 'PNG'
    else:
        image.convert('RGB').save(output, 'JPEG', quality=quality, subsampling=2,
                                  optimize=True, progressive=False)
        encoding, fmt = 1, 'JPEG'
    payload = output.getvalue()
    header = struct.pack('<4s7I', b'KIMG', 1, *logical, *image.size, encoding, len(payload))
    return header + payload, dict(logical=list(logical), before=list(old_size), physical=list(image.size),
                                  strips=strips, encoding=encoding, format=fmt, has_alpha=has_alpha,
                                  force_png=force_png, srgb=srgb, quality=None if use_png else quality,
                                  payload_bytes=len(payload))


def to_portable(data: bytes, strips: int = 1, force_png: bool = False) -> tuple[bytes, dict]:
    image, logical, encoding = compact_image(data)
    return encode_portable(image, logical, srgb=encoding not in (4, 6, 7),
                           force_png=force_png, strips=strips)


def nx_wrap(data: bytes) -> bytes:
    payload = zlib.compress(data, level=1)
    return struct.pack('<4sIII', b'NXCX', len(data), len(payload), 0) + payload
