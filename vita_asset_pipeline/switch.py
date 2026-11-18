"""Convert gamecard containers and extract the supported Switch base RomFS."""
import hashlib
import json
import re
import subprocess

from .container import entries, remux_xci, write_entries

PROGRAM_ID = '010057a01e4d4000'
BASE_REQUIREMENTS = ('w_allpac.mrg', 'w_allui.mrg', 'script_text.mrg', 'allscr.mrg')


def write_json(path, value):
    pending = path.with_suffix(path.suffix + '.writing')
    pending.write_text(json.dumps(value, ensure_ascii=False, indent=2) + '\n',
                       encoding='utf-8', newline='\n')
    pending.replace(path)


def identity(path):
    status = path.stat()
    with path.open('rb') as src:
        first = src.read(1024**2)
        src.seek(max(0, status.st_size - 1024**2))
        last = src.read()
    return dict(bytes=status.st_size, edges=hashlib.sha256(first + last).hexdigest())


def hactool(executable, keys, work, log, *args):
    command = [executable, '-k', str(keys), '--disablekeywarns', '--suppresskeys', *args]
    private_lines = re.compile(r'(?i)key|signature')
    with (work / log).open('w', encoding='utf-8', newline='\n') as log_file:
        process = subprocess.Popen(command, cwd=work, stdout=subprocess.PIPE,
                                   stderr=subprocess.STDOUT, text=True,
                                   encoding='utf-8', errors='replace')
        assert process.stdout is not None
        for line in process.stdout:
            if not private_lines.search(line):
                log_file.write(line)
        if process.wait():
            raise RuntimeError(f'hactool failed. See {work / log}')
    return (work / log).read_text(encoding='utf-8')


def check_romfs(romfs):
    for path in BASE_REQUIREMENTS:
        if not (romfs / path).is_file():
            raise ValueError(f'RomFS is missing the expected TSUKIHIME resource {path}')


def source_nsp(source, output, cache):
    if source.suffix.lower() == '.nsp':
        return source
    nsp = output / 'tsukihime-source.nsp'
    marker = cache / 'nsp-source.json'
    stamp = identity(source)
    if nsp.exists():
        if not marker.is_file() or json.loads(marker.read_text(encoding='utf-8')) != stamp:
            raise ValueError(f'existing NSP does not belong to this conversion: {nsp}')
        return nsp
    remux_xci(source, nsp)
    write_json(marker, stamp)
    print(f'NSP: {nsp.stat().st_size:,} bytes', flush=True)
    return nsp


def extract_nsp(nsp, work, executable, keys):
    stamp = identity(nsp)
    marker = work / 'romfs-source.json'
    romfs = work / 'romfs'
    if marker.is_file():
        if json.loads(marker.read_text(encoding='utf-8')) != stamp:
            raise ValueError(f'work directory belongs to a different NSP: {work}')
        check_romfs(romfs)
        return romfs

    items = [entry for entry in entries(nsp) if entry.name.lower().endswith('.nca')]
    if not items:
        raise ValueError('NSP has no NCA entries')
    if romfs.exists():
        raise ValueError(f'incomplete extraction exists in {work}; choose a different work directory')
    program = max(items, key=lambda entry: entry.size)
    nca = work / program.name
    nca_marker = work / 'nca-source.json'
    if nca.is_file():
        if (not nca_marker.is_file() or json.loads(nca_marker.read_text(encoding='utf-8')) != stamp
                or nca.stat().st_size != program.size):
            raise ValueError(f'existing NCA cache does not match {nsp}')
    else:
        write_entries(nsp, nca, [program])
        write_json(nca_marker, stamp)
    info = hactool(executable, keys, work, 'nca.log', '-i', nca.name)
    if not re.search(r'Content Type:\s*Program', info, re.IGNORECASE):
        raise ValueError('largest NCA is not a program')
    if not re.search(r'(?:Title ID|Program ID)\s*:\s*' + PROGRAM_ID, info, re.IGNORECASE):
        raise ValueError('NSP is not the supported TSUKIHIME overseas base title')
    hactool(executable, keys, work, 'romfs.log', '--exefsdir=exefs', '--romfsdir=romfs', nca.name)
    check_romfs(romfs)
    write_json(marker, stamp)
    return romfs
