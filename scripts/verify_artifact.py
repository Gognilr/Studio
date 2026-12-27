"""Offline reverse audit of an extracted installation, never execution or release."""
import argparse,datetime,hashlib,json,sys
from pathlib import Path
from bundle_provenance import artifact_findings
from candidate_assets import project,POLICY
from verify_runtime import BASE,simple,reject_links

CATALOG=BASE/'resources/licenses/artifact-trust.json'

def verify(root,target,descriptor,trust,rights,day):
    ref=trust['targets'].get(target)
    if not ref or not ref.get('signing_receipt'):
        raise ValueError(f'{target}: no signed product record; 成品复核待 R06')
    if hashlib.sha256(descriptor).hexdigest()!=ref['sha256']:
        raise ValueError(f'{target}: unrecognized descriptor')
    d=json.loads(descriptor)
    if d['schema']!=1 or target!=d['target'] or not d['files'] or not d['components']:
        raise ValueError('incomplete or wrong-channel descriptor')
    ids={c['id'] for c in d['components']}
    if len(ids)!=len(d['components']):raise ValueError('duplicate component ID')
    for row in d['files']:
        if row['owner'] not in ids:raise ValueError('unclassified file: '+row['file'])
    if not root.is_absolute():raise ValueError('absolute candidate root required')
    return artifact_findings(root,d['files'],d['components'],target,project(rights,target,day))

def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--target',choices=['internal','customer'],required=True)
    p.add_argument('--install-root',required=True,type=Path)
    a=p.parse_args()
    trust=json.loads(CATALOG.read_text(encoding='utf-8'))
    ref=trust['targets'].get(a.target)
    if not ref:raise ValueError(f'{a.target}: 成品复核待 R06；请提供责任人已复核的签名成品清单。')
    simple(ref['descriptor'])
    record=CATALOG.parent/ref['descriptor'];reject_links(record)
    issues=verify(a.install_root,a.target,record.read_bytes(),trust,json.loads(POLICY.read_text(encoding='utf-8')),datetime.datetime.now(datetime.timezone.utc).date())
    for row in issues:print(*row)
    return int(bool(issues))

if __name__=='__main__':
    try:sys.exit(main())
    except (ValueError,KeyError,TypeError,OSError) as exc:
        print('artifact refused:',exc,file=sys.stderr);sys.exit(1)
