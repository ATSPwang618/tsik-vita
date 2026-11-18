"""Lossless Nintendo Opus remux, bounded audio banks, and Vita video."""
from collections import defaultdict
from contextlib import ExitStack
from hashlib import sha256
import struct
import subprocess

from . import audio_bank as bank
from .archives import OTHER_LANG
from .opus import nopus_packets, ogg_crc, opus_samples


def ogg_opus(raw):
    """Mux several packets per page to reduce overhead and keep all packets."""
    channels, preskip, packets = nopus_packets(raw)
    result, sequence = bytearray(), 0

    def page(packets, lacing, granule, flags=0):
        nonlocal sequence
        header = struct.pack('<4sBBQIIIB', b'OggS', 0, flags, granule,
                             0x4b4e4946, sequence, 0, len(lacing))
        record = bytearray(header + lacing + b''.join(packets))
        struct.pack_into('<I', record, 22, ogg_crc(record))
        result.extend(record)
        sequence += 1

    head = struct.pack('<8sBBHIhB', b'OpusHead', 1, channels, preskip, 48000, 0, 0)
    vendor = b'Knife Vita'
    tags = b'OpusTags' + struct.pack('<I', len(vendor)) + vendor + bytes(4)
    page([head], bytes([len(head)]), 0, 2)
    page([tags], bytes([len(tags)]), 0)
    gp, group, lacing = 0, [], bytearray()
    for packet in packets:
        add = bytes([255]) * (len(packet) // 255) + bytes([len(packet) % 255])
        if len(group) == 24 or len(lacing) + len(add) > 255:
            page(group, lacing, gp)
            group, lacing = [], bytearray()
        group.append(packet)
        lacing.extend(add)
        gp += opus_samples(packet)
    page(group, lacing, gp, 4)
    return bytes(result), channels


def audio_group(files, blob):
    inventory = []
    with blob.open('wb') as output:
        for source in files:
            data = source.read_bytes()
            if source.suffix.lower() == '.opus':
                data, _ = ogg_opus(data)
                name = source.with_suffix('.ogg').name
            else:
                name = source.name
            if not data.startswith(b'KBGMST1\0' if name.endswith('.bgmstart.mrg') else b'OggS'):
                raise ValueError(f'invalid audio stream: {source.name}')
            inventory.append((name, output.tell(), len(data), sha256(data).hexdigest()))
            output.write(data)
    return blob, inventory


def audio_inputs(romfs):
    folder = romfs / 'stream'
    return sorted((p for p in folder.iterdir() if p.is_file()
                   and (p.suffix.lower() in {'.opus', '.ogg'} or p.name.endswith('.bgmstart.mrg'))),
                  key=lambda path: path.name)


def audio_bank_name(name):
    if (bank.TRACK.fullmatch(name) or name.endswith('.bgmstart.mrg')
            or name.startswith(('arcstaffroll', 'ReoNa_', '15aEDSample'))):
        return 'bgm.mrg'
    return 'voice.mrg'


def collect_audio(pool, files, scratch):
    tasks = []
    for first in range(0, len(files), 96):
        target = scratch / f'audio-{first:05}.bin'
        tasks.append(pool.submit(audio_group, files[first:first+96], target))
    records = []
    for index, future in enumerate(tasks, 1):
        target, rows = future.result()
        records.extend((name, size, digest, target, offset) for name, offset, size, digest in rows)
        if index % 25 == 0:
            print(f'Audio: {len(records):,}/{len(files):,} streams remuxed', flush=True)
    if len({row[0].lower() for row in records}) != len(records):
        raise ValueError('the converted audio names collide')
    return records


def rebuild_audio(romfs, output, scratch, pool):
    sources = audio_inputs(romfs)
    if not sources:
        raise ValueError('RomFS has no Nintendo Opus streams')
    scratch.mkdir(parents=True, exist_ok=True)
    records = collect_audio(pool, sources, scratch)
    grouped = defaultdict(list)
    for row in records:
        grouped[audio_bank_name(row[0])].append(row)
    summary, logical_names = {}, []
    for name in ('voice.mrg', 'bgm.mrg'):
        members = grouped[name]
        order = sorted((bank.member_key(row[0]), *row) for row in members)
        if not 1 <= len(order) <= 32768:
            raise ValueError(f'invalid count for {name}')
        if len({row[0] for row in order}) != len(order):
            raise ValueError(f'aliased member names collide in {name}')
        bank_rows = [(key, size, digest) for key, _, size, digest, _, _ in order]
        with ExitStack() as stack:
            handles = {}
            destination = output / name
            writer = stack.enter_context(destination.open('wb', buffering=1024**2))
            writer.write(bank.index_for(bank_rows))
            for _, label, size, digest, path, offset in order:
                if path not in handles:
                    handles[path] = stack.enter_context(path.open('rb'))
                handle = handles[path]
                handle.seek(offset)
                packet_data = handle.read(size)
                if len(packet_data) != size or sha256(packet_data).hexdigest() != digest:
                    raise ValueError(f'audio staging corruption: {label}')
                writer.write(packet_data)
                logical_names.append(f'stream/{label}')
        summary[name] = bank.verify_bank(destination, bank_rows)
        print(f'{name}: {len(order):,} entries, {destination.stat().st_size:,} bytes', flush=True)
    return summary, sorted(logical_names)


def video(source, target, ffmpeg):
    target.parent.mkdir(parents=True, exist_ok=True)
    subprocess.run([
        ffmpeg, '-hide_banner', '-loglevel', 'error', '-nostdin', '-y',
        '-threads', '2', '-i', str(source), '-filter_threads', '1',
        '-map', '0:v:0', '-map', '0:a:0?', '-map_metadata', '-1',
        '-vf', 'scale=960:540:flags=lanczos,setsar=1', '-c:v', 'libx264',
        '-preset', 'veryfast', '-crf', '21', '-profile:v', 'main', '-level:v', '3.1',
        '-pix_fmt', 'yuv420p', '-threads:v', '2', '-c:a', 'aac', '-ac', '2',
        '-b:a', '128k', '-movflags', '+faststart', str(target),
    ], check=True)


def rebuild_movies(romfs, output, ffmpeg, executor):
    sources = [p for p in (romfs / 'movie').glob('*.mp4')
               if not OTHER_LANG.search(p.name)]
    if not sources:
        raise ValueError('RomFS has no matching movie entries')
    futures = [executor.submit(video, src, output / 'movie' / src.name, ffmpeg) for src in sources]
    for future in futures:
        future.result()
    print(f'Video: {len(sources):,} H.264/AAC MP4 files', flush=True)
    return len(sources)
