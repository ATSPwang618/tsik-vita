#!/usr/bin/env python3
"""Rebuild colour textures from original RomFS at EXACT current physical sizes.

Writes candidate archives only. Keeps logical coordinates, codec, GXT layout,
DXT alpha blocks and runtime byte budgets. Data/mask textures are excluded.
BC colour blocks compete against the old blocks using reference RGB error;
an old block is retained whenever no candidate is better. No runtime shader.
Requires Pillow, numpy and optionally ispc_texcomp (additional BC candidate).
"""
from __future__ import annotations
import argparse, collections, concurrent.futures, io, json, math
from pathlib import Path
import struct, time
import numpy as np
from PIL import Image, ImageFilter
from restore_tsukihime_quality import rows, read_at, unpack, members, atlas, pack, native, sha_file
from vita_image_metadata import image_info, runtime_layout

ARCHIVES = ('w_allpac', 'w_allpaccg', 'w_allpacml')
SRGB = {0x0b06, 0x1a06, 0x1c06, 0x2006}

def bntx_images(data):
    """Mipmap-0 reader matching production bntx.rs; rejects invalid extents."""
    if data[:4] != b'BNTX' or data[0x20:0x24] != b'NX  ': raise ValueError('BNTX header')
    count = struct.unpack_from('<I', data, 0x24)[0]
    ptr = struct.unpack_from('<Q', data, 0x28)[0]
    if not 0 < count <= 4096: raise ValueError('texture count')
    for i in range(count):
        p = struct.unpack_from('<Q', data, ptr + 8*i)[0]
        if data[p:p+4] != b'BRTI': raise ValueError('BRTI')
        fmt, w, h = (struct.unpack_from('<I', data, p+o)[0] for o in (0x1c, 0x24, 0x28))
        namep, mipp = (struct.unpack_from('<Q', data, p+o)[0] for o in (0x60, 0x70))
        nl = struct.unpack_from('<H', data, namep)[0]
        name = data[namep+2:namep+2+nl].decode('utf-8')
        if fmt not in SRGB:
            yield name, None, fmt
            continue
        if not 0 < w <= 32768 or not 0 < h <= 32768: raise ValueError('source dimensions')
        bw, bpb = (1,4) if fmt == 0x0b06 else (4,8 if fmt == 0x1a06 else 16)
        wb,hb = (w+bw-1)//bw,(h+bw-1)//bw
        start = struct.unpack_from('<Q', data, mipp)[0]
        src = np.frombuffer(data, dtype=np.uint8)
        if struct.unpack_from('<H', data, p+0x12)[0] == 1:
            linear = data[start:start+wb*hb*bpb]
        else:
            bh = 1 << (struct.unpack_from('<I', data, p+0x34)[0] & 7)
            y,x = np.indices((hb,wb),dtype=np.int64); xb=x*bpb; row=wb*bpb
            off=((y//(8*bh))*512*bh*((row+63)//64)+(y%(8*bh)//8)*512
                 +(xb//64)*512*bh+((xb%64)//32)*256
                 +((y%8)//2)*64+(y%2)*16+((xb%32)//16)*32+xb%16)
            addr=start+off[...,None]+np.arange(bpb)
            if int(addr.max())>=len(data): raise ValueError('BNTX payload bounds')
            linear=src[addr].tobytes()
        if len(linear)!=wb*hb*bpb: raise ValueError('source length')
        if fmt==0x0b06: image=Image.frombytes('RGBA',(w,h),linear)
        else:
            code={0x1a06:'DXT1',0x1c06:'DXT5',0x2006:'DX10'}[fmt]
            header=native().dds(linear,w,h,code)
            if code=='DX10':header=header[:128]+struct.pack('<5I',98,3,0,1,0)+linear
            image=Image.open(io.BytesIO(header)).convert('RGBA')
        yield name,image,fmt

def decode(raw):
    info=image_info(raw);w,h=info['physical']
    if info['codec']==9:
        image= native().gxt_decode(raw[32:info['envelope_bytes']])[0].crop((0,0,w,h))
    else:image=Image.open(io.BytesIO(raw[32:info['envelope_bytes']])).convert('RGBA')
    if image.size!=(w,h):raise ValueError('decoded extent')
    return image

def reference_image(source,info,old):
    lw,lh=info['logical'];w,h=info['physical']
    if source.size==(lw,lh):strips=1
    elif source.width==lw and source.height//4*2==lh and lh%2==0 and h%2==0:strips=2
    else:raise ValueError(f'logical identity {source.size} vs {(lw,lh)}')
    out=Image.new('RGBA',(w,h))
    for dst,slot in enumerate((0,2) if strips==2 else (0,)):
        sh=source.height//(4 if strips==2 else 1)
        top=slot*source.height//4 if strips==2 else 0
        piece=source.crop((0,top,source.width,top+sh))
        # Pillow RGBA Lanczos uses associated alpha to avoid dark fringes.
        small=piece.resize((w,h//strips),Image.Resampling.LANCZOS)
        # NoAlpha effects may read RGB under zero alpha. Preserve this colour
        # information from the ORIGINAL image instead of zeroing it.
        a=np.array(small);hidden=a[:,:,3]==0
        if hidden.any():a[hidden,:3]=np.asarray(piece.convert('RGB').resize(small.size,Image.Resampling.LANCZOS))[hidden]
        out.paste(Image.fromarray(a),(0,dst*(h//strips)))
    # Exact existing alpha keeps geometry/masks and DXT5 alpha payload stable.
    out.putalpha(old.getchannel('A'))
    return out,strips

def block_errors(pixels,reference,weight=None):
    # Include RGB under transparent pixels: NoAlpha is a supported material.
    delta=pixels[:,:,:3].astype(np.float32)-reference[:,:,:3].astype(np.float32)
    h,w=delta.shape[:2]
    error=delta*delta
    if weight is not None:error*=weight[:,:,None]
    return error.reshape(h//4,4,w//4,4,3).sum(axis=(1,3,4)).reshape(-1)

def encode_dxt(reference,raw):
    import ispc_texcomp as ispc
    info=image_info(raw);w,h=reference.size;bw,bh=info['backing']
    gxt=raw[32:info['envelope_bytes']];bpe=8 if info['format']=='dxt1' else 16
    code='DXT1' if bpe==8 else 'DXT5';off=struct.unpack_from('<I',gxt,12)[0]
    original=np.frombuffer(native().unswizzle(gxt[off:],bw//4,bh//4,bpe),dtype=np.uint8).reshape(-1,bpe).copy()
    padded=np.pad(np.asarray(reference),((0,bh-h),(0,bw-w),(0,0)),mode='edge')
    def pixels(blocks):return np.asarray(Image.open(io.BytesIO(native().dds(blocks.tobytes(),bw,bh,code))).convert('RGBA'))
    original_pixels=pixels(original)
    valid=np.zeros((bh,bw),np.float32);valid[:h,:w]=1
    visible=valid*(padded[:,:,3].astype(np.float32)/255)**2
    best=original.copy();errors=block_errors(original_pixels,padded,valid)
    visible_errors=block_errors(original_pixels,padded,visible)
    before=float(errors.sum());visible_before=float(visible_errors.sum());picks=collections.Counter()
    # Keep a fixed small set of encoders, including a weak unsharp candidate.
    for sharp in (False,True):
        image=Image.fromarray(padded)
        if sharp:
            rgb=image.convert('RGB');blur=rgb.filter(ImageFilter.GaussianBlur(0.65))
            a=np.asarray(rgb,dtype=np.float32);d=np.clip((a-np.asarray(blur))*0.22,-5,5)
            image=Image.fromarray(np.uint8(np.clip(np.rint(a+d),0,255))).convert('RGBA');image.putalpha(Image.fromarray(padded[:,:,3]))
        stream=io.BytesIO();image.save(stream,format='DDS',pixel_format=code)
        candidates=[('pillow',stream.getvalue()[128:])]
        surf=ispc.RGBASurface(image.tobytes(),bw,bh)
        encoded=ispc.compress_blocks_bc1(surf) if bpe==8 else ispc.compress_blocks_bc3(surf)
        # ispc_texcomp 1.0.1's BC1 wrapper allocates 8bpp output although BC1
        # writes only 4bpp. Consume exactly the codec's documented block extent.
        if len(encoded) not in (bw*bh*bpe//16,bw*bh):raise ValueError('ISPC buffer extent')
        candidates.append(('ispc',encoded[:bw*bh*bpe//16]))
        for label,encoded in candidates:
            candidate=np.frombuffer(encoded,dtype=np.uint8).reshape(-1,bpe).copy()
            if len(candidate)!=len(best):raise ValueError('BC payload length')
            if bpe==16:candidate[:,:8]=original[:,:8]
            decoded=pixels(candidate)
            # DXT1 may encode transparent mode; never change implicit alpha.
            alpha_ok=(decoded[:,:,3]==original_pixels[:,:,3]).reshape(bh//4,4,bw//4,4).all(axis=(1,3)).reshape(-1)
            score=block_errors(decoded,padded,valid);vscore=block_errors(decoded,padded,visible)
            take=(score<errors)&(vscore<=visible_errors)&alpha_ok
            best[take]=candidate[take];errors[take]=score[take];visible_errors[take]=vscore[take]
            picks[label+('-sharp' if sharp else '-base')]+=int(take.sum())
    if bpe==16:assert np.array_equal(best[:,:8],original[:,:8])
    payload=native().swizzle(best.tobytes(),bw//4,bh//4,bpe)
    result=raw[:32]+gxt[:off]+payload
    assert len(result)==len(raw) and image_info(result)==info
    assert np.array_equal(np.asarray(decode(result))[:,:,3],np.asarray(decode(raw))[:,:,3])
    return result,dict(rgb_sse_before=before,rgb_sse_after=float(errors.sum()),
                       visible_sse_before=visible_before,visible_sse_after=float(visible_errors.sum()),
                       blocks=len(best),block_choices=dict(picks))

def improve_image(raw,source):
    info=image_info(raw);old=decode(raw)
    pixels=np.asarray(old)
    # Changing colour count could disable the engine's P8 fallback and increase
    # upload memory even with unchanged dimensions. Keep low-colour images exact.
    if np.unique(pixels.view(np.uint32)).size<=256:
        return raw,{'skip':'preserve-palette-eligibility'}
    if np.array_equal(pixels[:,:,0],pixels[:,:,1]) and np.array_equal(pixels[:,:,0],pixels[:,:,2]):
        return raw,{'skip':'preserve-grayscale'}
    ref,strips=reference_image(source,info,old)
    if info['codec']==9:
        result,metric=encode_dxt(ref,raw)
    else:
        if info['codec'] not in (1,2):return raw,{'skip':'non-colour-codec'}
        # Preserve PNG/JPEG codec, including R8 eligibility of single-channel PNG.
        if info.get('png_color_type') in (0,3,4):return raw,{'skip':'grayscale-or-palette'}
        encoded=io.BytesIO();candidate=ref.convert('RGB') if info.get('png_color_type')==2 or info['codec']==1 else ref
        if info['codec']==1:candidate.save(encoded,format='JPEG',quality=95,subsampling=0)
        else:candidate.save(encoded,format='PNG',compress_level=6)
        payload=encoded.getvalue();result=raw[:28]+struct.pack('<I',len(payload))+payload
        target=np.asarray(ref)[:,:,:3].astype(np.float32)
        error=lambda im:float(((np.asarray(im)[:,:,:3].astype(np.float32)-target)**2).sum())
        metric=dict(rgb_sse_before=error(old),rgb_sse_after=error(decode(result)))
        if metric['rgb_sse_after']>=metric['rgb_sse_before']:return raw,{'skip':'no-error-improvement'}
    updated=image_info(result)
    for key in ('logical','physical','codec','format','gpu_payload_bytes','cdram_allocation_bytes'):
        if updated[key]!=info[key]:raise ValueError('changed runtime contract: '+key)
    if runtime_layout(updated,strips)!=runtime_layout(info,strips):raise ValueError('changed fallback budget')
    if not np.array_equal(np.asarray(decode(result))[:,:,3],np.asarray(old)[:,:,3]):raise ValueError('alpha changed')
    return result,dict(**metric,logical=info['logical'],physical=info['physical'],codec=info['codec'],strips=strips,
                       runtime_layout=runtime_layout(info,strips),alpha_identical=True)

def process_entry(job):
    index,name,current,original=job;data=unpack(current);items=members(data)
    if not items:return current,[],{'non-image':1}
    # Never enhance rules, masks, placeholders or unchanged native containers.
    if all(max(image_info(raw)['physical'])<=4 for _,raw in items):return current,[],{'placeholder':1}
    original=unpack(original,original=True)
    if original[:4]==b'BNTX':source=list(bntx_images(original))
    elif original.startswith((b'\x89PNG',b'\xff\xd8')):source=[('',Image.open(io.BytesIO(original)).convert('RGBA'),None)]
    else:return current,[],{'non-colour-source':1}
    if len(source)!=len(items):raise ValueError(f'{index} source/member count')
    out=[];changes=[];skips=collections.Counter()
    for (label,raw),(slabel,image,fmt) in zip(items,source):
        info=image_info(raw)
        if label and label!=slabel:raise ValueError(f'{index}: member identity {label}/{slabel}')
        if image is None or info['codec'] in (7,8) or max(info['physical'])<=4:
            skips['data-or-placeholder']+=1;out.append((label,raw));continue
        new,report=improve_image(raw,image)
        out.append((label,new))
        if new!=raw:changes.append(dict(index=index,name=name,member=label,source_format=fmt,**report))
        else:skips[report.get('skip','same-bytes')]+=1
    if not changes:return current,[],dict(skips)
    result=atlas(out) if data[:4]==b'KATL' else out[0][1]
    return pack(result),changes,dict(skips)

def rebuild(args,archive):
    native()  # Initialize the shared module before workers access it.
    current,tail=rows(args.assets,archive);source,_=rows(args.romfs,archive)
    names=(args.assets/f'{archive}.nam').read_bytes();sn=(args.romfs/f'{archive}.nam').read_bytes()
    if len(current)!=len(source) or names!=sn:raise ValueError('archive identity mismatch '+archive)
    out=args.output;out.mkdir(parents=True,exist_ok=True)
    if (out/f'{archive}.json').exists():raise ValueError('candidate already exists')
    chosen=list(range(len(current))) if not args.indices else [int(i) for i in args.indices.split(',')]
    if args.indices:
        with (args.assets/f'{archive}.mrg').open('rb') as a,(args.romfs/f'{archive}.mrg').open('rb') as b:
            for i in chosen:
                name=names[i*32:(i+1)*32].split(b'\0')[0].decode().strip()
                old=read_at(a,current[i]);original=read_at(b,source[i]);new,changes,skip=process_entry((i,name,old,original))
                print(json.dumps(dict(index=i,name=name,changes=changes,skip=skip)),flush=True)
                for k,((_,v),(_,nv)) in enumerate(zip(members(unpack(old)),members(unpack(new)))):
                    (out/f'{archive}-{i}-{k}-before.kimg').write_bytes(v)
                    (out/f'{archive}-{i}-{k}-after.kimg').write_bytes(nv)
                    decode(v).save(out/f'{archive}-{i}-{k}-before.png');decode(nv).save(out/f'{archive}-{i}-{k}-after.png')
        return
    start=time.monotonic();seen={};hed=bytearray();changes=[];skips=collections.Counter()
    with (args.assets/f'{archive}.mrg').open('rb') as a,(args.romfs/f'{archive}.mrg').open('rb') as b, (out/f'{archive}.mrg.partial').open('wb') as dst,concurrent.futures.ThreadPoolExecutor(args.jobs) as pool:
        for first in range(0,len(current),args.jobs*2):
            batch=[];pending=set()
            for i in range(first,min(first+args.jobs*2,len(current))):
                name=names[i*32:(i+1)*32].split(b'\0')[0].split(b'\r')[0].decode()
                key=(current[i],source[i])
                future=None
                if key not in seen and key not in pending:
                    future=pool.submit(process_entry,(i,name,read_at(a,current[i]),read_at(b,source[i])));pending.add(key)
                batch.append((i,key,future))
            for i,key,future in batch:
                if key in seen:hed.extend(seen[key]);continue
                try:encoded,report,skip=future.result()
                except Exception as exc:raise RuntimeError(f'{archive}[{i}]') from exc
                raw=unpack(encoded);count=math.ceil(len(encoded)/2048)
                unc=math.ceil(len(raw)/2048) if report else current[i][2]
                record=struct.pack('<IHH',dst.tell()//2048,count,unc)
                seen[key]=record;hed.extend(record);dst.write(encoded);dst.write(b'\0'*(-len(encoded)%2048))
                changes.extend(report);skips.update(skip)
            if first%200 < args.jobs*2:print(f'{archive} {first}/{len(current)} changed={len(changes)} seconds={time.monotonic()-start:.1f}',flush=True)
    hed.extend(tail);(out/f'{archive}.hed').write_bytes(hed)
    (out/f'{archive}.mrg.partial').replace(out/f'{archive}.mrg')
    report=dict(archive=archive,entries=len(current),changed_images=len(changes),skips=dict(skips),changes=changes,
                elapsed_seconds=time.monotonic()-start,policy='original-source-same-size-alpha-v1',
                source_files={f'{archive}.{ext}':sha_file(args.romfs/f'{archive}.{ext}') for ext in ('hed','nam','mrg')},
                before_files={f'{archive}.{ext}':sha_file(args.assets/f'{archive}.{ext}') for ext in ('hed','nam','mrg')},
                after_files={f'{archive}.{ext}':dict(bytes=(out/f'{archive}.{ext}').stat().st_size,sha256=sha_file(out/f'{archive}.{ext}')) for ext in ('hed','mrg')})
    (out/f'{archive}.json').write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    print(f'{archive} completed: {len(changes)} images',flush=True)

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for flag in ('assets','romfs','output'):p.add_argument('--'+flag,type=Path,required=True)
    p.add_argument('--archives',default=','.join(ARCHIVES));p.add_argument('--indices');p.add_argument('--jobs',type=int,default=2)
    a=p.parse_args()
    for archive in a.archives.split(','):
        if archive not in ARCHIVES:raise ValueError('unsupported archive')
        rebuild(a,archive)
