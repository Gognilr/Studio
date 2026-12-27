"""Private Windows Job fixture only; no models. Wait for the actor's real gate."""
import hashlib,json,os,subprocess,sys,time
from pathlib import Path
root=Path(__file__).resolve().parents[1]
mode=(root/'SYNTHETIC_FIXTURE_ONLY').read_text()
assert sys.stdin.buffer.readline(32)==b'START-FORMAL-V1\n'
work=Path(sys.argv[sys.argv.index('--out')+1])
speaker=sys.argv[sys.argv.index('--speaker-id')+1]
meta=json.loads((work/'recordings.json').read_text())['recordings'][0]
ref=(work/'reference.wav').read_bytes()
h=lambda b:hashlib.sha256(b).hexdigest()
loc=work/'speaker/references';loc.mkdir(parents=True)
(loc/'neutral.wav').write_bytes(ref)
sp=json.dumps({'status':'READY','voice_consent':True,'speaker_id':speaker,'references':{'neutral':{
'file':'references/neutral.wav','text_reviewed':True,'prompt_text':meta['text'],'source_sha256':h(ref),'sha256':h(ref)}}}).encode()
(work/'speaker/speaker.json').write_bytes(sp)
print(json.dumps({'v':1,'ready':dict(status='PASSED',device='cpu',models_local=True,modules_from_bundle=True,
network_socket_connections='blocked',downloads=0,root=str(root),base_prefix=str(root/'runtime/python')),
'enrolment':{'metadata_sha256':h(sp),'neutral_sha256':h(ref)}}),flush=True)
request=json.loads(sys.stdin.buffer.readline());job=request['job']
digest=h((work/job/'script.json').read_bytes())
subprocess.Popen([sys.executable,'-I','-B','-c',"import sys,time; from pathlib import Path; p=Path(sys.argv[1]); f=(p/'nested.lock').open('wb'); (p/'armed').write_text('1'); time.sleep(35)",str(root)],
                 stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
while not (root/'advance').exists():time.sleep(.03)
if mode=='bad_frame':print('bad json',flush=True)
else:print(json.dumps({'v':1,'kind':'formal_guard_checked','job':('different' if mode=='wrong_job' else job),
                       'script_sha256':('0'*64 if mode=='stale_script' else digest)}),flush=True)
time.sleep(35)
