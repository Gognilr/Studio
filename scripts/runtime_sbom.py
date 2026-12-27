"""Inventory from release manifests and only VERIFIED dist-info metadata (no model/voice payload reads)."""
import argparse,csv,email,hashlib,io,json,posixpath,re
from pathlib import Path
from verify_runtime import BASE,ROOT,load_records,reject_links

def inventory(manifest_dir,engine):
    rows=load_records(manifest_dir)
    known={r['file']:r for r in rows}
    ownership={}
    dists={}
    gaps=[]
    def matched_text(name):
        p=engine/name;reject_links(p);r=known[name]
        raw=p.read_bytes()
        if len(raw)!=r['bytes'] or hashlib.sha256(raw).hexdigest()!=r['sha256']:raise ValueError('metadata mismatch: '+name)
        return raw.decode('utf-8-sig')
    for name in sorted(known):
        if not name.endswith('.dist-info/METADATA'):continue
        distdir=name.rsplit('/',1)[0]
        try:
            msg=email.message_from_string(matched_text(name))
            ident=distdir
            dists[ident]={'name':msg['Name'],'version':msg['Version'],'requires':msg.get_all('Requires-Dist',[]),
                       'license_expression':msg['License-Expression'],'status':'not approved for distribution'}
            records=distdir+'/RECORD'
            if records not in known:raise ValueError('RECORD not in release manifest')
            base=distdir.rsplit('/',1)[0]
            for fields in csv.reader(io.StringIO(matched_text(records))):
                path=posixpath.normpath(posixpath.join(base,fields[0]))
                if path in known:ownership.setdefault(path,set()).add(ident)
        except (OSError,ValueError,UnicodeError,IndexError) as e:
            gaps.append([distdir,type(e).__name__])
    policy=json.loads((BASE/'resources/licenses/component-provenance.json').read_text(encoding='utf-8'))
    regexes=[(c['id'],re.compile('|'.join(c['matches']))) for c in policy['components']]
    result=[]
    for r in sorted(rows,key=lambda x:x['file']):
        k=r['file'];components=[ident for ident,regex in regexes if regex.search(k)]
        result.append([k,r['bytes'],r['sha256'],','.join(components),','.join(sorted(ownership.get(k,()))),
                      'not_approved','not_approved'])
    return result,dists,gaps

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__)
    p.add_argument('--engine-root',required=True,type=Path)
    p.add_argument('--output',required=True,type=Path)
    a=p.parse_args()
    rows,dists,gaps=inventory(BASE/'resources/runtime-manifest',a.engine_root)
    a.output.mkdir(parents=True,exist_ok=True)
    with (a.output/'assets.csv').open('w',encoding='utf-8',newline='') as f:
        w=csv.writer(f);w.writerow(['file','bytes','sha256','source_component','wheel_record','internal_distribution','customer_distribution']);w.writerows(rows)
    (a.output/'distributions.json').write_text(json.dumps({'distributions':dists,'unavailable':gaps},ensure_ascii=False,indent=2),encoding='utf-8')
    print('manifest_assets',len(rows),'distributions',len(dists),'metadata_gaps',len(gaps),'wheel_attributed',sum(bool(r[4]) for r in rows),'unclassified',sum(not(r[3] or r[4]) for r in rows))
