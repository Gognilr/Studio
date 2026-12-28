"""Exercise the real pipe parser with fake model/guard only; never an ASR acceptance."""
import json,subprocess,sys,tempfile,unittest
from pathlib import Path
ROOT=Path(__file__).resolve().parents[2]
CLI=ROOT/'engines/TrainingVoiceOffline/app/cli.py'
RUNNER=r"""
import importlib.util,sys,hashlib
from pathlib import Path
spec=importlib.util.spec_from_file_location('native_cli',sys.argv[1])
c=importlib.util.module_from_spec(spec);spec.loader.exec_module(c)
c.ROOT=Path(sys.argv[2])
c.selftest=lambda *,audition:{'audition':audition}
c.enrol=lambda *a,**kw:{'real':False}
def gen(speaker,script,output,**kwargs):
 assert list(kwargs)==['formal_models']
 kwargs['formal_models']['n']=kwargs['formal_models'].get('n',0)+1
 output.mkdir();(output/'n').write_text(str(kwargs['formal_models']['n']))
c.generate=gen
c.preview_worker(c.ROOT,'fictional',formal=True)
"""
class Pipe(unittest.TestCase):
 def run_frame(self,frames,guarderr=False):
  with tempfile.TemporaryDirectory() as t:
   r=Path(t);p=r/'skill/training-voice-producer/scripts/receipt_guard.py';p.parent.mkdir(parents=True)
   p.write_text("def audio_check(out,sp,sc):\n "+("raise ValueError('test failure')" if guarderr else "assert (out/'n').is_file()"))
   for key in ('unit-abcdef','unit-abcdef2'):
    d=r/key;d.mkdir();(d/'script.json').write_text('{}')
   cp=subprocess.run([sys.executable,'-B','-c',RUNNER,str(CLI),t],input=frames.encode("utf8"),capture_output=True,timeout=10)
   return cp.returncode,[json.loads(x) for x in cp.stdout.decode("utf8").splitlines()],[(f.parent.parent.name,f.read_text()) for f in sorted(r.glob('unit-*/session/n'))]
 def test_reuses_process_runs_two_gates(self):
  rc,rows,counts=self.run_frame('START-FORMAL-V1\n'+''.join(json.dumps({'v':1,'job':k})+'\n' for k in ('unit-abcdef','unit-abcdef2')))
  self.assertEqual(rc,0);self.assertIs(rows[0]['ready']['audition'],False)
  self.assertEqual([x['kind'] for x in rows[1:]],['formal_guard_checked']*2)
  self.assertEqual([v for k,v in counts],['1','2'])
  self.assertEqual(rows[1]['script_sha256'],'44136fa355b3678a1146ad16f7e8649e94fb4fc21fe77e8310c060f61caaff8a')
 def test_audition_handshake_cannot_enter_formal(self):
  rc,rows,files=self.run_frame('START-AUDITION-V1\n');self.assertNotEqual(rc,0);self.assertEqual(rows+files,[])
 def test_unknown_job_or_bad_frame_has_no_receipt(self):
  for frame in ('{"v":1,"job":"../untrusted"}\n','{"v":1,"job":"unit-missing"}\n','x'*180,'not-json\n'):
   with self.subTest(frame=frame): 
    rc,rows,files=self.run_frame('START-FORMAL-V1\n'+frame);self.assertNotEqual(rc,0);self.assertEqual(len(rows),1);self.assertFalse(files)
 def test_guard_refusal_never_emits_checked_frame(self):
  rc,rows,_=self.run_frame('START-FORMAL-V1\n{"v":1,"job":"unit-abcdef"}\n',True)
  self.assertNotEqual(rc,0);self.assertEqual(len(rows),1);self.assertNotIn('kind',rows[0])
if __name__=='__main__':unittest.main()
