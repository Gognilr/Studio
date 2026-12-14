"""Verify handoff consistency, illustrative model contract, and embedded skill distribution."""
from pathlib import Path
import hashlib, json, re, zipfile, copy
from jsonschema import Draft202012Validator
root=Path(__file__).resolve().parents[1]
def load(f):return (root/f).read_text(encoding='utf-8-sig')
def data(f):return json.loads(load(f))
tasks=data('tasks/index.json')
qa=set(re.findall(r'^\| (V\d\d) \|',load('spec/QA.md'),re.M))
assert len(qa)==24
seen=set()
covered=set()
for i,task in enumerate(tasks,1):
    k=task['id']
    assert k==f'ZK-{i:02}' and (i==1 or task['dependencies'])
    assert set(task['dependencies'])<=seen and k not in seen
    seen.add(k)
    card=load(task['path'])
    rows=[s for s in load('LIST.md').splitlines() if s.startswith('| ['+k+']')]
    assert len(rows)==1
    for label in [k,task['title'],task['primary'],task['backup'],*task['dependencies'],*task['qa']]:
        assert label in rows[0] and label in card,(k,label)
    covered.update(task['qa'])
assert len(seen)==30 and covered==qa
print('30 task definitions, dependency order, model pairs, 24 QA IDs PASS')
links=0
for f in root.rglob('*.md'):
    text=f.read_text(encoding='utf8')
    assert text.count(chr(96)*3)%2==0 and chr(0xfffd) not in text,f
    for dest in re.findall(r'\]\(([^)\n]+)\)',text):
        if dest.startswith(('https://','http://','#')):continue
        p=(f.parent/dest.split('#')[0]).resolve()
        assert p.is_relative_to(root) and p.is_file(),(f,dest)
        links+=1
print(links,'internal links PASS')
schema=data('examples/proposal.schema.json')
Draft202012Validator.check_schema(schema)
validator=Draft202012Validator(schema)
source=data('examples/source.json')
blocks={(p['page'],b['id']):b['text'] for p in source['pages'] for b in p['blocks']}
def valid(p):
    if list(validator.iter_errors(p)):return False
    cores={k['key']:k['page'] for k in p['core_items']}
    if any(k['quote'] not in blocks.get((k['page'],k['source_id']),'') for k in p['core_items']):return False
    if {k for u in p['units'] for k in u['core_keys']}!=set(cores):return False
    if any(cores[k]!=u['page'] for u in p['units'] for k in u['core_keys']):return False
    if any(u.get('mark',{}).get('anchor','') not in u['narration'] for u in p['units']):return False
    q,a=p['units'][1:]
    return q['kind']=='question' and a['kind']=='answer' and q.get('pair')==a.get('pair') and not q['card'].get('answer') and all(q['card'][k]==a['card'][k] for k in ('question','options'))
example=data('examples/lesson.json')
assert valid(example)
for case in (lambda o:o.update(tool='dummy'),lambda o:o['units'][1]['card'].update(answer='B'),lambda o:o['units'][2]['card']['options'].reverse(),lambda o:o['core_items'][0].update(quote='虚构原句'),lambda o:o['units'][0].update(core_keys=['k2']),lambda o:o['units'][0]['mark'].update(anchor='不存在')):
    wrong=copy.deepcopy(example);case(wrong);assert not valid(wrong)
print('JSON Schema, source mapping, 6 rejected examples PASS')
p=root/'skills-v1.1.zip'
assert hashlib.sha256(p.read_bytes()).hexdigest().upper() in load('spec/SKILLS.md')
with zipfile.ZipFile(p) as z:
    assert not z.testzip() and len(z.namelist())==200
    assert z.read('training-video-producer/scripts/receipt_guard.py')==z.read('training-voice-producer/scripts/receipt_guard.py')
    assert z.read('training-video-producer/references/course-schema.md')==(root/'spec/course-schema.md').read_bytes()
    assert {f.split('/')[0] for f in z.namelist()}=={'training-video-producer','training-voice-producer'}
    assert all(Path(f).suffix.lower() in ('.py','.md','.ps1','.json','.txt','.yaml') for f in z.namelist())
print('Embedded 200-file skill archive, schema, receipt guard and SHA-256 PASS')
for f in ['ui-result.txt','flow-result.txt','skills-result.txt']:
    assert load('checks/'+f).strip().endswith('exit 0'),f
print('Evidence exit codes PASS')
