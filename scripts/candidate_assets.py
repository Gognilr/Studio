"""Offline channel projection. Untrusted labels, filenames and transcripts grant no rights."""
import argparse
import datetime
import hashlib
import json
import re
import sys
from pathlib import Path, PurePosixPath

POLICY = Path(__file__).resolve().parents[1] / 'resources/licenses/preset-rights.json'
CHANNELS = ('internal', 'customer')
RIGHTS = ('reference_copy', 'synthesis', 'history_view', 'commercial_output', 'redistribution')


def project(policy, target, day, required=()):
    if target not in CHANNELS or policy.get('schema') != 1:
        raise ValueError('unsupported target or policy version')
    assets = policy['assets']
    seen, paths, selected = set(), set(), []
    for asset in assets:
        key, raw = asset['id'], asset['path']
        path = PurePosixPath(raw)
        if (not re.fullmatch(r'[a-zA-Z0-9_.-]+', key) or key.casefold() in seen
                or path.as_posix() != raw or path.is_absolute() or '..' in path.parts
                or '\\' in raw or ':' in raw or raw.casefold() in paths):
            raise ValueError('duplicate or invalid asset identifier/path: ' + key)
        seen.add(key.casefold())
        paths.add(raw.casefold())
        rights = asset['permissions']
        if set(rights) != set(RIGHTS) or any(type(v) is not bool for v in rights.values()):
            raise ValueError('unrecognized permission: ' + key)
        if (not asset.get('contract') or type(asset.get('revocation_revision')) is not int
                or asset['revocation_revision'] < 1 or target not in asset['channels']
                or asset['revocation_state'] != 'active' or not rights['reference_copy']
                or not re.fullmatch('[0-9a-f]{64}', asset.get('sha256') or '')
                or not asset['valid_from'] or not asset['valid_until']
                or not datetime.date.fromisoformat(asset['valid_from']) <= day <= datetime.date.fromisoformat(asset['valid_until'])
                or (target == 'customer' and not rights['redistribution'])):
            continue
        if not (rights['history_view'] or rights['synthesis']):
            continue
        selected.append(dict(id=key,path=raw,sha256=asset['sha256'],capabilities={
            k: rights[k] and (k!='commercial_output' or rights['synthesis'])
            for k in ('history_view','synthesis','commercial_output')}))
    if set(required) - {r['id'] for r in selected}:
        raise ValueError('required asset not approved: '+', '.join(sorted(set(required)-{r['id'] for r in selected})))
    selected.sort(key=lambda row: row['id'])
    return dict(schema=1,target=target,default_voice=None,voices=selected,offline_lesson_preparation=True)


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('action',choices=['generate','verify'])
    p.add_argument('--target',choices=CHANNELS,required=True)
    p.add_argument('--required',action='append',default=[])
    p.add_argument('--manifest',type=Path,required=True)
    args=p.parse_args()
    current=project(json.loads(POLICY.read_text(encoding='utf-8')),args.target,datetime.datetime.now(datetime.timezone.utc).date(),args.required)
    out=json.dumps(current,ensure_ascii=False,sort_keys=True,separators=(',',':')).encode()+b'\n'
    if args.action=='generate':
        args.manifest.write_bytes(out)
    elif args.manifest.read_bytes()!=out:
        raise ValueError('projection mismatch; do not use stale or modified manifest')
    print(args.target,'voices='+str(len(current['voices'])),'sha256='+hashlib.sha256(out).hexdigest())


if __name__=='__main__':
    try: main()
    except (ValueError,KeyError,OSError,TypeError) as exc:
        print(str(exc),file=sys.stderr)
        sys.exit(1)
