"""Build/verify three uncompressed Tsukihime Vita asset volumes (TSIKPAK1)."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import struct
import tempfile
import zlib

MAGIC = b'TSIKPAK1'
COUNT = 3
LIMIT = 1 << 31
MAX_INDEX = 1 << 20
MAX_ENTRIES = 4096
HEADER = struct.Struct('<8sIIIIQII')
ENTRY = struct.Struct('<HHQQ32s')
MANIFEST = 'vita-540p-assets.json'
RECEIPT = 'tsik-assets.sha256.json'
CHUNK = 1024 * 1024


def names():
    return [f'tsik-assets.{i:03d}.pak' for i in range(1, COUNT + 1)]


def valid_path(name):
    return 1 <= len(name) <= 255 and all(
        part not in ('.', '..') and re.fullmatch(r'[A-Za-z0-9_.() -]+', part)
        for part in name.split('/'))


def digest(stream, size, out=None, whole=None):
    h = hashlib.sha256()
    while size:
        b = stream.read(min(size, CHUNK))
        if not b:
            raise ValueError('unexpected end of payload')
        size -= len(b)
        h.update(b)
        if whole is not None:
            whole.update(b)
        if out is not None:
            out.write(b)
    return h.digest()


def manifest_rows(raw):
    data = json.loads(raw)
    rows = {}
    for row in data['files']:
        name, size, h = row['path'], row['bytes'], bytes.fromhex(row['sha256'])
        if (not valid_path(name) or name == MANIFEST or name in rows or
                type(size) is not int or not 0 < size < LIMIT or len(h) != 32):
            raise ValueError(f'invalid asset manifest entry: {name!r}')
        rows[name] = size, h
    if not 1 <= len(rows) < MAX_ENTRIES:
        raise ValueError('invalid asset manifest count')
    return rows


def source_rows(assets):
    path = assets / MANIFEST
    with path.open('rb') as f:
        raw = f.read(MAX_INDEX + 1)
    if len(raw) > MAX_INDEX:
        raise ValueError('manifest too large')
    rows = manifest_rows(raw)
    rows[MANIFEST] = len(raw), hashlib.sha256(raw).digest()
    return rows


def build(assets, output):
    assets, output = Path(assets).resolve(strict=True), Path(output).absolute()
    if output.exists() or output.is_symlink():
        raise FileExistsError(output)
    if output.resolve().is_relative_to(assets):
        raise ValueError('output must be outside the input assets directory')
    rows = source_rows(assets)
    begin = HEADER.size + sum(ENTRY.size + len(k) for k in rows)
    if begin - HEADER.size > MAX_INDEX:
        raise ValueError('index too large')
    ends = [begin] * COUNT
    entries = {}
    for name in sorted(rows, key=lambda k: (-rows[k][0], k)):
        vol = min(range(COUNT), key=ends.__getitem__)
        size, sha = rows[name]
        entries[name] = vol, ends[vol], size, sha
        ends[vol] += size
    if any(n >= LIMIT for n in ends):
        raise ValueError('cannot fit this asset set in three volumes below 2 GiB')
    index = b''.join(ENTRY.pack(v, len(k), o, n, h) + k.encode('ascii')
                     for k, (v, o, n, h) in sorted(entries.items()))
    seal = zlib.crc32(index)
    output.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix='.tsik-pack-', dir=output.parent) as tmp:
        staged = Path(tmp) / 'ready'
        staged.mkdir()
        for vol, name in enumerate(names()):
            with (staged / name).open('xb') as out:
                out.write(HEADER.pack(MAGIC, vol, COUNT, len(entries), len(index), ends[vol], seal, 0))
                out.write(index)
                for asset, (v, offset, n, h) in sorted(entries.items(), key=lambda x: x[1][1]):
                    if v != vol:
                        continue
                    path = assets / asset
                    if not path.resolve(strict=True).is_relative_to(assets) or not path.is_file():
                        raise ValueError(f'invalid source path: {asset}')
                    with path.open('rb') as f:
                        if out.tell() != offset or digest(f, n, out) != h or f.read(1):
                            raise ValueError(f'{asset}: source size or SHA-256 mismatch')
        receipt = _verify(staged, rows)
        (staged / RECEIPT).write_text(json.dumps(receipt, indent=2) + '\n', encoding='utf-8')
        if output.exists() or output.is_symlink():
            raise FileExistsError(output)
        staged.rename(output)
    return receipt


def parse_index(index, count, ends):
    entries = {}
    last = ''
    pos = 0
    for _ in range(count):
        if pos + ENTRY.size > len(index):
            raise ValueError('truncated index entry')
        vol, ln, off, size, sha = ENTRY.unpack_from(index, pos)
        pos += ENTRY.size
        name = index[pos:pos + ln].decode('ascii')
        if (ln < 1 or pos + ln > len(index) or not valid_path(name) or name <= last or
                vol >= COUNT or not size or off < HEADER.size + len(index) or off + size > ends[vol]):
            raise ValueError(f'invalid index entry: {name!r}')
        pos += ln
        last = name
        entries[name] = vol, off, size, sha
    if pos != len(index):
        raise ValueError('unexpected index bytes')
    return entries


def _verify(root, expected=None):
    index = None
    ends = []
    count = 0
    for v, name in enumerate(names()):
        with (root / name).open('rb') as f:
            raw = f.read(HEADER.size)
            if len(raw) != HEADER.size:
                raise ValueError(f'{name}: truncated header')
            magic, vol, nc, ne, ni, end, crc, reserved = HEADER.unpack(raw)
            if magic != MAGIC or vol != v or nc != COUNT or reserved or not 1 <= ne <= MAX_ENTRIES or not 0 < ni <= MAX_INDEX:
                raise ValueError(f'{name}: invalid header')
            if not HEADER.size + ni <= end < LIMIT or (root / name).stat().st_size != end:
                raise ValueError(f'{name}: wrong size')
            other = f.read(ni)
            if len(other) != ni or zlib.crc32(other) != crc or (index is not None and (other != index or ne != count)):
                raise ValueError(f'{name}: invalid or mismatched index')
            index, count = other, ne
            ends.append(end)
    entries = parse_index(index, count, ends)
    rows = {k: (n, h) for k, (_, _, n, h) in entries.items()}
    if expected is not None and rows != expected:
        raise ValueError('pack index does not match the source asset manifest')
    volumes = []
    for v, name in enumerate(names()):
        with (root / name).open('rb') as f:
            whole = hashlib.sha256(f.read(HEADER.size + len(index)))
            for k, (_, offset, n, sha) in sorted(((k, row) for k, row in entries.items() if row[0] == v), key=lambda x: x[1][1]):
                if f.tell() != offset:
                    raise ValueError(f'{name}: overlapping ranges or gaps')
                if digest(f, n, whole=whole) != sha:
                    raise ValueError(f'{name}: {k}: payload SHA-256 mismatch')
            if f.tell() != ends[v] or f.read(1):
                raise ValueError(f'{name}: unexpected payload size')
            volumes.append({'name': name, 'bytes': ends[v], 'sha256': whole.hexdigest()})
    if MANIFEST not in entries or not 0 < rows[MANIFEST][0] <= MAX_INDEX:
        raise ValueError('missing or oversized asset manifest')
    v, pos, size, sha = entries[MANIFEST]
    with (root / names()[v]).open('rb') as f:
        f.seek(pos)
        raw = f.read(size)
    if hashlib.sha256(raw).digest() != sha or manifest_rows(raw) != {k: v for k, v in rows.items() if k != MANIFEST}:
        raise ValueError('embedded asset manifest does not match the index')
    return {'schema': 'TSIKPAK1', 'manifest_sha256': sha.hex(), 'files': len(entries), 'volumes': volumes}


def verify(root, assets=None):
    root = Path(root)
    expected = None if assets is None else source_rows(Path(assets))
    actual = _verify(root, expected)
    if json.loads((root / RECEIPT).read_text(encoding='utf-8')) != actual:
        raise ValueError('volume SHA-256 receipt mismatch')
    return actual


def main():
    p = argparse.ArgumentParser(description=__doc__)
    sub = p.add_subparsers(dest='mode', required=True)
    b = sub.add_parser('build')
    b.add_argument('assets', type=Path)
    b.add_argument('output', type=Path)
    v = sub.add_parser('verify')
    v.add_argument('pack', type=Path)
    v.add_argument('--assets', type=Path)
    args = p.parse_args()
    try:
        result = build(args.assets, args.output) if args.mode == 'build' else verify(args.pack, args.assets)
    except (OSError, ValueError, KeyError, TypeError) as error:
        p.exit(1, f'{error}\n')
    print(json.dumps(result, indent=2))


if __name__ == '__main__':
    main()
