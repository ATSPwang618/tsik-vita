#!/usr/bin/env python3
"""Apply verified same-size candidates with per-file backups and a journal.

All paths and identities are checked before writes. Does not touch engine source,
save data, media or UI; callers must regenerate profiles and build a matching VPK.
"""
import argparse,hashlib,json,shutil,os
from pathlib import Path

def digest(p):
    h=hashlib.sha256()
    with p.open('rb') as f:
        for b in iter(lambda:f.read(4*1024*1024),b''):h.update(b)
    return h.hexdigest()

def write_json(p,data):
    p.parent.mkdir(parents=True,exist_ok=True)
    p.write_text(json.dumps(data,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')

def prepare(a):
    verified=json.loads((a.verified/'verification.json').read_text(encoding='utf-8'))
    if verified['status']!='PASS-host-pixels-budgets':raise ValueError('not verified')
    tier=verified.get('policy')=='same-storage-display-tier-v1'
    section='display_tier' if tier else 'same_size_quality'
    original=json.loads(a.before.read_bytes());manifest=json.loads((a.assets/'vita-540p-assets.json').read_bytes())
    if manifest!=original:raise ValueError('running manifest changed since baseline')
    staged=a.verified/'publish';staged.mkdir(exist_ok=True)
    updates=[]
    def add(src,dest,group):
        dest=dest.resolve();boundary=(a.assets if group=='runtime' else a.editable).resolve()
        dest.relative_to(boundary);src=src.resolve();src.relative_to(a.verified.resolve())
        updates.append(dict(source=str(src),destination=str(dest),before_sha256=digest(dest),after_sha256=digest(src),group=group))
    for report in verified['archives']:
        ar=report['archive']
        for name,identity in report['files'].items():
            old=next(x for x in manifest['files'] if x['path']==name)
            if digest(a.assets/name)!=old['sha256'] or digest(a.verified/name)!=identity['sha256']:raise ValueError(name)
            old.update(identity);add(a.verified/name,a.assets/name,'runtime')
        row=next(x for x in manifest['archives'] if x['name']==ar)
        row['bytes']=(a.verified/f'{ar}.mrg').stat().st_size
        manifest.setdefault(section,{})[ar]=dict(changed_images=report['counts'].get('changed_images',0),guards=report['guards'],verification_sha256=digest(a.verified/f'{ar}-verified.json'))
        oldmeta=json.loads((a.editable/ar/'manifest.json').read_text(encoding='utf-8'))
        newmeta=json.loads((a.verified/'editable'/ar/'manifest.json').read_text(encoding='utf-8'))
        oldmap={x['path']:x for x in oldmeta['records']}
        if set(oldmap)!={x['path'] for x in newmeta['records']}:raise ValueError('editable paths changed')
        for r in newmeta['records']:
            if oldmap[r['path']]['sha256']!=r['sha256']:
                if digest(a.editable/r['path'])!=oldmap[r['path']]['sha256']:raise ValueError('manual edit detected')
                if digest(a.verified/'editable'/r['path'])!=r['sha256']:raise ValueError('staged PNG identity')
                add(a.verified/'editable'/r['path'],a.editable/r['path'],'editable')
        add(a.verified/'editable'/ar/'manifest.json',a.editable/ar/'manifest.json','editable')
    manifest['statistics']['bytes']=sum(r['bytes'] for r in manifest['files'])
    manifest[section+'_summary']=dict(policy='same-storage-display-tier-v1' if tier else 'original-source-same-size-alpha-v1',date='2026-11-14',
        source_build_id='d10d239aade1d526',source_manifest_sha256=digest(a.before),
        changed_images=sum(r['counts'].get('changed_images',0) for r in verified['archives']),
        logical_dimensions_preserved=True,physical_dimensions_preserved=not tier,codec_and_gpu_payload_bytes_preserved=True,
        alpha_exact=not tier,cpu_fallback_exact=tier,low_colour_grayscale_preserved=True,hardware_verified=False)
    path=staged/'vita-540p-assets.json';write_json(path,manifest);newhash=digest(path)
    top=json.loads((a.editable/'manifest.json').read_text(encoding='utf-8'))
    top['source_manifest_sha256']=newhash
    top['display_tier' if tier else 'quality_reconstruction']=manifest[section+'_summary']
    for r in top['archives']:
        file=a.verified/'editable'/r['name']/'manifest.json'
        if file.exists():
            ar=json.loads(file.read_text(encoding='utf-8'));r['bytes']=ar['bytes']
    top['bytes']=sum(r['bytes'] for r in top['archives'])+sum(r['bytes'] for r in top.get('loose_files',[]))+sum(r['bytes'] for r in top.get('font_sheets',[]))
    if 'bntx_cache_identity' in top:
        top['original_export_bntx_cache_identity']=top.pop('bntx_cache_identity')
    top['quality_verification_sha256']=digest(a.verified/'verification.json')
    write_json(staged/'image-manifest.json',top)
    add(staged/'image-manifest.json',a.editable/'manifest.json','editable')
    # Commit the runtime marker last, after every archive and editable PNG.
    add(path,a.assets/'vita-540p-assets.json','runtime')
    journal=dict(status='prepared',updates=updates,completed=[],new_manifest_sha256=newhash,
                 assets=str(a.assets.resolve()),editable=str(a.editable.resolve()),backup=str(a.backup.resolve()))
    write_json(a.journal,journal)
    return journal

def main(a):
    journal=json.loads(a.journal.read_text(encoding='utf-8')) if a.journal.exists() else prepare(a)
    if not a.apply:print(json.dumps({'status':journal['status'],'files':len(journal['updates']),'manifest':journal['new_manifest_sha256']}));return
    if journal['backup']!=str(a.backup.resolve()):raise ValueError('journal backup mismatch')
    # Preflight full set before any mutation; resume only known before/after states.
    for item in journal['updates']:
        if digest(Path(item['source']))!=item['after_sha256']:raise ValueError('candidate changed')
        current=digest(Path(item['destination']))
        if current not in (item['before_sha256'],item['after_sha256']):raise ValueError('destination changed')
    for i,item in enumerate(journal['updates']):
        dest=Path(item['destination']);root=Path(journal['assets' if item['group']=='runtime' else 'editable'])
        rel=dest.relative_to(root);backup=a.backup/item['group']/rel;backup.parent.mkdir(parents=True,exist_ok=True)
        if not backup.exists():
            if digest(dest)!=item['before_sha256']:raise ValueError('missing backup after update')
            shutil.copy2(dest,backup)
        if digest(backup)!=item['before_sha256']:raise ValueError('backup identity')
        if digest(dest)!=item['after_sha256']:
            temp=dest.with_name(dest.name+'.quality-new');shutil.copyfile(item['source'],temp)
            if digest(temp)!=item['after_sha256']:raise ValueError('copy identity')
            os.replace(temp,dest)
        journal['completed'].append(i) if i not in journal['completed'] else None
        if i%200==0:write_json(a.journal,journal);print(f'applied {i}/{len(journal["updates"])}',flush=True)
    journal['status']='complete';write_json(a.journal,journal);print('apply complete',len(journal['updates']),flush=True)

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    for name in ('assets','editable','verified','before','backup','journal'):p.add_argument('--'+name,type=Path,required=True)
    p.add_argument('--apply',action='store_true');main(p.parse_args())
