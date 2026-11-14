"""Verify native display tiers with the production GXT decoder and stage PNGs.

The base KIMG remains exact. The sibling is validated independently, including
same backing/codec/GPU payload and bounded alpha-resample error. Existing user's
PNG edits are detected before exporting. Apply is a separate journalled step.
"""
import argparse,concurrent.futures,ctypes,hashlib,json,shutil,time
from pathlib import Path
import numpy as np
from PIL import Image
from restore_tsukihime_quality import rows,read_at,unpack,sha_file
from vita_image_metadata import image_info,native_display

def save(p,data):
    p.parent.mkdir(parents=True,exist_ok=True)
    p.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')

def main(a):
    lib=ctypes.CDLL(str(a.decoder.resolve()));decode=lib.export_gxt_rgba
    decode.argtypes=[ctypes.c_void_p,ctypes.c_size_t,ctypes.c_void_p,ctypes.c_size_t];decode.restype=ctypes.c_int32
    def pixels(raw):
        info=image_info(raw);w,h=info['physical'];payload=raw[32:info['envelope_bytes']]
        src=ctypes.create_string_buffer(payload);dst=ctypes.create_string_buffer(w*h*4)
        if decode(src,len(payload),dst,len(dst))!=w*h*4:raise ValueError('production decode')
        return np.frombuffer(dst.raw,np.uint8).reshape(h,w,4)
    a.output.mkdir(parents=True,exist_ok=True);reports=[]
    for ar in a.archives.split(','):
        begun=time.monotonic();candidate=json.loads((a.candidate/(ar+'.json')).read_text(encoding='utf-8'))
        for name,h in candidate['before_files'].items():
            if sha_file(a.assets/name)!=h:raise ValueError('baseline identity '+name)
        for name,r in candidate['after_files'].items():
            if sha_file(a.candidate/name)!=r['sha256']:raise ValueError('candidate identity '+name)
        before,tail=rows(a.assets,ar);after,ntail=rows(a.candidate,ar)
        if len(before)!=len(after) or tail!=ntail:raise ValueError('table identity')
        meta=json.loads((a.editable/ar/'manifest.json').read_text(encoding='utf-8'))
        records={r['index']:r for r in meta['records'] if not r.get('member')};changed=[];scale=[]
        def verify_entry(job):
                i,old,new=job
                low=image_info(old);end=low['envelope_bytes']
                if new[:end]!=old[:end]:raise ValueError('CPU source changed')
                high,total=native_display(new);hi=image_info(high)
                if total<=end:raise ValueError('missing tier')
                if hi['gpu_payload_bytes']!=low['gpu_payload_bytes']:raise ValueError('GPU growth')
                op=pixels(old);npix=pixels(high)
                alpha=np.asarray(Image.fromarray(op[:,:,3]).resize(tuple(hi['physical']),Image.Resampling.BILINEAR))
                delta=np.abs(npix[:,:,3].astype(np.int16)-alpha)
                if float(delta.mean())>2 or int(delta.max())>36:raise ValueError('alpha error')
                r=records[i]
                if sha_file(a.editable/r['path'])!=r['sha256']:raise ValueError('user PNG edit')
                p=a.output/'editable'/r['path'];p.parent.mkdir(parents=True,exist_ok=True)
                im=Image.fromarray(npix)
                if im.getchannel('A').getextrema()==(255,255):im=im.convert('RGB')
                im.save(p,format='PNG',compress_level=6)
                with Image.open(p) as check:
                    if not np.array_equal(np.asarray(check.convert('RGBA')),npix):raise ValueError('PNG roundtrip')
                r.update(physical=hi['physical'],bytes=p.stat().st_size,sha256=sha_file(p),
                    rgba_sha256=hashlib.sha256(npix.tobytes()).hexdigest(),source_kimg_sha256=hashlib.sha256(high).hexdigest(),
                    method='same-storage-native-display-tier',cpu_fallback_physical=low['physical'],
                    cpu_fallback_sha256=hashlib.sha256(old[:end]).hexdigest())
                ratio=min(a/b for a,b in zip(hi['physical'],low['physical']))
                return dict(index=i,name=r['name'],low_physical=low['physical'],physical=hi['physical'],scale=ratio,gpu_payload_bytes=hi['gpu_payload_bytes'])
        # Fixed batches bound queued encoded/pixel memory. Production decoder
        # calls and PNG writes are independent; archive I/O stays sequential.
        with (a.assets/(ar+'.mrg')).open('rb') as src,(a.candidate/(ar+'.mrg')).open('rb') as dst,concurrent.futures.ThreadPoolExecutor(max_workers=a.jobs) as pool:
            batch=[];reported=0
            def finish_batch():
                nonlocal reported
                for result in pool.map(verify_entry,batch):
                    changed.append(result);scale.append(result['scale'])
                batch.clear()
                if len(changed)//500>reported:
                    reported=len(changed)//500
                    print(ar,'verified',len(changed),'seconds',round(time.monotonic()-begun,1),flush=True)
            for i,(x,y) in enumerate(zip(before,after)):
                old=unpack(read_at(src,x));new=unpack(read_at(dst,y))
                if old==new:continue
                batch.append((i,old,new))
                if len(batch)>=a.jobs*2:finish_batch()
            if batch:finish_batch()
        meta['bytes']=sum(r['bytes'] for r in meta['records']);save(a.output/'editable'/ar/'manifest.json',meta)
        for ext in ('mrg','hed'):shutil.copy2(a.candidate/(ar+'.'+ext),a.output/(ar+'.'+ext))
        result=dict(archive=ar,entries=len(before),counts=dict(changed_images=len(changed)),guards={},accepted=changed,
            files=candidate['after_files'],scale_min=min(scale,default=1),scale_mean=float(np.mean(scale)) if scale else 1,
            scale_max=max(scale,default=1),cpu_fallback_exact=True,gpu_payload_identical=True,
            production_decoder_sha256=sha_file(a.decoder),elapsed_seconds=time.monotonic()-begun)
        save(a.output/(ar+'-verified.json'),result);reports.append(result);print(ar,'PASS',len(changed),flush=True)
    save(a.output/'verification.json',dict(status='PASS-host-pixels-budgets',policy='same-storage-display-tier-v1',hardware_verified=False,archives=reports))

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for name in ('assets','candidate','editable','decoder','output'):p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--archives',default='w_allpac,w_allpaccg')
    p.add_argument('--jobs',type=int,choices=range(1,9),default=4)
    main(p.parse_args())
