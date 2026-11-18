"""Rebuild sector archives while retaining ordinals and source layout metrics."""
from collections import Counter
from contextlib import ExitStack
from itertools import islice
import math
import mmap
import re
import struct
import time
import zlib

from PIL import Image

from . import language
from .texture import image_payload, images, kimg, resized

ARCHIVES = ('w_allpac', 'w_allpaccg', 'w_allpacml', 'w_allui', 'allpachd', 'parts')
RECORD = struct.Struct('<IHH')
SECTOR = 2048
VOLUME = 1024**3
ENTRY_LIMIT = 32 * 1024**2
TOMBSTONE = b'NOFILE.EXISTS'.ljust(30, b'\0') + b'\r\n'
OTHER_LANG = re.compile(r'_(EN|ZT)\.', re.IGNORECASE)
ZIP_MAGIC = (b'NXCX', b'NXGX')
Image.MAX_IMAGE_PIXELS = 64 * 1024**2


def nx_unpack(source):
    if source[:4] not in ZIP_MAGIC:
        return source
    compressed, = struct.unpack_from('<I', source, 8)
    if not 0 < compressed <= len(source) - 16:
        raise ValueError('invalid Switch NX compressed extent')
    unpacker = zlib.decompressobj(31 if source[:4] == b'NXGX' else 15)
    raw = unpacker.decompress(source[16:16 + compressed], 128 * 1024**2 + 1)
    if not unpacker.eof:
        raise ValueError('truncated or oversized Switch NX entry')
    return raw


def nx_pack(raw):
    compressed = zlib.compress(raw, 1)
    return struct.pack('<4sIII', b'NXCX', len(raw), len(compressed), 0) + compressed


def atlas(items):
    packed = bytearray(b'KATL' + struct.pack('<II', 1, len(items)))
    for name, texture in items:
        label = name.encode()
        packed.extend(struct.pack('<II', len(label), len(texture)))
        packed.extend(label)
        packed.extend(texture)
    return bytes(packed)


def thumbnail_pages(image):
    if image.size != (5544, 4840):
        raise ValueError(f'unexpected CG thumbnail sheet dimensions: {image.size}')
    # The Vita gallery draws these cells at 115 x 65.5; retain the existing
    # one-physical-pixel-per-screen-pixel and lossless gallery contract.
    cell_w, cell_h = 116, 66
    for start in range(0, 36 * 55, 72):
        page = Image.new('RGBA', (6 * cell_w, 12 * cell_h))
        for local in range(min(72, 36 * 55 - start)):
            index = start + local
            x, y = index % 36 * 154, index // 36 * 88
            cell = image.crop((x, y, x + 154, y + 88))
            page.paste(cell.resize((cell_w, cell_h), Image.Resampling.LANCZOS),
                       (local % 6 * cell_w, local // 6 * cell_h))
        yield f'cg_thumb_page_{start // 72}', kimg(page, (6 * 154, 12 * 88),
                                                   lossless=True, png_level=6)


def convert_image(archive, name, source, is_strip):
    upper = name.upper()
    is_atlas = archive == 'w_allui' and source.startswith(b'BNTX')
    items = []
    for ordinal, (label, image) in enumerate(images(source)):
        if is_atlas and image.size == (5544, 4840):
            return list(thumbnail_pages(image)), True
        if is_atlas and upper.startswith('CONF_PARTS_') and ordinal == 19:
            logical_header = struct.pack('<8I', 0, 1, *image.size, *image.size, 7, 0)
            items.append((label, language.language_plate(logical_header, FONT)))
            continue
        lossless = (image.mode == 'L' or upper.startswith(('RULE_', 'BORDER_PARTS'))
                    or label.upper().startswith('RULE_'))
        slots = 4 if is_strip and not is_atlas else 1
        target = resized(image, archive, slots, lossless=lossless)
        logical = image.size if slots == 1 else (image.width, image.height // 4 * 2)
        items.append((label, kimg(target, logical,
                                 lossless=lossless or (slots > 1 and target.height < 8))))
    return items, is_atlas or len(items) != 1


SOURCE = None
FONT = None
INPUTS = None


def initialize_worker(source, font):
    global SOURCE, FONT, INPUTS
    SOURCE, FONT = source, font
    INPUTS = {}


def mapped_archive(archive):
    if archive not in INPUTS:
        with (SOURCE / f'{archive}.mrg').open('rb') as handle:
            INPUTS[archive] = mmap.mmap(handle.fileno(), 0, access=mmap.ACCESS_READ)
    return INPUTS[archive]


def convert_batch(archive, batch):
    handle = mapped_archive(archive)
    converted = []
    for ordinal, row, name, is_strip in batch:
        sector, stored, decoded = row
        start, end = sector * SECTOR, (sector + stored) * SECTOR
        if end > len(handle):
            raise ValueError(f'{archive}[{ordinal}] entry outside source MRG')
        data = handle[start:end]
        stats = Counter()
        try:
            raw = nx_unpack(data)
            upper = name.upper()
            if upper.startswith('SYSMES_TEXT_ML.'):
                raw = language.select_sysmes(raw)
                data, decoded = nx_pack(raw), math.ceil(len(raw) / SECTOR)
            elif upper.startswith('CONTHELP_TXT_UV.'):
                raw = language.select_guide(raw)
                data, decoded = nx_pack(raw), math.ceil(len(raw) / SECTOR)
            elif image_payload(raw, name):
                textures, multiple = convert_image(archive, name, raw, is_strip)
                for _, texture in textures:
                    width, height, codec = struct.unpack_from('<III', texture, 16)
                    stats.update({'images': 1, 'pixels': width * height, f'codec_{codec}': 1})
                stats['atlases'] = int(multiple)
                raw = atlas(textures) if multiple else textures[0][1]
                data, decoded = raw, math.ceil(len(raw) / SECTOR)
                if archive == 'w_allpac' and len(raw) >= 16 * 1024:
                    compressed = nx_pack(raw)
                    if math.ceil(len(compressed) / SECTOR) <= 0.72 * decoded:
                        data = compressed
            elif data[:4] in ZIP_MAGIC:
                data, decoded = nx_pack(raw), math.ceil(len(raw) / SECTOR)
            if len(data) > ENTRY_LIMIT:
                raise ValueError(f'entry exceeds Vita read limit ({len(data):,} bytes)')
        except Exception as error:
            detail = f'{archive}[{ordinal}] {name}: {error}'
            print(detail, flush=True)
            raise ValueError(detail) from error
        converted.append((ordinal, data, decoded, stats))
    return converted


class VolumeWriter:
    """Use the archive reader's 1-GiB seek spans without a second copy."""

    def __init__(self, stack, output, archive):
        self.stack = stack
        self.output = output
        self.archive = archive
        self.position = 0
        self.paths = []
        self.handle = None
        self.next_volume()

    def next_volume(self):
        if self.handle is not None:
            self.handle.close()
        suffix = f'.{len(self.paths):03}' if self.paths else ''
        path = self.output / f'{self.archive}.mrg{suffix}'
        self.paths.append(path)
        self.handle = self.stack.enter_context(path.open('wb', buffering=1024**2))

    def write(self, data):
        remaining = memoryview(data)
        while remaining:
            within = self.position % VOLUME
            if not within and self.position:
                self.next_volume()
            size = min(len(remaining), VOLUME - within)
            self.handle.write(remaining[:size])
            self.position += size
            remaining = remaining[size:]


def parts_in_order(pool, archive, jobs, pending_limit):
    pending = []
    for batch in jobs:
        pending.append(pool.submit(convert_batch, archive, batch))
        if len(pending) == pending_limit:
            yield from pending.pop(0).result()
    for future in pending:
        yield from future.result()


def rebuild_archive(source, output, archive, strip_names, pool, pending_limit):
    started = time.monotonic()
    header = (source / f'{archive}.hed').read_bytes()
    rows = list(RECORD.iter_unpack(header))
    count = next((i for i, row in enumerate(rows) if row[0] == 0xffffffff), None)
    if count is None:
        raise ValueError(f'{archive} has no HED terminator')
    nam_path = source / f'{archive}.nam'
    names = bytearray(nam_path.read_bytes()) if nam_path.exists() else None
    if names is not None and len(names) < 32 * count:
        raise ValueError(f'{archive} name table is shorter than the ordinal table')
    tasks, pointers, indices = [], {}, []
    for i, row in enumerate(rows[:count]):
        label = bytes(names[i*32:(i+1)*32]).split(b'\0')[0].split(b'\r')[0].decode() if names else f'#{i}'
        if OTHER_LANG.search(label):
            names[i*32:(i+1)*32] = TOMBSTONE
            indices.append(None)
            continue
        if not row[1] or label == 'NOFILE.EXISTS':
            indices.append(None)
            continue
        text = label.upper()
        strip = text.split('.')[0].split('_')[0] in strip_names
        special = next((prefix for prefix in ('RULE_', 'BORDER_PARTS', 'CONF_PARTS_',
                                               'SYSMES_TEXT_ML.', 'CONTHELP_TXT_UV.')
                        if text.startswith(prefix)), '')
        key = (row, strip, special)
        if key not in pointers:
            pointers[key] = i
            tasks.append((i, row, label, strip))
        indices.append(pointers[key])

    counters = Counter()
    packed = {}
    filenames = []
    tasks_iter = iter(tasks)

    def batches():
        while batch := list(islice(tasks_iter, 6)):
            yield batch

    with ExitStack() as stack:
        writer = VolumeWriter(stack, output, archive)
        for progress, (ordinal, data, decoded, stats) in enumerate(
                parts_in_order(pool, archive, batches(), pending_limit), 1):
            sectors = math.ceil(len(data) / SECTOR)
            packed[ordinal] = RECORD.pack(writer.position // SECTOR, sectors, decoded)
            writer.write(data + bytes(sectors * SECTOR - len(data)))
            counters.update(stats)
            if progress % 500 == 0:
                print(f'{archive}: {progress:,}/{len(tasks):,} unique entries', flush=True)
        if len(writer.paths) > 1 and archive not in ARCHIVES[:3]:
            raise ValueError(f'{archive} exceeds its single-file Vita archive limit')
        filenames.extend(path.name for path in writer.paths)
        bytes_written, volumes = writer.position, len(writer.paths)
    empty = RECORD.pack(0, 0, 0)
    (output / f'{archive}.hed').write_bytes(
        b''.join(empty if i is None else packed[i] for i in indices) + header[count * RECORD.size:])
    filenames.append(f'{archive}.hed')
    if names is not None:
        (output / nam_path.name).write_bytes(names)
        filenames.append(nam_path.name)
    result = dict(name=archive, entries=count, unique_entries=len(tasks), bytes=bytes_written,
                  volumes=volumes, files=filenames, **counters)
    print(f'{archive}: {count:,} ordinals, {counters["images"]:,} textures, '
          f'{bytes_written / 1024**2:.1f} MiB in {time.monotonic() - started:.1f}s', flush=True)
    return result
