import hashlib, json, shutil,sys
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
base=Path(__file__).resolve().parents[1]
dst=base/'engines/TrainingVoiceOffline'
src=base.parent/'TrainingVoiceOffline_Windows_CPU_v1.0/TrainingVoiceOffline'
out=base/'resources/runtime-manifest/windows-cpu.json'
def digest(f):
 with f.open('rb') as fp:return hashlib.file_digest(fp,'sha256').hexdigest()
if '--stage' in sys.argv:
 rows=[x for x in json.loads((src/'package_manifest.json').read_text(encoding='utf-8-sig'))['files'] if x['file'].startswith(('runtime/','app/','licenses/')) or x['file'] in ('check.cmd','launch.cmd','第三方组件与来源.md','给WorkBuddy的操作说明.md','开始使用.txt')]
else:
 rows=json.loads(out.read_text(encoding='utf8'))['files']
 rows+=json.loads((out.parent/'skills.json').read_text(encoding='utf8'))['files']
def check(x):
 n=x['file'];f=dst/n
 if '..' in Path(n).parts or not f.is_relative_to(dst) or f.is_symlink():raise ValueError(n)
 if '--stage' in sys.argv and not f.exists():
  f.parent.mkdir(parents=True,exist_ok=True)
  if not f.parent.resolve().is_relative_to(dst):raise ValueError(str(f.parent.resolve()))
  shutil.copyfile(src/n,f)
 if not f.is_file() or f.stat().st_size!=x['bytes'] or digest(f)!=x['sha256']:return n
with ThreadPoolExecutor(8) as pool:bad=list(filter(None,pool.map(check,rows)))
print(len(rows),sum(x['bytes'] for x in rows),'mismatch',len(bad),bad[:12])
if bad:sys.exit(1)
if '--stage' in sys.argv:out.write_text(json.dumps(dict(root='engines/TrainingVoiceOffline',files=rows),ensure_ascii=False,indent=1),encoding='utf8')
