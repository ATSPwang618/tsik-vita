"""Add a same-DXT-storage display tier; preserve the CPU KIMG byte-for-byte.

Only ordinary single images in the story/CG archives qualify. Rules, language
strips, atlases, grayscale and low-colour inputs retain their existing bytes.
This is offline asset creation, not a runtime upscaler or a larger GPU budget.
"""
import argparse,hashlib,importlib.util,io,json,math,struct
from pathlib import Path
import numpy as np
from PIL import Image
from vita_image_metadata import image_info,native_display

spec=importlib.util.spec_from_file_location('same_size',Path(__file__).with_name('rebuild-tsukihime-quality.py'))
q=importlib.util.module_from_spec(spec);spec.loader.exec_module(q)

def target_size(info):
    w,h=info['physical'];bw,bh=info['backing'];lw,lh=info['logical']
    scale=min(bw/w,bh/h,960/w,960/h,lw/w,lh/h,2.)
    size=(math.floor(w*scale),math.floor(h*scale))
    return size if min(size[0]/w,size[1]/h)>=1.05 else (w,h)

def seed_gxt(image,old):
    import ispc_texcomp as ispc
    info=image_info(old);w,h=image.size;bw,bh=info['backing'];bpe=8 if info['format']=='dxt1' else 16
    code='DXT1' if bpe==8 else 'DXT5'
    padded=Image.fromarray(np.pad(np.asarray(image),((0,bh-h),(0,bw-w),(0,0)),mode='edge'))
    buf=io.BytesIO();padded.save(buf,format='DDS',pixel_format=code)
    blocks=np.frombuffer(buf.getvalue()[128:],np.uint8).reshape(-1,bpe).copy()
    if bpe==16:
        # Pillow's alpha fit can introduce isolated large errors on fine hair.
        # Fit alpha separately, preferring the smaller maximum error per block.
        alt=np.frombuffer(ispc.compress_blocks_bc3(ispc.RGBASurface(padded.tobytes(),bw,bh)),np.uint8).reshape(-1,16)
        def alpha_error(b):
            decoded=np.asarray(Image.open(io.BytesIO(q.native().dds(b.tobytes(),bw,bh,code))).convert('RGBA'))[:,:,3]
            delta=np.abs(decoded.astype(np.int16)-np.asarray(padded)[:,:,3])
            return delta.reshape(bh//4,4,bw//4,4).max(axis=(1,3)).reshape(-1)
        take=alpha_error(alt)<alpha_error(blocks)
        blocks[take,:8]=alt[take,:8]
    payload=q.native().swizzle(blocks.tobytes(),bw//4,bh//4,bpe)
    gxt=bytearray(old[32:96]);struct.pack_into('<HH',gxt,56,w,h)
    out=bytearray(old[:32]);struct.pack_into('<II',out,16,w,h)
    return bytes(out)+bytes(gxt)+payload

def improve(raw,source):
    info=image_info(raw)
    if info['codec']!=9 or info['format'] not in ('dxt1','dxt5'):return raw,{'skip':'non-dxt'}
    if source.size!=tuple(info['logical']):return raw,{'skip':'language-or-identity'}
    size=target_size(info)
    if size==tuple(info['physical']):return raw,{'skip':'no-storage-headroom'}
    old=q.decode(raw);pixels=np.asarray(old)
    if np.unique(pixels.view(np.uint32)).size<=256:return raw,{'skip':'palette'}
    if np.array_equal(pixels[:,:,0],pixels[:,:,1]) and np.array_equal(pixels[:,:,0],pixels[:,:,2]):return raw,{'skip':'grayscale'}
    # Preserve the low-tier silhouette interpolated to the new grid. Colour
    # comes directly from the original, including hidden RGB used by NoAlpha.
    alpha=old.getchannel('A').resize(size,Image.Resampling.BILINEAR)
    old_large=old.resize(size,Image.Resampling.BILINEAR);old_large.putalpha(alpha)
    hi=dict(info,physical=list(size))
    reference,_=q.reference_image(source,hi,old_large)
    seed=seed_gxt(reference,raw);high,_=q.encode_dxt(reference,seed)
    decoded=q.decode(high);a=np.asarray(decoded);ref=np.asarray(reference)
    delta=a[:,:,:3].astype(np.float32)-ref[:,:,:3]
    old_delta=np.asarray(old_large)[:,:,:3].astype(np.float32)-ref[:,:,:3]
    weight=(ref[:,:,3].astype(np.float32)/255)**2
    before=float((old_delta**2).sum());after=float((delta**2).sum())
    vb=float((old_delta**2*weight[:,:,None]).sum());va=float((delta**2*weight[:,:,None]).sum())
    alpha_delta=np.abs(a[:,:,3].astype(np.int16)-ref[:,:,3])
    if not after<before or va>vb:return raw,{'skip':'no-reference-improvement'}
    if float(alpha_delta.mean())>2.0 or int(alpha_delta.max())>36:return raw,{'skip':'alpha-error'}
    # Low data is exact; high is a strictly bounded sibling, never a replacement
    # for the CPU-grade/raw/strip source or its cache identity.
    result=raw+struct.pack('<4sIII',b'KQHD',1,len(high),0)+high
    chosen,end=native_display(result);assert chosen==high and end==len(result)
    return result,dict(logical=info['logical'],low_physical=info['physical'],physical=list(size),
        codec=9,strips=1,format=info['format'],gpu_payload_bytes=info['gpu_payload_bytes'],
        cpu_fallback_sha256=hashlib.sha256(raw).hexdigest(),rgb_sse_before=before,rgb_sse_after=after,
        visible_sse_before=vb,visible_sse_after=va,alpha_resample_mae=float(alpha_delta.mean()),
        alpha_resample_max=int(alpha_delta.max()),cpu_fallback_exact=True)

original_process=q.process_entry
def process(job):
    raw=q.unpack(job[2])
    if raw[:4]!=b'KIMG':return job[2],[],{'non-single-image':1}
    info=image_info(raw)
    if info['codec']!=9:return job[2],[],{'non-dxt':1}
    if target_size(info)==tuple(info['physical']):return job[2],[],{'no-storage-headroom':1}
    old=np.asarray(q.decode(raw))
    if np.unique(old.view(np.uint32)).size<=256:return job[2],[],{'palette':1}
    if np.array_equal(old[:,:,0],old[:,:,1]) and np.array_equal(old[:,:,0],old[:,:,2]):return job[2],[],{'grayscale':1}
    return original_process(job)
q.improve_image=improve;q.process_entry=process

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for name in ('assets','romfs','output'):p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--archives',default='w_allpac,w_allpaccg');p.add_argument('--jobs',type=int,default=4)
    a=p.parse_args();a.indices=None
    for ar in a.archives.split(','):
        if ar not in ('w_allpac','w_allpaccg'):raise ValueError('unsupported archive')
        q.rebuild(a,ar)
        path=a.output/(ar+'.json');r=json.loads(path.read_text(encoding='utf-8'));r['policy']='same-storage-display-tier-v1'
        path.write_text(json.dumps(r,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
