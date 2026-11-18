"""Convert Switch mip-zero artwork to the Vita's native texture envelopes."""
from functools import lru_cache
from io import BytesIO
import math
import struct

import numpy as np
from PIL import Image

FORMATS = {
    0x02: (1, 1, 'L'),
    0x0B: (1, 4, 'RGBA'),
    0x1A: (4, 8, 'DXT1'),
    0x1C: (4, 16, 'DXT5'),
    0x1D: (4, 8, 'BC4U'),
    0x20: (4, 16, 'DX10'),
}
STORY_ARCHIVES = ('w_allpac', 'w_allpaccg', 'w_allpacml', 'allpachd')
STORY_MASK_LIMIT = 512 * 1024
RGBA_LIMIT = 4 * 960 * 1080
ART_SCALE = 0.70


def integer(data, offset, kind='I'):
    return struct.unpack_from('<' + kind, data, offset)[0]


@lru_cache(maxsize=12)
def tegra_blocks(width, height, unit, block_height):
    x = np.arange(width, dtype=np.uint32)[None, :] * unit
    y = np.arange(height, dtype=np.uint32)[:, None]
    gobs = (width * unit + 63) // 64
    address = ((y // (8 * block_height)) * 512 * block_height * gobs
               + ((y % (8 * block_height)) // 8) * 512
               + (x // 64) * 512 * block_height
               + ((x % 64) // 32) * 256 + ((y % 8) // 2) * 64
               + (y % 2) * 16 + ((x % 32) // 16) * 32 + x % 16)
    # RGBA8 and BC blocks each fit entirely inside one 16-byte Tegra word.
    return (address // unit).ravel()


def dds(linear, width, height, fourcc):
    words = ([124, 0x81007, height, width, len(linear), 0, 0] + [0] * 11
             + [32, 4, int.from_bytes(fourcc.encode(), 'little'), 0, 0, 0, 0, 0]
             + [0x1000, 0, 0, 0, 0])
    header = b'DDS ' + struct.pack('<31I', *words)
    if fourcc == 'DX10':
        header += struct.pack('<5I', 98, 3, 0, 1, 0)
    elif fourcc == 'BC4U':
        header = header[:84] + b'ATI1' + header[88:]
    with Image.open(BytesIO(header + linear)) as source:
        return source.convert('L' if fourcc == 'BC4U' else 'RGBA')


def bntx(data):
    if data[0x20:0x24] != b'NX  ':
        raise ValueError('unsupported BNTX platform')
    count, table = integer(data, 0x24), integer(data, 0x28, 'Q')
    if not 1 <= count <= 4096:
        raise ValueError('invalid BNTX texture count')
    for index in range(count):
        brti = integer(data, table + 8 * index, 'Q')
        if data[brti:brti + 4] != b'BRTI':
            raise ValueError('missing BRTI record')
        size, unit, codec = FORMATS[integer(data, brti + 0x1c) >> 8]
        width, height = struct.unpack_from('<II', data, brti + 0x24)
        if not (1 <= width <= 16384 and 1 <= height <= 16384
                and width * height <= 64 * 1024 * 1024):
            raise ValueError(f'BNTX dimensions {width}x{height}')
        mode = integer(data, brti + 0x12, 'H')
        block_height = 1 << (integer(data, brti + 0x34) & 7)
        name_pos = integer(data, brti + 0x60, 'Q')
        name_size = integer(data, name_pos, 'H')
        # The engine's BNTX reader uses from_utf8_lossy for legacy labels.
        name = data[name_pos + 2:name_pos + 2 + name_size].decode('utf-8', errors='replace')
        mip = integer(data, integer(data, brti + 0x70, 'Q'), 'Q')
        bw, bh = (width + size - 1) // size, (height + size - 1) // size
        if mode == 1:
            linear = data[mip:mip + bw * bh * unit]
            if len(linear) != bw * bh * unit:
                raise ValueError('truncated linear BNTX mip')
        elif mode == 0:
            addresses = tegra_blocks(bw, bh, unit, block_height)
            source = np.frombuffer(data, dtype=f'V{unit}',
                                   count=(len(data) - mip) // unit, offset=mip)
            linear = source[addresses].tobytes()
        else:
            raise ValueError(f'unsupported BNTX tiling {mode}')
        if size == 1:
            image = Image.frombytes(codec, (width, height), linear)
            yield name, image
        else:
            yield name, dds(linear, width, height, codec)


def images(raw):
    if raw.startswith(b'BNTX'):
        yield from bntx(raw)
    else:
        with Image.open(BytesIO(raw)) as source:
            yield '', source.convert('RGBA')


def image_payload(raw, name):
    return (raw.startswith((b'BNTX', b'\x89PNG\r\n\x1a\n', b'\xff\xd8\xff', b'DDS '))
            or name.upper().endswith('.TGA'))


def power2(value):
    return max(4, 1 << (value - 1).bit_length())


@lru_cache(maxsize=24)
def morton_order(width, height):
    def spread(value):
        value = (value | (value << 8)) & 0x00ff00ff
        value = (value | (value << 4)) & 0x0f0f0f0f
        value = (value | (value << 2)) & 0x33333333
        return (value | (value << 1)) & 0x55555555

    small = min(width, height)
    x, y = np.arange(width, dtype=np.uint32)[None, :], np.arange(height, dtype=np.uint32)[:, None]
    tile = (x // small) + (y // small)
    order = tile * small * small + (spread(x % small) << 1) + spread(y % small)
    inverse = np.empty(width * height, dtype=np.intp)
    inverse[order.ravel()] = np.arange(width * height)
    return inverse


def kimg(image, logical, *, lossless=False, encoder='ispc', png_level=1):
    width, height = image.size
    if lossless:
        out = BytesIO()
        image.save(out, 'PNG', compress_level=png_level)
        payload = out.getvalue()
        codec = 7
    else:
        image = image.convert('RGBA')
        bw, bh = power2(width), power2(height)
        opaque = image.getchannel('A').getextrema() == (255, 255)
        pixels = np.pad(np.asarray(image), ((0, bh - height), (0, bw - width), (0, 0)), mode='edge')
        block_bytes = 8 if opaque else 16
        if encoder == 'ispc':
            import ispc_texcomp
            surface = ispc_texcomp.RGBASurface(pixels.tobytes(), bw, bh)
            compress = ispc_texcomp.compress_blocks_bc1 if opaque else ispc_texcomp.compress_blocks_bc3
            blocks = compress(surface)
            # Some Python bindings overallocate the BC1 result by a factor of two.
            blocks = blocks[:bw * bh * block_bytes // 16]
        else:
            out = BytesIO()
            Image.fromarray(pixels).save(out, 'DDS', pixel_format='DXT1' if opaque else 'DXT5')
            blocks = out.getvalue()[128:]
        if len(blocks) != bw * bh * block_bytes // 16:
            raise ValueError('DXT output length')
        swizzled = np.frombuffer(blocks, dtype=f'V{block_bytes}')[morton_order(bw // 4, bh // 4)].tobytes()
        fmt = 0x85000000 if opaque else 0x87000000
        payload = (struct.pack('<8I', 0x00545847, 0x10000003, 1, 64, len(swizzled), 0, 0, 0)
                   + struct.pack('<6IHHB3s', 64, len(swizzled), 0xffffffff, 0, 0xa0000000,
                                 fmt, width, height, 1, b'\0' * 3) + swizzled)
        codec = 9
    return struct.pack('<4s7I', b'KIMG', 1, *logical, width, height, codec, len(payload)) + payload


def resized(image, archive, slots=1, *, lossless=False):
    """Preserve placement coordinates and resize each language slot independently."""
    width, height = image.size
    if height < slots:
        raise ValueError('source texture is shorter than its language slot count')
    per_slot = height // slots
    retained = (0, 2) if slots == 4 else (0,)
    is_story = archive in STORY_ARCHIVES
    story_art = is_story and not lossless
    limit = STORY_MASK_LIMIT if is_story and lossless else RGBA_LIMIT
    axis = 960 if lossless else 2048
    # Reference 720p and 1080p source correspond to 75% and 50%. Keep
    # controls and small masks at native size when the runtime permits it.
    initial = (1 if lossless or (width <= 128 and per_slot <= 128) else
               0.5 if archive in ('w_allui', 'allpachd', 'w_allpaccg', 'parts')
               else 0.75)
    first = (max(1, math.floor(width * initial)), max(1, math.floor(per_slot * initial)))
    if story_art:
        # Work in integer pixels so a full-frame 720 * 70% is exactly 504.
        pre_width, pre_height = (max(1, side * 7 // 10) for side in first)
        ratio = 1
    else:
        pre_width, pre_height = first
        ratio = 1 if lossless else ART_SCALE
    scale = min(ratio, axis / pre_width,
                axis / (pre_height * len(retained)), math.sqrt(limit / (4 * pre_width * pre_height)))
    while True:
        w = max(1, math.floor(pre_width * scale))
        h = max(1, math.floor(pre_height * scale))
        if slots > 1 and not lossless and h >= 4:
            h = h // 4 * 4
        row_width = w if story_art else (w + 7) & ~7
        if row_width * h * 4 <= limit:
            break
        scale *= 0.995
    interpolation = Image.Resampling.LANCZOS
    result = Image.new(image.mode, (w, h * len(retained)))
    for dest, src in enumerate(retained):
        top = src * height // slots
        piece = image.crop((0, top, width, top + per_slot))
        if piece.size != first:
            piece = piece.resize(first, interpolation)
        if piece.size != (w, h):
            piece = piece.resize((w, h), interpolation)
        result.paste(piece, (0, dest * h))
    return result
