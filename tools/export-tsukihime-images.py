#!/usr/bin/env python3
"""Export current Vita images without resizing or modifying runtime archives.

GXT decoding uses the production Rust CPU decoder through --decoder (host shared
library built from image-export-gxt.rs). PNG/JPEG payloads are copied unchanged.
Output is a separate, manifest-bound editable tree, not a runtime asset pack.
"""
import argparse
from collections import Counter
from concurrent.futures import ThreadPoolExecutor
import ctypes
import hashlib
import importlib.util
import io
import json
import mmap
from pathlib import Path
import re
import struct
import subprocess
import time

from PIL import Image
from vita_image_metadata import image_info, images_in

ROOT = Path(__file__).resolve().parents[1]
spec = importlib.util.spec_from_file_location('repair_export', Path(__file__).with_name('repair-tsukihime-assets.py'))
repair = importlib.util.module_from_spec(spec)
spec.loader.exec_module(repair)
DEFAULT = ROOT / 'dist/TSUKIHIME-RE-540p-Compact-image-source'

def language_slots(name, member, strips, count):
    return count if member is None and name.rsplit('.',1)[0].split('_')[0].upper() in strips else 1


def digest(data):
    return hashlib.sha256(data).hexdigest()


def write_json(path, value):
    path.write_text(json.dumps(value, ensure_ascii=False, indent=2)+'\n', encoding='utf8', newline='\n')


def safe_stem(name):
    name = name.rsplit('.', 1)[0]
    name = re.sub(r'[<>:"/\\|?*\x00-\x1f]', '_', name).rstrip(' .')[:160] or 'unnamed'
    if name.split('.')[0].upper() in {'CON','PRN','AUX','NUL',*(f'COM{i}' for i in range(10)),*(f'LPT{i}' for i in range(10))}:
        name = '_'+name
    return name


def members(raw):
    if raw[:4] == b'KIMG':
        info = image_info(raw)
        from vita_image_metadata import native_display
        selected, _ = native_display(raw)
        yield None, selected, image_info(selected)
    elif raw[:4] == b'KATL':
        # Production metadata validation permits only zero sector padding.
        images_in(raw)
        count, = struct.unpack_from('<I', raw, 8)
        pos = 12
        for _ in range(count):
            nl, il = struct.unpack_from('<II', raw, pos); pos += 8
            name = raw[pos:pos+nl].decode('utf8'); pos += nl
            value = raw[pos:pos+il]; pos += il
            info = image_info(value)
            yield name, value[:info['envelope_bytes']], info


def entries(assets, archive):
    hed = (assets/f'{archive}.hed').read_bytes()
    if len(hed)%8:
        raise ValueError(f'{archive}: invalid HED length')
    nam = assets/f'{archive}.nam'
    names = nam.read_bytes() if nam.exists() else None
    with (assets/f'{archive}.mrg').open('rb') as f, mmap.mmap(f.fileno(),0,access=mmap.ACCESS_READ) as mm:
        ended = False
        for index,(sector,stored,_) in enumerate(struct.iter_unpack('<IHH',hed)):
            if sector == 0xffffffff:
                ended = True
                break
            if (sector+stored)*2048 > len(mm):
                raise ValueError(f'{archive}[{index}]: extent')
            name = (names[index*32:(index+1)*32].split(b'\0')[0].split(b'\r')[0].decode('utf8')
                    if names is not None else f'{index:05d}')
            yield index,name,repair.unpack(mm[sector*2048:(sector+stored)*2048]) if stored else b''
        if not ended:
            raise ValueError(f'{archive}: missing HED sentinel')


def decode_library(path):
    lib = ctypes.CDLL(str(path.resolve()))
    fn = lib.export_gxt_rgba
    fn.argtypes = [ctypes.c_void_p,ctypes.c_size_t,ctypes.c_void_p,ctypes.c_size_t]
    fn.restype = ctypes.c_int32
    return fn


def bntx_members(raw, cache, index, scan):
    count, = struct.unpack_from('<I',raw,36)
    table, = struct.unpack_from('<Q',raw,40)
    if count>4096 or table+8*count>len(raw):raise ValueError('BNTX table')
    for i in range(count):
        at, = struct.unpack_from('<Q',raw,table+i*8)
        w,h=struct.unpack_from('<II',raw,at+36)
        name_at,=struct.unpack_from('<Q',raw,at+96)
        length,=struct.unpack_from('<H',raw,name_at)
        name=raw[name_at+2:name_at+2+length].decode('utf8',errors='replace')
        if scan:
            yield name,b'',dict(codec='BNTX',physical=[w,h],logical=[w,h])
        else:
            payload=(cache/f'{index}_{i}.png').read_bytes()
            image=b'KIMG'+struct.pack('<7I',1,w,h,w,h,2,len(payload))+payload
            yield name,image,image_info(image)


def prepare_cache(args):
    cache=args.bntx_cache.resolve()
    if cache.exists() and any(cache.iterdir()):
        raise ValueError('use an empty BNTX cache directory')
    cache.mkdir(parents=True,exist_ok=True)
    sources={}
    for hed in sorted(args.assets.glob('*.hed')):
        subprocess.run([str(args.kdu.resolve()),'--romfs',str(args.assets.resolve()),
                        'export-bntx',hed.stem,str(cache/hed.stem)],check=True)
        for suffix in ('hed','mrg','nam'):
            p=args.assets/f'{hed.stem}.{suffix}'
            if p.exists():sources[p.name]=repair.file_sha(p)
    for p in sorted(args.assets.glob('*.bffnt')):
        subprocess.run([str(args.kdu.resolve()),'--romfs',str(args.assets.resolve()),'bffnt',p.name,
                        str(cache/(p.stem+'.png'))],check=True)
        sources[p.name]=repair.file_sha(p)
    write_json(cache/'manifest.json',dict(sources=sources,kdu_sha256=repair.file_sha(args.kdu),
        files={p.relative_to(cache).as_posix():repair.file_sha(p) for p in cache.rglob('*.png')}))


def export_image(job, output, decode):
    folder,stem,raw,info,record = job
    from vita_image_metadata import native_display
    raw,_ = native_display(raw)
    info = image_info(raw)
    payload = raw[32:]
    w,h = info['physical']
    if info['codec'] == 9:
        source = ctypes.create_string_buffer(payload)
        pixels = ctypes.create_string_buffer(w*h*4)
        if decode(source,len(payload),pixels,len(pixels)) != w*h*4:
            raise ValueError(f'production GXT decoder rejected {folder}/{stem}')
        rgba = pixels.raw
        image = Image.frombytes('RGBA',(w,h),rgba)
        # Implicit alpha=255 is exact for an opaque RGBA image; no quantization.
        if image.getchannel('A').getextrema() == (255,255):
            image = image.convert('RGB')
        buffer = io.BytesIO(); image.save(buffer,format='PNG',compress_level=6)
        encoded,extension,mode = buffer.getvalue(),'.png','production-gxt-to-png'
    elif info['codec'] in (1,2,7):
        with Image.open(io.BytesIO(payload)) as image:
            image.load()
            if image.size != (w,h):
                raise ValueError('payload dimensions disagree with KIMG')
            rgba = image.convert('RGBA').tobytes()
            extension = {'PNG':'.png','JPEG':'.jpg'}[image.format]
        encoded,mode = payload,'original-payload'
    else:
        raise ValueError(f'unsupported codec {info["codec"]}: {folder}/{stem}')
    path = output/folder/(stem+extension)
    if path.exists():
        raise ValueError(f'output collision: {path}')
    path.write_bytes(encoded)
    # Read the actual output back; includes alpha and RGB in transparent pixels.
    with Image.open(path) as check:
        check.load()
        if check.size != (w,h) or check.convert('RGBA').tobytes() != rgba:
            raise ValueError(f'pixel round-trip mismatch: {path}')
    return dict(**record,path=path.relative_to(output).as_posix(),logical=info['logical'],
                physical=[w,h],codec=info['codec'],bytes=len(encoded),sha256=digest(encoded),
                rgba_sha256=digest(rgba),source_kimg_sha256=digest(raw),method=mode)


def run(args):
    assets,output = args.assets.resolve(),args.output.resolve()
    if output == assets or output.is_relative_to(assets) or assets.is_relative_to(output):
        raise ValueError('output must be separate from runtime assets')
    if output.exists() and not args.scan:
        raise ValueError('output already exists; choose a fresh directory, never overwrite edits')
    marker = (assets/'vita-540p-assets.json').read_bytes()
    source_manifest = json.loads(marker)
    expected = {r['path']:r for r in source_manifest['files']}
    if not args.scan:
        cache_manifest=json.loads((args.bntx_cache/'manifest.json').read_text())
        for name,identity in cache_manifest['sources'].items():
            if expected[name]['sha256']!=identity:raise ValueError(f'stale BNTX cache source: {name}')
        for name,identity in cache_manifest['files'].items():
            if repair.file_sha(args.bntx_cache/name)!=identity:raise ValueError(f'BNTX cache mismatch: {name}')
    decode = None if args.scan else decode_library(args.decoder)
    if not args.scan:
        output.mkdir(parents=True)
        write_json(output/'manifest.json',{'complete':False,'source_manifest_sha256':digest(marker)})
    result = dict(profile='vita-native540-unpack-v1',complete=False,source='../TSUKIHIME-RE/assets',
                  source_manifest_sha256=digest(marker),languages=source_manifest['languages'],
                  layout='<archive>/<entry stem>[__<member stem>].png or .jpg; collisions append index',
                  runtime_pixels=True,resized=False,language_strips_split=False,archives=[],loose_files=[])
    strips = repair.strip_names(ROOT/'knife/knife/data/exe_tables_overseas.bin')
    with ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for archive in sorted(p.stem for p in assets.glob('*.hed')):
            for suffix in ('hed','nam','mrg'):
                p = assets/f'{archive}.{suffix}'
                if not p.exists() and suffix == 'nam':continue
                row = expected[p.name]
                if p.stat().st_size != row['bytes'] or repair.file_sha(p)!=row['sha256']:
                    raise ValueError(f'archive hash mismatch: {p.name}')
            records,skipped,used,pending,auxiliary = [],[],set(),[],[]
            kinds = Counter();codecs=Counter();entry_count=0
            if not args.scan:(output/archive).mkdir()
            for index,name,raw in entries(assets,archive):
                entry_count+=1
                is_bntx=raw[:4]==b'BNTX'
                found=list(bntx_members(raw,args.bntx_cache/archive,index,args.scan) if is_bntx else members(raw))
                kinds[raw[:4].hex() if raw else 'empty']+=1
                if not found:
                    # Unexpected image containers must never silently disappear.
                    if raw.startswith((b'BNTX',b'GXT\0',b'\x89PNG',b'\xff\xd8')):
                        raise ValueError(f'unhandled image container {archive}[{index}] {name}')
                    skipped.append(dict(index=index,name=name,magic=raw[:8].hex(),bytes=len(raw)))
                    if raw.startswith(b'mrgd00') and not args.scan:
                        path=output/archive/f'{index:05d}-{safe_stem(name)}.mzp'
                        path.write_bytes(raw)
                        auxiliary.append(dict(index=index,name=name,path=path.relative_to(output).as_posix(),
                                              bytes=len(raw),sha256=digest(raw),method='original-auxiliary-container'))
                for member,value,info in found:
                    codecs[str(info['codec'])]+=1
                    stem=safe_stem(name)+(('__'+safe_stem(member)) if member is not None else '')
                    candidate=stem;suffix=0
                    while candidate.casefold() in used:
                        suffix+=1;candidate=f'{stem}__{index:05d}_{suffix}'
                    used.add(candidate.casefold())
                    record=dict(index=index,name=name,member=member,
                                source_format='BNTX' if is_bntx else raw[:4].decode(),
                                language_strips=language_slots(name,member,strips,len(source_manifest['languages'])))
                    if args.scan:continue
                    pending.append(pool.submit(export_image,(archive,candidate,value,info,record),output,decode))
                    if len(pending)>=args.jobs*2:
                        records.extend(f.result() for f in pending);pending.clear()
                if index and index%1000==0:
                    print(json.dumps({'archive':archive,'entries_scanned':entry_count,'images':sum(codecs.values())}),flush=True)
            records.extend(f.result() for f in pending)
            report=dict(name=archive,entries=entry_count,images=sum(codecs.values()),files=len(records),
                        bytes=sum(r['bytes'] for r in records),auxiliary_files=len(auxiliary),
                        auxiliary_bytes=sum(r['bytes'] for r in auxiliary),skipped=len(skipped),errors=0,
                        codecs=dict(codecs),entry_magics=dict(kinds),manifest=f'{archive}/manifest.json')
            result['archives'].append(report)
            if not args.scan:
                write_json(output/archive/'manifest.json',dict(**report,records=records,auxiliary=auxiliary,skipped_entries=skipped))
            print(json.dumps(report),flush=True)
    # Current pack's only loose images are TGA. Scan recursively so new PNG/JPEG
    # additions cannot be missed by a hardcoded directory list.
    for p in sorted(assets.rglob('*')):
        if p.suffix.lower() not in ('.png','.jpg','.jpeg','.tga','.bmp','.webp') or not p.is_file():continue
        relative=p.relative_to(assets).as_posix();row=expected[relative]
        if p.stat().st_size!=row['bytes'] or repair.file_sha(p)!=row['sha256']:raise ValueError(relative)
        if args.scan:
            result['loose_files'].append({'source':relative});continue
        with Image.open(p) as im:
            im.load();rgba=im.convert('RGBA');buffer=io.BytesIO()
            if im.format in ('PNG','JPEG'):
                encoded=p.read_bytes();ext='.png' if im.format=='PNG' else '.jpg'
            else:
                rgba.save(buffer,format='PNG',compress_level=6);encoded=buffer.getvalue();ext='.png'
            dest=output/'loose'/Path(relative).with_suffix(ext);dest.parent.mkdir(parents=True,exist_ok=True)
            if dest.exists():raise ValueError('loose image collision')
            dest.write_bytes(encoded)
            with Image.open(dest) as check:
                assert check.convert('RGBA').tobytes()==rgba.tobytes()
            result['loose_files'].append(dict(source=relative,path=dest.relative_to(output).as_posix(),
                physical=list(im.size),bytes=len(encoded),sha256=digest(encoded),rgba_sha256=digest(rgba.tobytes())))
    if (assets/'vita-540p-assets.json').read_bytes()!=marker:raise ValueError('runtime manifest changed during export')
    result['font_sheets']=[]
    for p in sorted(assets.glob('*.bffnt')):
        if args.scan:
            result['font_sheets'].append({'source':p.name});continue
        source=args.bntx_cache/(p.stem+'.png');encoded=source.read_bytes()
        dest=output/'fonts'/(p.stem+'.png');dest.parent.mkdir(exist_ok=True);dest.write_bytes(encoded)
        with Image.open(dest) as image:
            image.load()
            result['font_sheets'].append(dict(source=p.name,path=dest.relative_to(output).as_posix(),
                physical=list(image.size),bytes=len(encoded),sha256=digest(encoded),
                rgba_sha256=digest(image.convert('RGBA').tobytes())))
    result.update(complete=not args.scan,files=sum(r['files'] for r in result['archives'])+len(result['loose_files']),
                  image_entries=sum(r['images'] for r in result['archives'])+len(result['loose_files']),
                  bytes=sum(r['bytes'] for r in result['archives'])+sum(r.get('bytes',0) for r in result['loose_files']),
                  errors=0,generated_at_unix=int(time.time()),exporter_sha256=repair.file_sha(Path(__file__)),
                  production_decoder_source_sha256=repair.file_sha(ROOT/'knife/knife-core/src/format/gxt_decode.rs'))
    result['files']+=len(result['font_sheets'])
    result['image_entries']+=len(result['font_sheets'])
    result['bytes']+=sum(r.get('bytes',0) for r in result['font_sheets'])
    result['auxiliary_files']=sum(r['auxiliary_files'] for r in result['archives'])
    result['auxiliary_bytes']=sum(r['auxiliary_bytes'] for r in result['archives'])
    if not args.scan:
        result['decoder_library_sha256']=repair.file_sha(args.decoder)
        result['bntx_cache_identity']=cache_manifest
        write_json(output/'manifest.json',result)
    if args.report:write_json(args.report,result)
    print(json.dumps({k:v for k,v in result.items() if k not in ('archives','loose_files','bntx_cache_identity')}),flush=True)


if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--assets',type=Path,default=ROOT/'dist/TSUKIHIME-RE/assets')
    p.add_argument('--output',type=Path,default=DEFAULT)
    p.add_argument('--decoder',type=Path)
    p.add_argument('--bntx-cache',type=Path,default=ROOT/'.work/image-export/bntx',
                   help='kdu export-bntx output, one subdirectory per archive')
    p.add_argument('--prepare-cache',action='store_true',help='use kdu to prepare BNTX and bitmap-font images only')
    p.add_argument('--kdu',type=Path,default=ROOT/'tools/kdu.exe')
    p.add_argument('--jobs',type=int,choices=range(1,9),default=4)
    p.add_argument('--scan',action='store_true')
    p.add_argument('--report',type=Path)
    a=p.parse_args()
    if a.prepare_cache:prepare_cache(a)
    else:
        if not a.scan and not a.decoder:p.error('--decoder is required for extraction')
        run(a)
