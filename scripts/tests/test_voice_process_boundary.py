"""Subprocess boundary regression, models replaced by tiny synthetic marker writers."""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

CLI = Path(__file__).resolve().parents[2] / 'engines/TrainingVoiceOffline/app/cli.py'
STUB = r"""
import json,os,sys,socket
from pathlib import Path
def read(p):return json.loads(Path(p).read_bytes())
def save(p,v):Path(p).write_text(json.dumps(v),encoding='utf8')
def sha(p):raise AssertionError('not a model test')
def run(*a):raise AssertionError('not a media test')
def voice(root,ids=None,*,preview_models=None,formal_models=None):
    r=Path(root)
    assert sys.flags.isolated and sys.dont_write_bytecode
    assert os.environ.get('HF_HUB_OFFLINE')=='1'
    try:socket.create_connection(('127.0.0.1',1))
    except RuntimeError as e:assert 'network connection is disabled' in str(e)
    else:raise AssertionError('offline socket guard missing')
    save(r/'voice-marker.json',{'pid':os.getpid(),'ids':ids,'preview':preview_models is not None,'formal':formal_models is not None})
    if read(r/'course.json')['units'][0]['narration']=='FAIL':raise RuntimeError('fixture voice failure')
    print('VOICE_CACHED u0001',flush=True);print('VOICE_READY u0002',flush=True)
def align(root,ids=None,*,formal_models=None):
    r=Path(root);v=read(r/'voice-marker.json')
    save(r/'align-marker.json',{'pid':os.getpid(),'ids':ids,'formal':formal_models is not None,'voice_pid':v['pid']})
    print('ALIGN_READY u0001 1.0',flush=True)
"""
class VoiceBoundary(unittest.TestCase):
    def run_lane(self,lane='ordinary',fail=False):
        with tempfile.TemporaryDirectory() as tmp:
            r=Path(tmp);app=r/'engine/app';app.mkdir(parents=True)
            shutil.copyfile(CLI,app/'cli.py');(app/'speech_engine.py').write_text(STUB,encoding='utf8')
            (r/'speaker.json').write_text(json.dumps({'status':'READY','voice_consent':True,'speaker_id':'fictional','references':{'neutral':{'file':'virtual.wav'}}}),encoding='utf8')
            (r/'script.json').write_text(json.dumps({'units':[{'id':'u0001','narration':'FAIL' if fail else 'fixture'}]}),encoding='utf8')
            out=r/'scratch';cli=app/'cli.py'
            args=[sys.executable,'-I','-B','-X','utf8',str(cli),'generate','--speaker',str(r/'speaker.json'),'--script',str(r/'script.json'),'--out',str(out),'--ids','u0001']
            if lane!='ordinary':
                code=("import sys;sys.path.insert(0,sys.argv[1]);import cli;cli.generate(sys.argv[2],sys.argv[3],sys.argv[4],'u0001',"+('preview_models={}' if lane=='preview' else 'formal_models={}')+")")
                args=[sys.executable,'-I','-B','-X','utf8','-c',code,str(app),str(r/'speaker.json'),str(r/'script.json'),str(out)]
            cp=subprocess.run(args,capture_output=True,text=True,encoding='utf8',timeout=30)
            return cp, (json.loads((out/'voice-marker.json').read_bytes()) if (out/'voice-marker.json').exists() else None), (json.loads((out/'align-marker.json').read_bytes()) if (out/'align-marker.json').exists() else None)
    def test_default_releases_tts_process_before_whisper(self):
        cp,v,a=self.run_lane()
        self.assertEqual(cp.returncode,0,cp.stderr)
        self.assertNotEqual(v['pid'],a['pid'])
        self.assertEqual(a['voice_pid'],v['pid'])
        self.assertEqual(v['ids'],a['ids'])
        self.assertEqual(v['ids'],'u0001')
        for marker in ('VOICE_CACHED u0001','VOICE_READY u0002','ALIGN_READY u0001 1.0','SPEECH_GENERATED_PENDING_QC'):
            self.assertIn(marker,cp.stdout)
    def test_failed_child_cannot_reach_alignment_or_receipt(self):
        cp,v,a=self.run_lane(fail=True)
        self.assertNotEqual(cp.returncode,0)
        self.assertIsNotNone(v)
        self.assertIsNone(a)
        self.assertNotIn('SPEECH_GENERATED_PENDING_QC',cp.stdout)
    def test_preview_does_not_align(self):
        cp,v,a=self.run_lane('preview')
        self.assertEqual(cp.returncode,0,cp.stderr)
        self.assertTrue(v['preview'])
        self.assertIsNone(a)
    def test_opt_in_formal_worker_keeps_existing_model_lane(self):
        cp,v,a=self.run_lane('formal')
        self.assertEqual(cp.returncode,0,cp.stderr)
        self.assertTrue(v['formal'] and a['formal'])
        self.assertEqual(v['pid'],a['pid'])
if __name__=='__main__':unittest.main()
