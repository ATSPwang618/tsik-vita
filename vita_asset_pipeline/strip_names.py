"""Language-strip flags from the supported overseas executable tables."""
from importlib.resources import files
import struct
import zlib


def packaged_strip_names():
    data = files(__package__).joinpath('language_strips.txt').read_text(encoding='utf-8')
    return {line for line in data.splitlines() if line and not line.startswith('#')}


def strip_names(bundle):
    raw = zlib.decompress(bundle.read_bytes())
    if raw[:4] != b'KXT0' or raw[4:12].hex() != 'd10d239aade1d526':
        raise ValueError('expected verified Tsukihime overseas executable tables')
    count, = struct.unpack_from('<I', raw, 36)
    segments, pos = [], 40
    for _ in range(count):
        va, length = struct.unpack_from('<QI', raw, pos)
        pos += 12
        segments.append((va, raw[pos:pos+length]))
        pos += length
    if pos != len(raw):
        raise ValueError('table envelope')
    def read(va, length):
        for start, data in segments:
            if start <= va and va + length <= start + len(data):
                return data[va-start:va-start+length]
        raise ValueError(f'missing table range {va:x}')
    names = read(0x4cf9ec, 32 * 14744)
    infos = read(0x35f0b8, 72 * 14744)
    return {names[i*32:(i+1)*32].split(b'\0')[0].decode().upper()
            for i in range(14744) if infos[i*72+67] & 2}
