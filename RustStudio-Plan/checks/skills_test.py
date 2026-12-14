"""Focused synthetic regression. No PowerPoint, speaker audio, paid model or user course required."""
import argparse, copy, hashlib, importlib.util, json, os, sys, tempfile, unittest
from pathlib import Path
args=argparse.ArgumentParser()
args.add_argument('--root',type=Path,default=Path(__file__).resolve().parents[2]/'project/skills')
opt,other=args.parse_known_args()
S=opt.root.resolve()
V=S/'training-video-producer/scripts'
def load(name,path):
    spec=importlib.util.spec_from_file_location(name,path)
    m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);return m
sys.path.insert(0,str(V))
course=load('course',V/'course.py')
make=V/'make_profile.py'
if not make.exists():make=Path(__file__).resolve().parents[2]/'TrainingVoiceOffline_Windows_CPU_v1.0/TrainingVoiceOffline/skill/training-video-producer/scripts/make_profile.py'
profile=load('maker',make)
def sha(b):return hashlib.sha256(b).hexdigest()
class Flow(unittest.TestCase):
    def setUp(self):
        from PIL import Image
        t=tempfile.TemporaryDirectory(prefix='测试 空格 ');self.addCleanup(t.cleanup)
        d=self.d=Path(t.name)
        for k in ('slides','report','source','voice','subtitle','references'): (d/k).mkdir()
        (d/'source/training.pptx').write_bytes(b'fixture')
        (d/'references/n.wav').write_bytes(b'reference')
        self.sp={'speaker_id':'demo','voice_consent':True,'status':'READY','references':{'neutral':{'file':'references/n.wav','text_reviewed':True,'prompt_text':'测试','sha256':sha(b'reference')}}}
        self.speaker=d/'speaker.json'
        course.save(self.speaker,self.sp)
        self.p=profile.build_profile(self.speaker,d)
        self.p.update(model_paths={'t2s':str(d/'a'),'vits':str(d/'b')})
        for f in ['a','b']:(d/f).write_bytes(f.encode())
        course.save(d/'profile.json',self.p)
        Image.new('RGB',(1920,1080)).save(d/'slides/slide_001.png')
        course.save(d/'inventory.json',dict(source_sha256=sha(b'fixture'),page_count=1,review_binding=1))
        card={'question':'选什么？','options':['甲','乙']}
        self.c={'source_sha256':sha(b'fixture'),'title':'测试','profile':str(d/'profile.json'),'chapters':[{'id':1,'title':'测试'}],'core_items':[{'id':'c','page':1,'text':'选择'}],'protected_terms':[],'critical_phrases':[],'units':[dict(id=k,page=1,chapter=1,narration='问题' if k=='q' else '讲评',core_ids=['c'],kind='question' if k=='q' else 'answer',question_id=1,card=copy.deepcopy(card) if k=='q' else dict(card,answer='甲')) for k in ['q','a']]}
        self.put()
    def put(self):
        d=self.d;course.save(d/'course.json',self.c)
        course.save(d/'report/content_review.json',dict(status='PASSED',source_sha256=self.c['source_sha256'],reviewed_pages=[1],core_ids_reviewed=['c'],basis='synthetic validation fixture only',course_plan_sha256=course.sha(d/'course.json')))
    def test_valid(self): course.validate(self.d)
    def test_legacy(self):
        r=self.d/'report/content_review.json';v=course.read(r);del v['course_plan_sha256'];course.save(r,v)
        with self.assertRaises(ValueError):course.validate(self.d)
        f=self.d/'inventory.json';o=course.read(f);del o['review_binding'];course.save(f,o);course.validate(self.d)
    def test_changed_text(self):
        self.c['units'][0]['narration']='全新的口播';course.save(self.d/'course.json',self.c)
        with self.assertRaises(ValueError):course.validate(self.d)
    def test_unknown_ids(self):
        for ids in ['q,typo','',',','q,q']:
            with self.subTest(ids=ids),self.assertRaises(ValueError):course.choose(self.c['units'],ids)
        self.assertEqual(len(course.choose(self.c['units'],'q')),1)
    def test_unsafe_profile(self):
        for key,v in [('voice_consent',False),('status','REFERENCE_TEXT_REVIEW_PENDING'),('speaker_id','')]:
            course.save(self.speaker,dict(self.sp,**{key:v}))
            with self.subTest(key=key),self.assertRaises(ValueError):profile.build_profile(self.speaker,self.d)
        for k,v in [('file','../outside.wav'),('sha256','0'*64),('text_reviewed',False),('prompt_text',' ')]:
            sp=copy.deepcopy(self.sp);sp['references']['neutral'][k]=v;course.save(self.speaker,sp)
            with self.subTest(key=k),self.assertRaises(ValueError):profile.build_profile(self.speaker,self.d)
    def test_quiz_mismatch(self):
        self.c['units'][1]['card']['options'].reverse();self.put()
        with self.assertRaises(ValueError):course.validate(self.d)
    def test_bad_anchor(self):
        self.c['units'][0]['visual']={'marks':[{'target':'选','box':[10,10,20,20]}]};self.put()
        with self.assertRaises(ValueError):course.validate(self.d)
    def test_windows_ids(self):
        self.c['units'][0]['id']='con';self.put()
        with self.assertRaises(ValueError):course.validate(self.d)
    def test_source_or_answer(self):
        self.c['units'][0]['card']['answer']='甲';self.put()
        with self.assertRaises(ValueError):course.validate(self.d)
        del self.c['units'][0]['card']['answer'];self.put()
        (self.d/'source/training.pptx').write_bytes(b'bad')
        with self.assertRaises(ValueError):course.validate(self.d)
    def test_receipts(self):
        d=self.d;p=self.p;c=self.c
        m=load('guard',V/'receipt_guard.py')
        for u in c['units']:
            ref=p['references']['neutral'];uid=u['id']
            req=dict(text=u['narration'],text_lang='all_zh',ref_audio_path=ref['file'],aux_ref_audio_paths=[],prompt_text='测试',prompt_lang='all_zh',text_split_method='cut0',batch_size=1,speed_factor=.98,seed=42,top_k=15,top_p=.95,temperature=.85,parallel_infer=True,use_cuda_graph=False,use_flash_attention=False,fragment_interval=.15)
            w=[sha(b'a'),sha(b'b')]
            key=sha(json.dumps(dict(req=req,refs=[ref['sha256'],None],speaker='demo',weights=w,process='mono activeRMS-21 peak-2 head100ms tail220ms fade3ms'),sort_keys=True).encode())
            (d/f'voice/{uid}.wav').write_bytes(b'fake')
            course.save(d/f'voice/{uid}.json',dict(cache_key=key,sha256=sha(b'fake'),request=req,reference='neutral',speaker_id='demo',model_hash=w))
            key=sha(b'fake'+json.dumps([u['narration'],None,[],[]],ensure_ascii=False).encode())
            course.save(d/f'subtitle/{uid}.json',dict(cache_key=key,audio_sha256=sha(b'fake'),narration=u['narration'],signal_ok=True,needs_speech_review=False))
        m.verify(d,c,p,c['units'])
        for k,v in [('tts_input','读法变了'),('speed',1.1),('seed',123),('temperature',.9)]:
            with self.subTest(k=k),self.assertRaises(ValueError):m.verify(d,c,p,[dict(c['units'][0],**{k:v})])
        with self.assertRaises(ValueError):m.verify(d,dict(c,critical_phrases=['术语']),p,c['units'])
        with self.assertRaises(ValueError):m.verify(d,c,dict(p,speaker_id='other'),c['units'])
        (d/'a').write_bytes(b'changed')
        with self.assertRaises(ValueError):m.verify(d,c,p,c['units'])
        (d/'a').write_bytes(b'a')
        (d/'voice/q.wav').write_bytes(b'changed')
        with self.assertRaises(ValueError):m.verify(d,c,p,c['units'])
    def test_revocation(self):
        guard=course.receipt_guard
        guard.speaker_check(self.p)
        course.save(self.speaker,dict(self.sp,voice_consent=False))
        with self.assertRaises(ValueError):guard.speaker_check(self.p)
    def test_render_binding(self):
        d=self.d;units=self.c['units']
        for u in units:(d/'voice'/(u['id']+'.wav')).write_bytes(b'x')
        m={'scenes':[dict(id=u['id'],audio_sha256=sha(b'x')) for u in units]}
        guard=course.receipt_guard
        guard.verify_render(d,units,m)
        with self.assertRaises(ValueError):guard.verify_render(d,units[::-1],m)
        (d/'voice/q.wav').write_bytes(b'new')
        with self.assertRaises(ValueError):guard.verify_render(d,units,m)
if __name__=='__main__':unittest.main(argv=[sys.argv[0]]+other,verbosity=2)
