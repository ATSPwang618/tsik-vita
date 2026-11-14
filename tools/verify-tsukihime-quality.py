#!/usr/bin/env python3
"""Verify candidate textures with the production CPU decoder; stage safe outputs.

Never modifies the running pack or editable project. Low-colour/grayscale
changes are reverted to original bytes, protecting P8/R8 fallback eligibility.
All accepted images have identical alpha, dimensions, format and byte budgets.
"""
import argparse, collections, ctypes, hashlib, importlib.util, io, json, math
from pathlib import Path
import struct, time
import numpy as np
from PIL import Image
from restore_tsukihime_quality import rows, read_at, unpack, members, atlas, pack, sha_file
from vita_image_metadata import image_info, runtime_layout

def sha(data):return hashlib.sha256(data).hexdigest()
def json_write(path,data):
    path.parent.mkdir(parents=True,exist_ok=True)
    path.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')

def main(a):
    spec=importlib.util.spec_from_file_location('repair_quality',Path(__file__).with_name('repair-tsukihime-assets.py'))
    repair=importlib.util.module_from_spec(spec);spec.loader.exec_module(repair)
    strip_names=repair.strip_names(Path(__file__).resolve().parents[1]/'knife/knife/data/exe_tables_overseas.bin')
    lib=ctypes.CDLL(str(a.decoder.resolve()));decode=lib.export_gxt_rgba
    decode.argtypes=[ctypes.c_void_p,ctypes.c_size_t,ctypes.c_void_p,ctypes.c_size_t];decode.restype=ctypes.c_int32
    def pixels(raw):
        info=image_info(raw);w,h=info['physical'];payload=raw[32:info['envelope_bytes']]
        if info['codec']==9:
            src=ctypes.create_string_buffer(payload);out=ctypes.create_string_buffer(w*h*4)
            if decode(src,len(payload),out,len(out))!=w*h*4:raise ValueError('production decoder rejected candidate')
            return np.frombuffer(out.raw,dtype=np.uint8).reshape(h,w,4)
        with Image.open(io.BytesIO(payload)) as image:return np.array(image.convert('RGBA'))
    a.output.mkdir(parents=True,exist_ok=True);summary=[]
    for archive in a.archives.split(','):
        report=json.loads((a.candidate/f'{archive}.json').read_text(encoding='utf-8'))
        for name,identity in report['before_files'].items():
            if sha_file(a.assets/name)!=identity:raise ValueError('current source changed: '+name)
        for name,identity in report['after_files'].items():
            if sha_file(a.candidate/name)!=identity['sha256']:raise ValueError('candidate source changed: '+name)
        oldrows,tail=rows(a.assets,archive);newrows,ntail=rows(a.candidate,archive)
        if len(oldrows)!=len(newrows) or tail!=ntail:raise ValueError('archive table changed')
        edited=json.loads((a.editable/archive/'manifest.json').read_text(encoding='utf-8'))
        exportmap=collections.defaultdict(list)
        for r in edited['records']:exportmap[(r['index'],r.get('member') or '')].append(r)
        for r in edited['records']:
            r['language_strips']=2 if r.get('member') is None and r['name'].rsplit('.',1)[0].split('_')[0].upper() in strip_names else 1
        skips=collections.Counter();counts=collections.Counter();seen={};hed=bytearray();accepted=[];began=time.monotonic()
        with (a.assets/f'{archive}.mrg').open('rb') as src,(a.candidate/f'{archive}.mrg').open('rb') as cand,(a.output/f'{archive}.mrg.partial').open('wb') as dst:
            for index,(orow,nrow) in enumerate(zip(oldrows,newrows)):
                old=read_at(src,orow);new=read_at(cand,nrow);oldraw=unpack(old);newraw=unpack(new)
                oi,ni=members(oldraw),members(newraw)
                if len(oi)!=len(ni):raise ValueError('member count')
                if not oi and old!=new:raise ValueError('non-image bytes changed')
                output=[];changed=False
                for (label,before),(nlabel,after) in zip(oi,ni):
                    if label!=nlabel:raise ValueError('member name changed')
                    if before==after:output.append((label,before));counts['unchanged_images']+=1;continue
                    bi,ai=image_info(before),image_info(after)
                    for key in ('logical','physical','codec','format','gpu_payload_bytes','cdram_allocation_bytes'):
                        if bi[key]!=ai[key]:raise ValueError(f'{archive}/{index} contract {key}')
                    oldpix=pixels(before);newpix=pixels(after)
                    if not np.array_equal(oldpix[:,:,3],newpix[:,:,3]):raise ValueError('alpha changed')
                    if bi['codec']==9 and bi['format']=='dxt5':
                        bo=32+struct.unpack_from('<I',before,44)[0];no=32+struct.unpack_from('<I',after,44)[0]
                        if np.frombuffer(before[bo:],np.uint8).reshape(-1,16)[:,:8].tobytes()!=np.frombuffer(after[no:],np.uint8).reshape(-1,16)[:,:8].tobytes():raise ValueError('DXT alpha block changed')
                    palette=np.unique(oldpix.view(np.uint32)).size<=256
                    gray=np.array_equal(oldpix[:,:,0],oldpix[:,:,1]) and np.array_equal(oldpix[:,:,0],oldpix[:,:,2])
                    if palette or gray:
                        output.append((label,before));skips['palette' if palette else 'grayscale']+=1;continue
                    recs=exportmap[(index,label)]
                    if not recs:raise ValueError('editable identity missing')
                    for record in recs:
                        # Also protects any user's manual edits made after export.
                        if sha_file(a.editable/record['path'])!=record['sha256']:raise ValueError('editable image modified: '+record['path'])
                        slots=record['language_strips']
                        if runtime_layout(ai,slots)!=runtime_layout(bi,slots):raise ValueError('runtime layout changed')
                        if runtime_layout(ai,slots)['rgba_pitch_bytes']>524288:raise ValueError('story budget exceeded')
                        destination=a.output/'editable'/record['path'];destination.parent.mkdir(parents=True,exist_ok=True)
                        image=Image.fromarray(newpix)
                        if image.getchannel('A').getextrema()==(255,255):image=image.convert('RGB')
                        image.save(destination,format='PNG',compress_level=6)
                        with Image.open(destination) as check:
                            if not np.array_equal(np.array(check.convert('RGBA')),newpix):raise ValueError('PNG roundtrip')
                        record.update(bytes=destination.stat().st_size,sha256=sha_file(destination),rgba_sha256=sha(newpix.tobytes()),source_kimg_sha256=sha(after),method='original-source-same-size-production-decoder')
                    accepted.append(dict(index=index,member=label,physical=ai['physical'],codec=ai['codec'],gpu_payload_bytes=ai['gpu_payload_bytes']))
                    output.append((label,after));changed=True;counts['changed_images']+=1
                # Reverting guards can change one member in an atlas; rebuild it.
                raw=(atlas(output) if oldraw[:4]==b'KATL' else output[0][1]) if output else oldraw
                encoded=pack(raw) if changed else old
                key=(orow,nrow,sha(encoded))
                if key in seen:hed.extend(seen[key])
                else:
                    record=struct.pack('<IHH',dst.tell()//2048,math.ceil(len(encoded)/2048),math.ceil(len(raw)/2048) if changed else orow[2])
                    seen[key]=record;hed.extend(record);dst.write(encoded);dst.write(b'\0'*(-len(encoded)%2048))
                if index%500==0:print(f'{archive}: verified {index}/{len(oldrows)} changed={counts["changed_images"]} guards={sum(skips.values())} seconds={time.monotonic()-began:.1f}',flush=True)
        hed.extend(tail);(a.output/f'{archive}.hed').write_bytes(hed);(a.output/f'{archive}.mrg.partial').replace(a.output/f'{archive}.mrg')
        edited['bytes']=sum(r['bytes'] for r in edited['records'])
        json_write(a.output/'editable'/archive/'manifest.json',edited)
        result=dict(archive=archive,entries=len(oldrows),counts=dict(counts),guards=dict(skips),accepted=accepted,
                    files={f'{archive}.{s}':dict(bytes=(a.output/f'{archive}.{s}').stat().st_size,sha256=sha_file(a.output/f'{archive}.{s}')) for s in ('hed','mrg')},
                    production_decoder_sha256=sha_file(a.decoder),elapsed_seconds=time.monotonic()-began)
        json_write(a.output/f'{archive}-verified.json',result);summary.append(result)
        print(f'{archive} verification complete',flush=True)
    json_write(a.output/'verification.json',dict(status='PASS-host-pixels-budgets',hardware_verified=False,archives=summary))

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for name in ('assets','candidate','editable','decoder','output'):p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--archives',default='w_allpac,w_allpaccg,w_allpacml');main(p.parse_args())
