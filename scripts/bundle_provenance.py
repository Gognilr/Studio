"""Reconcile a frozen installed tree with externally maintained, reviewed evidence.
CLI uses only repository policy; no candidate-provided flag can grant permission.
"""
import argparse
import hashlib
import json
import re
import sys
from pathlib import Path
from verify_runtime import BASE, ROOT, load_records, inspect_tree, simple, reject_links

REQUIRED={
    'code':{'license','copyright','notice','code'},
    'weight':{'license','copyright','notice','weight','model_card'},
    'conversion':{'license','copyright','notice','source_weight','converted_weight','recipe','model_card'},
    'dictionary':{'license','copyright','notice','archive','expanded_member','dictionary'},
    'codec':{'license','copyright','notice','binary','corresponding_source','build_recipe','x264','x265'},
    'data':{'license','copyright','notice','data'},
}


def gaps(component,target,evidence_root):
    reasons=[]
    if target not in ('internal','customer'): raise ValueError('unknown target')
    if target not in component['targets']:
        reasons.append('not approved for channel')
    missing=REQUIRED[component['kind']]-component['proof'].keys()
    reasons.extend('missing '+k for k in sorted(missing))
    for role,r in sorted(component['proof'].items()):
        rel=r['path']; simple(rel); file=evidence_root/rel
        try:
            reject_links(file)
            if not file.is_file() or file.stat().st_size!=r['bytes']: raise ValueError('size')
            with file.open('rb') as stream:
                if hashlib.file_digest(stream,'sha256').hexdigest()!=r['sha256']:raise ValueError('digest')
        except (OSError,ValueError):
            reasons.append(f'{role}: unavailable or changed: {rel}')
    if not missing:
        for a,b in [('source_weight','converted_weight'),('dictionary','archive'),('expanded_member','archive'),
                    ('binary','corresponding_source')]:
            if a in component['proof'] and b in component['proof']:
                if component['proof'][a]['sha256']==component['proof'][b]['sha256']:
                    reasons.append(f'{a} cannot substitute for {b}')
    return reasons


def artifact_findings(root,install_rows,components,target,voice_projection):
    """Inspect an extracted artifact against release-owner records outside it.
    Call only on a staging tree with synthetic or specifically approved assets.
    Reject unlisted files by name before opening their content.
    """
    findings=[]
    allowed={row['path']:row for row in voice_projection['voices']}
    for row in install_rows:
        name=row['file']
        if name.startswith('resources/voices/') and (
                name not in allowed or allowed[name]['sha256']!=row['sha256']):
            findings.append((target,name,'voice not approved; remove audio, text and defaults'))
    # If a reference got disallowed, do not read even one byte of it.
    if findings:return findings
    for tag,name in inspect_tree(root,install_rows):
        findings.append((target,name,tag+'; restore reviewed artifact or request evidence'))
    for component in components:
        for msg in gaps(component,target,root):
            findings.append((target,component['id'],msg+'; '+component['next']))
    return findings


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--target',choices=('internal','customer'),required=True)
    p.add_argument('--install-root',default=BASE,type=Path)
    p.add_argument('--scope',choices=('models','all'),default='all')
    p.add_argument('--physical',action='store_true')
    a=p.parse_args()
    if not a.install_root.is_absolute():p.error('absolute install root required')
    policy=json.loads((BASE/'resources/licenses/component-provenance.json').read_text(encoding='utf-8'))
    rows=load_records(a.install_root/'resources/runtime-manifest')
    paths={r['file'] for r in rows}
    owners={}
    blocked=0;count=0
    for entry in policy['components']:
        if a.scope=='models' and entry['kind'] not in {'weight','conversion','dictionary'}:continue
        count+=1
        parts=sorted(n for n in paths if any(re.search(regex,n) for regex in entry['matches']))
        for n in parts:owners.setdefault(n,[]).append(entry['id'])
        errors=gaps(entry,a.target,a.install_root)
        if not parts:errors.append('no manifest entry')
        if errors:
            blocked+=1
            print(a.target,entry['id'],len(parts),'blocked:', '; '.join(errors),'; next:',entry['next'])
    diff=inspect_tree(a.install_root/ROOT,rows) if a.physical else []
    unclassified=paths-owners.keys()
    print(f'components={count} covered={len(owners)} other_or_unclassified={len(unclassified)} blocked={blocked} physical_differences={len(diff)}')
    for tag,n in diff[:12]:print(a.target,tag,n)
    if a.scope=='all' and unclassified:print('unclassified files require per-file review; no artifact qualified')
    return int(bool(blocked or diff or (a.scope=='all' and unclassified)))


if __name__=='__main__':
    try:sys.exit(main())
    except (OSError,ValueError,TypeError,KeyError) as exc:
        print('verification refused:',exc,file=sys.stderr)
        sys.exit(1)
