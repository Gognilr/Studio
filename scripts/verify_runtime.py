"""Read-only verification with build-pinned inventories. Never stage or fetch a dependency."""
import argparse
import hashlib
import json
import os
import stat
import sys
import time
from pathlib import Path, PureWindowsPath

BASE = Path(__file__).resolve().parents[1]
ROOT = 'engines/TrainingVoiceOffline'
PINS = {'windows-cpu.json':'d516b2a6e2351c84a83f4927088185a6b82266bbff090da177dead1250b42b09',
        'skills.json':'663ec18a90a4993734bd94e45ed84ed4b822ba4f932c724159f381d7e812d758'}


def simple(rel):
    parts=rel.split('/')
    if (not rel or '\\' in rel or any(not x or x in {'.','..'} or x.endswith(('.',' ')) or
            any(ord(c)<32 or c in '<>:"|?*' for c in x) or PureWindowsPath(x).is_reserved() for x in parts)):
        raise ValueError('invalid inventory path: '+repr(rel))
    return rel.casefold()


def redirected(s):
    return stat.S_ISLNK(s.st_mode) or bool(getattr(s,'st_file_attributes',0)&0x400)


def reject_links(path):
    for parent in (path,*path.parents):
        if redirected(parent.lstat()):
            raise ValueError('redirected path: '+parent.name)


def load_records(manifest_dir):
    rows=[]
    for name,digest in PINS.items():
        p=manifest_dir/name
        reject_links(p)
        raw=p.read_bytes()
        if hashlib.sha256(raw).hexdigest()!=digest:
            raise ValueError('manifest does not match trusted build: '+name)
        d=json.loads(raw)
        if d['root']!=ROOT: raise ValueError('root mismatch')
        rows.extend(d['files'])
    return rows


def inspect_tree(root, rows):
    reject_links(root)
    expected={}
    for row in rows:
        key=simple(row['file'])
        if key in expected: raise ValueError('duplicate manifest alias: '+row['file'])
        expected[key]=row
    bad=[]
    visited=set()
    def scan(directory):
        for item in sorted(directory.iterdir()):
            rel=item.relative_to(root).as_posix()
            key=simple(rel)
            s=item.lstat()
            if redirected(s):
                bad.append(('redirected',rel))
            elif stat.S_ISDIR(s.st_mode):
                scan(item)
            elif not stat.S_ISREG(s.st_mode) or key not in expected:
                bad.append(('unlisted',rel))
            elif key in visited or rel!=expected[key]['file']:
                bad.append(('alias',rel))
            else:
                visited.add(key)
                row=expected[key]
                if s.st_size!=row['bytes']:
                    bad.append(('size',rel))
                else:
                    with item.open('rb') as f:
                        if hashlib.file_digest(f,'sha256').hexdigest()!=row['sha256']:
                            bad.append(('sha256',rel))
    scan(root)
    bad.extend(('missing',expected[k]['file']) for k in sorted(expected.keys()-visited))
    return bad


def main():
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--install-root',type=Path,default=BASE)
    p.add_argument('--target',choices=['internal','customer'],default='internal')
    p.add_argument('--all-differences',action='store_true')
    a=p.parse_args()
    if not a.install_root.is_absolute(): p.error('install root must be absolute')
    start=time.monotonic()
    rows=load_records(a.install_root/'resources/runtime-manifest')
    t=time.monotonic()
    bad=inspect_tree(a.install_root/ROOT,rows)
    for kind,path in bad if a.all_differences else bad[:16]:
        print(kind,path)
    print(f'{a.target}: {len(rows)} files, {len(bad)} differences, manifest_s={t-start:.3f}, verify_s={time.monotonic()-t:.3f}; integrity only')
    return int(bool(bad))


if __name__=='__main__':
    try: sys.exit(main())
    except (OSError,ValueError,KeyError,TypeError) as exc:
        print('runtime verification refused:',exc,file=sys.stderr)
        sys.exit(1)
