"""Extract and assemble a local TSUKIHIME resource pack."""
from concurrent.futures import ProcessPoolExecutor, ThreadPoolExecutor
import hashlib
from pathlib import Path
import shutil
import time

from . import language
from .asset_profile import MARKER, bind_project
from .archives import ARCHIVES, RECORD, SECTOR, initialize_worker, nx_unpack, rebuild_archive
from .media import rebuild_audio, rebuild_movies
from .strip_names import packaged_strip_names
from .switch import PROGRAM_ID, check_romfs, write_json

FONT = Path('zc/arshanghaisonggbpro_lt.otf')
COPY = ('allscr.mrg', 'knife1.bfsar', 'exfont_nx01.bffnt', 'saveicon.tga',
        'saveicon_zc.tga', 'titlemenu_(c)type-moon.tga')


def sha_row(root, path):
    with path.open('rb') as stream:
        digest = hashlib.file_digest(stream, 'sha256').hexdigest()
    return dict(path=path.relative_to(root).as_posix(), bytes=path.stat().st_size, sha256=digest)


def subset_primary_font(source, font, target, selected):
    from fontTools import subset

    names = (source / 'w_allui.nam').read_bytes()
    count = len(names) // 32
    ordinal = next((i for i in range(count)
                    if names[i*32:(i+1)*32].startswith(b'SYSMES_TEXT_ML.')), None)
    if ordinal is None:
        raise ValueError('missing SYSMES_TEXT_ML, required to check font coverage')
    sector, stored, _ = RECORD.unpack_from((source / 'w_allui.hed').read_bytes(), ordinal * RECORD.size)
    with (source / 'w_allui.mrg').open('rb') as archive:
        archive.seek(sector * SECTOR)
        messages = language.sysmes_rows(nx_unpack(archive.read(stored * SECTOR)))

    text_parts = language.unpack_mzp(selected)[1::2]
    text_parts += [message for slot in language.KEEP for message in messages[slot]]
    required = {ord(char) for block in text_parts for char in block.decode('utf-8', 'replace')
                if char.isprintable() and not char.isspace()}
    required.update(map(ord, '简体中文日本語月姬'))
    options = subset.Options()
    options.recalc_timestamp = False
    primary = subset.load_font(str(font), options)
    cmap = primary.getBestCmap()
    missing = required.difference(cmap)
    if missing:
        codes = ', '.join(f'U+{code:04X}' for code in sorted(missing))
        raise ValueError(f'original Chinese font lacks required glyphs: {codes}')
    # Retain common UI characters and the existing two-glyph fallback slot.
    common = set(range(0x20, 0x0250)) | set(range(0x2000, 0x2700))
    common |= set(range(0x3000, 0x3100)) | set(range(0xff00, 0xffef))
    retained = (required | (common & cmap.keys())) - {0x55de, 0x89cd}
    keep = subset.Subsetter(options=options)
    keep.populate(unicodes=retained)
    keep.subset(primary)
    subset.save_font(primary, str(target), options)
    print(f'Font: {len(required):,} required glyphs covered; '
          f'{font.stat().st_size:,} -> {target.stat().st_size:,} bytes', flush=True)


def copy_essentials(source, output, scratch, font):
    for name in COPY:
        shutil.copyfile(source / name, output / name)
    selected = language.select_script((source / 'script_text.mrg').read_bytes())
    (output / 'script_text.mrg').write_bytes(selected)
    (output / 'language-profile.txt').write_bytes(
        b'knife-languages-v1\n0\tja\tJapanese\n2\tzc\tSimplified Chinese\n')
    primary = scratch / 'fonts-main.otf'
    subset_primary_font(source, font, primary, selected)
    profile = language.make_fonts(source, output, primary)
    write_json(output / 'font-profile.json', profile)


def build_id(exefs):
    """Read the NSO module's build identity; the asset index is keyed separately."""
    with (exefs / 'main').open('rb') as stream:
        header = stream.read(0x60)
    if header[:4] != b'NSO0' or len(header) != 0x60:
        raise ValueError('ExeFS main is not NSO')
    return header[0x40:0x60].hex()


def assemble(romfs, output, scratch, jobs, ffmpeg):
    check_romfs(romfs)
    started = time.monotonic()
    source_build = build_id(romfs.parent / 'exefs')
    print(f'Switch main build ID {source_build[:16]}', flush=True)
    strips = packaged_strip_names()
    font = romfs / FONT
    audio_jobs = min(6, max(1, jobs // 4))
    with ProcessPoolExecutor(jobs - audio_jobs,
                             initializer=initialize_worker, initargs=(romfs, font)) as processes, \
            ProcessPoolExecutor(audio_jobs) as audio_processes:
        with ThreadPoolExecutor(max_workers=5) as coordinators:
            with ThreadPoolExecutor(max_workers=min(4, max(1, jobs // 3))) as video_pool:
                audio = coordinators.submit(rebuild_audio, romfs, output, scratch / 'audio',
                                            audio_processes)
                video = coordinators.submit(rebuild_movies, romfs, output, ffmpeg, video_pool)
                essentials = coordinators.submit(copy_essentials, romfs, output, scratch, font)
                futures = [
                    coordinators.submit(rebuild_archive, romfs, output, name, strips,
                                        processes, jobs if name == 'w_allpac' else max(3, jobs // 3))
                    for name in ARCHIVES
                ]
                archive_rows = [future.result() for future in futures]
                audio_banks, packed_names = audio.result()
                video.result()
                essentials.result()
    manifest = make_manifest(output, source_build, archive_rows, audio_banks, packed_names)
    print(f'Asset pack prepared in {time.monotonic() - started:.1f}s', flush=True)
    return manifest


def make_manifest(output, source_build, archive_rows, audio_banks, packed_names):
    # Hash sequentially on the same disk; parallel file seeks reduce HDD throughput.
    files = [sha_row(output, path) for path in sorted(output.rglob('*'))
             if path.is_file() and path.name not in {MARKER, '.source.json'}]
    codecs = sorted({int(field.split('_')[1]) for archive in archive_rows
                     for field in archive if field.startswith('codec_')})
    volumes = {archive['name']: archive['volumes'] for archive in archive_rows if archive['volumes'] > 1}
    manifest = {
        'schema': 'knife-540p-assets-v1',
        'method': 'native-540p-encoded-unorm-v2',
        'color_contract': 'encoded-unorm8-v1',
        'render': [960, 540],
        'display': [960, 540],
        'languages': ['ja', 'zc'],
        'language_ids': [0, 2],
        'default_language_id': 2,
        'source': {'program_id': PROGRAM_ID, 'build_id': source_build},
        'picture_preprocessing': {'reference_height': 540, 'width_height_scale': 0.7,
                                  'encoder': 'ispc-bc1-bc3',
                                  'story_resolution': 'single-native-v1',
                                  'w_allpac_storage': 'adaptive-nxcx',
                                  'protected': ['technical masks', 'gallery cells', 'language plate']},
        'archives': archive_rows,
        'story_archive_volumes': volumes,
        'audio_banks': audio_banks,
        'packed_streams': packed_names,
        'codecs': codecs,
        'verification': {'files_hashed': True},
        'statistics': {'files': len(files), 'bytes': sum(row['bytes'] for row in files),
                       'textures': sum(row.get('images', 0) for row in archive_rows)},
        'files': files,
    }
    write_json(output / MARKER, manifest)
    return manifest
