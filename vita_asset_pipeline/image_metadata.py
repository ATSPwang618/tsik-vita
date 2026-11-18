"""Validate production KIMG/KATL/GXT metadata without decoding image pixels."""
import struct
from contextlib import ExitStack

CAP = 32 * 1024 * 1024
GRANULE = 256 * 1024
VOLUME_BYTES = 1024 * 1024 * 1024


def volume_name(base, index):
    return f'{base}.mrg.{index:03}' if index else f'{base}.mrg'


class ArchiveVolumes:
    """Python verification counterpart of Archive's bounded Vita seeks."""
    def __init__(self, asset, base, count):
        self.stack = ExitStack()
        if not isinstance(count, int) or not 1 <= count <= 128:
            raise ValueError('invalid archive volume count')
        self.paths = [asset(volume_name(base, i)) for i in range(count)]
        sizes = [path.stat().st_size for path in self.paths]
        if count > 1 and (any(size != VOLUME_BYTES for size in sizes[:-1])
                          or not 1 <= sizes[-1] <= VOLUME_BYTES):
            raise ValueError('invalid numbered MRG volume size')
        self.size = sum(sizes)
        self.position = 0

    def __enter__(self):
        with ExitStack() as stack:
            self.files = [stack.enter_context(p.open('rb')) for p in self.paths]
            self.stack = stack.pop_all()
        return self

    def __exit__(self, *args):
        self.stack.__exit__(*args)

    def seek(self, pos, whence=0):
        if whence == 2:
            pos += self.size
        elif whence != 0:
            raise ValueError('unsupported archive seek')
        if pos < 0:
            raise ValueError('negative archive seek')
        self.position = pos
        return pos

    def read(self, size):
        if len(self.files) == 1:
            file = self.files[0]
            file.seek(self.position)
            data = file.read(size)
            self.position += len(data)
            return data
        end = min(self.position + size, self.size)
        blocks = []
        while self.position < end:
            index, offset = divmod(self.position, VOLUME_BYTES)
            self.files[index].seek(offset)
            count = min(VOLUME_BYTES - offset, end - self.position)
            block = self.files[index].read(count)
            if len(block) != count:
                raise ValueError('short read in numbered story volume')
            blocks.append(block)
            self.position += count
        return b''.join(blocks)


def require(condition, message):
    if not condition:
        raise ValueError(message)


def align(value, alignment):
    return (value + alignment - 1) & -alignment


def gxt_info(data, width, height):
    require(len(data) >= 64, "short GXT")
    h = struct.unpack_from("<8I", data)
    r = struct.unpack_from("<6IHHB", data, 32)
    require(h[:3] == (0x00545847, 0x10000003, 1) and h[5:] == (0, 0, 0), "GXT header")
    offset, size = h[3:5]
    require(offset >= 64 and offset % 16 == 0 and offset + size == len(data), "GXT range")
    require(r[:4] == (offset, size, 0xffffffff, 0), "GXT record")
    require(r[4] in (0, 0xa0000000) and r[6:9] == (width, height, 1), "GXT layout")
    require(not any(data[61:64]) and not any(data[64:offset]), "GXT reserved bytes")
    formats = {0x81000000: "pvrtc4", 0x85000000: "dxt1", 0x87000000: "dxt5"}
    fmt = formats.get(r[5])
    require(fmt is not None, "GXT format")
    minimum = 8 if fmt == "pvrtc4" else 4
    bw = max(minimum, 1 << (width - 1).bit_length())
    bh = max(minimum, 1 << (height - 1).bit_length())
    require(r[4] != 0 or (width == bw and height == bh), "GXT PoT layout")
    payload = bw * bh // (1 if fmt == "dxt5" else 2)
    require(size == align(payload, 16) and not any(data[offset + payload:]), "GXT payload")
    return dict(format=fmt, backing=[bw, bh], gpu_payload_bytes=payload,
                cdram_allocation_bytes=align(payload, GRANULE))


def image_info(data):
    require(len(data) >= 32 and data[:4] == b"KIMG", "not KIMG")
    version, lw, lh, w, h, codec, length = struct.unpack_from("<7I", data, 4)
    require(version == 1 and 0 < w <= lw <= 32768 and 0 < h <= lh <= 32768, "KIMG shape")
    require(codec in (1, 2, 3, 4, 7, 8, 9) and 0 < length <= len(data) - 32, "KIMG payload")
    info = dict(logical=[lw, lh], physical=[w, h], codec=codec,
                envelope_bytes=32 + length, encoded_payload_bytes=length, rgba_bytes=w * h * 4)
    if codec in (8, 9):
        require(w <= 2048 and h <= 2048, "GXT dimension bound")
        info.update(gxt_info(data[32:32 + length], w, h))
    else:
        # Ordinary compact PNG/JPEG route returns RGBA8, including codec 7.
        # Language cropping / grades may change the actual runtime upload shape.
        info.update(format="cpu_decode", gpu_payload_bytes=w * h * 4,
                    cdram_allocation_bytes=align(align(w, 8) * h * 4, GRANULE))
        if codec in (2, 7):
            png = data[32:32 + length]
            require(png[:8] == b"\x89PNG\r\n\x1a\n" and png[12:16] == b"IHDR", "PNG header")
            require(struct.unpack_from(">II", png, 16) == (w, h), "PNG dimensions")
            info.update(png_color_type=png[25], png_interlace=png[28])
    return info


def native_display(data):
    """Return the display KIMG and total envelope; ordinary image_info stays CPU-low."""
    low = image_info(data); end = low['envelope_bytes']; tail = data[end:]
    if not tail or not any(tail): return data[:end], end
    require(len(tail) >= 16 and tail[:4] == b'KQHD', 'display-tier extension')
    version, length, flags = struct.unpack_from('<III', tail, 4)
    require(version == 1 and flags == 0 and length <= 512*1024+96, 'display-tier header')
    total = end+16+length
    require(total <= len(data), 'truncated display tier')
    raw = data[end+16:total]; high = image_info(raw)
    require(high['envelope_bytes'] == length, 'nested display tier')
    require(total == len(data) or (len(data) == align(total,2048) and not any(data[total:])), 'display-tier trailing')
    require(low['codec'] == high['codec'] == 9 and low['logical'] == high['logical'], 'display-tier identity')
    require(low['format'] in ('dxt1', 'dxt5'), 'display tier requires DXT1 or DXT5')
    require(low['format'] == high['format'] and low['backing'] == high['backing']
            and low['gpu_payload_bytes'] == high['gpu_payload_bytes'], 'display-tier storage')
    require(data[80:88] == raw[80:88], 'display-tier layout')
    lw,lh=low['physical']; hw,hh=high['physical']
    require(hw>=lw and hh>=lh and (hw,hh)!=(lw,lh) and hw<=min(960,lw*2) and hh<=min(960,lh*2), 'display-tier dimensions')
    require(abs(hw*lh-hh*lw)<=max(lw,lh), 'display-tier aspect')
    require(align(lw,8)*lh*4<=512*1024, 'display-tier CPU budget')
    return raw,total


def images_in(data):
    if data[:4] == b"KIMG":
        return [("", image_info(data))]
    if data[:4] != b"KATL":
        return []
    require(len(data) >= 12, "short KATL")
    version, count = struct.unpack_from("<II", data, 4)
    require(version == 1 and count <= 4096, "KATL header")
    p, out = 12, []
    for _ in range(count):
        require(p + 8 <= len(data), "KATL member header")
        nl, il = struct.unpack_from("<II", data, p)
        p += 8
        require(0 < nl <= 1024 and p + nl + il <= len(data), "KATL member bounds")
        name = data[p:p + nl].decode("utf-8")
        p += nl
        out.append((name, image_info(data[p:p + il])))
        p += il
    require(p == len(data) or (len(data) == align(p, 2048) and not any(data[p:])), "KATL trailing bytes")
    return out


def runtime_layout(info, strips=1):
    """Both GPU-native and CPU fallback contracts, after language selection.

    Slice charge differs from a new physical page. Neither is an assertion
    that a fragmented Vita CDRAM allocator can currently satisfy the request.
    """
    w, h = info['physical']
    require(strips in (1, 2, 4) and h >= strips, 'language strip count/height')
    rows = h // strips  # Matches the production row decoder's integer division.
    codec = info['codec']
    if codec == 9:
        require(w <= 2048 and h <= 2048, 'native GXT axis limit')
    else:
        require(codec in (1, 2, 7), 'unsupported runtime image codec')
        require(w <= 960 and rows <= 1080, 'PNG/JPEG selected axis limit')
    rgba = w * rows * 4
    require(rgba <= 4 * 960 * 1080, 'selected RGBA budget')
    pitched = align(w, 8) * rows * 4
    return dict(selected_physical=[w, rows], rgba_bytes=rgba,
                rgba_pitch_bytes=pitched, rgba_pool_slice_bytes=align(pitched, 64),
                rgba_new_page_bytes=align(pitched, GRANULE),
                native_new_page_bytes=(info['cdram_allocation_bytes'] if codec == 9 and strips == 1
                                       else align(pitched, GRANULE)))
