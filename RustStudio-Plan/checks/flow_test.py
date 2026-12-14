from pathlib import Path
import os,sys,hashlib,json,copy,subprocess,wave,struct
from zipfile import ZipFile
from PIL import Image
import tempfile
fixture=tempfile.TemporaryDirectory(prefix='课程 flow ')
source=Path(__file__).resolve().parents[2]/'project/skills'
b=Path(fixture.name).resolve()
vc=Path(sys.argv[1]).resolve() if len(sys.argv)>1 else source/'training-video-producer/scripts'
sc=Path(sys.argv[2]).resolve() if len(sys.argv)>2 else source/'training-voice-producer/scripts'
sys.path.insert(0,str(vc))
import course as cr, receipt_guard as rg
put=cr.save; read=cr.read; sha=cr.sha
speaker=b/'lecturer'/'speaker.json'; profile=b/'speaker.imported.json'; package=b/'fictional-package'; ref=speaker.parent/'r.wav'
root=b/'video'; audio=b/'audio'; script=b/'script.json'
def mk(f,n):
 f.parent.mkdir(parents=True,exist_ok=True)
 with wave.open(str(f),'wb') as w:
  w.setparams((1,2,16000,0,'NONE','not compressed')); w.writeframes(struct.pack('<hh',n,-n)*32000)
def cli(expect,label,*args):
 cp=subprocess.run([sys.executable,'-B','-I','-X','utf8',*args],encoding='utf-8',capture_output=True)
 print(label,'exit',cp.returncode,'OK' if (cp.returncode==0)==expect else 'UNEXPECTED')
 if (cp.returncode==0)!=expect:raise AssertionError((label,cp.stdout,cp.stderr))
mk(ref,1)
sp=dict(speaker_id='fic',voice_consent=True,status='READY',references=dict(neutral=dict(file='r.wav',prompt_text='虚构讲师。',text_reviewed=True,sha256=sha(ref))))
def imp(f):return [vc/'make_profile.py','--speaker',speaker,'--out',b/f,'--package',package]
for k,x in [('voice_consent',False),('status','PENDING'),('speaker_id','  ')]:
 put(speaker,dict(sp,**{k:x}));cli(False,k,*imp('blocked.json'))
put(speaker,sp)
cli(True,'Approved',*imp(profile))
p=read(profile); base=Path(p['gpt_sovits_root']); 
for f in (base/rg.T2S,base/rg.VITS):
 f.parent.mkdir(parents=True,exist_ok=True);f.write_bytes(b'fictional-test')
ppt=b/'lesson.pptx'
with ZipFile(ppt,'w') as z:
 z.writestr('ppt/presentation.xml',f'<p:presentation xmlns:p="{cr.NS["p"]}" xmlns:r="{cr.NS["r"]}"><p:sldIdLst><p:sldId r:id="r1"/></p:sldIdLst><p:sldSz cx="1920" cy="1080"/></p:presentation>')
 z.writestr('ppt/_rels/presentation.xml.rels','<Relationships><Relationship Id="r1" Target="slides/slide1.xml"/></Relationships>')
 z.writestr('ppt/slides/slide1.xml',f'<p:sld xmlns:p="{cr.NS["p"]}" xmlns:a="{cr.NS["a"]}"><a:p><a:t>虚构课堂</a:t></a:p></p:sld>')
 z.writestr('ppt/slides/_rels/slide1.xml.rels','<Relationships><Relationship Id="r1" Type="rel/notesSlide" Target="../notesSlides/n1.xml"/></Relationships>')
 z.writestr('ppt/notesSlides/n1.xml',f'<p:notes xmlns:p="{cr.NS["p"]}" xmlns:a="{cr.NS["a"]}"><p:sp><p:ph type="body"/><a:p><a:t>读音示例</a:t></a:p></p:sp></p:notes>')
cr.init(ppt,root,profile)
Image.new('RGB',(1920,1080),'white').save(root/'slides/slide_001.png')
units=[dict(id='s'+str(i),narration=n,tts_input=n,pause_after=.4) for i,n in enumerate(['看看第一行。','第二行是 AI。','最后复习。'],1)]
c=read(root/'course.json');c.update(chapters=[dict(id=1,title='示例')],core_items=[dict(id='ex',page=1,text='读音示例')],units=[dict(u,core_ids=['ex'],page=1,chapter=1) for u in units])
def review():put(root/'report/content_review.json',dict(status='PASSED',reviewed_pages=[1],core_ids_reviewed=['ex'],source_sha256=c['source_sha256'],course_plan_sha256=sha(root/'course.json'),basis='Fictional test',corrections=[]))
put(root/'course.json',c);review()
cli(True,'Video plan',vc/'course.py','validate','--out',root)
for x in ['bogus','s2,s2','']:
 cli(False,'Bad ID',vc/'course.py','render','--out',root,'--ids',x)
c['units'][1]['tts_input']='第二行是诶爱。';put(root/'course.json',c)
cli(False,'Edited TTS without review',vc/'course.py','validate','--out',root)
review(); cli(True,'Renew review',vc/'course.py','validate','--out',root)
def fixtures(out,u,n=1,align=True):
 uid=u['id'];wav=out/'voice'/(uid+'.wav');mk(wav,n)
 req=dict(text=u['tts_input'],text_lang='all_zh',ref_audio_path=str(ref),aux_ref_audio_paths=[],prompt_text='虚构讲师。',prompt_lang='all_zh',text_split_method='cut0',batch_size=1,speed_factor=.98,seed=42,top_k=15,top_p=.95,temperature=.85,parallel_infer=True,use_cuda_graph=False,use_flash_attention=False,fragment_interval=.15)
 weights=[sha(base/rg.T2S),sha(base/rg.VITS)]
 key=hashlib.sha256(json.dumps(dict(req=req,refs=[sha(ref),None],speaker='fic',weights=weights,process='mono activeRMS-21 peak-2 head100ms tail220ms fade3ms'),sort_keys=True).encode()).hexdigest()
 put(wav.with_suffix('.json'),dict(cache_key=key,speaker_id='fic',sha256=sha(wav),model_hash=weights,request=req,seconds=4,rate=16000,reference='neutral'))
 if not align:return
 key=hashlib.sha256(wav.read_bytes()+json.dumps([u['narration'],u['tts_input'],[],[]],ensure_ascii=False).encode()).hexdigest()
 put(out/'subtitle'/(uid+'.json'),dict(cache_key=key,narration=u['narration'],audio_sha256=sha(wav),signal_ok=True,needs_speech_review=False))
for i,u in enumerate(units,1):
 for out in [root,audio]:fixtures(out,u,i)
args=[sc/'receipt_guard.py','--speaker',speaker,'--script',script,'--out',audio]
def setup_audio():
 put(script,dict(title='虚构课',units=units))
 put(audio/'course.json',dict(title='虚构课',units=units,critical_phrases=[],protected_terms=[],profile=str(audio/'profile.runtime.json')))
 put(audio/'profile.runtime.json',dict({k:v for k,v in p.items() if k!='enrolment'},references=dict(neutral=dict(sp['references']['neutral'],file=str(ref)))))
setup_audio();cli(True,'Audio old consistent',*args)
cli(False,'Video changed only s2 with stale audio',vc/'course.py','render','--out',root,'--ids','s2')
units[1]['tts_input']=c['units'][1]['tts_input'];put(script,dict(title='虚构课',units=units));cli(False,'Audio workspace differs',*args)
setup_audio();cli(False,'Audio s2 stale',*args)
for out in [root,audio]:fixtures(out,units[1],5,False)
cli(False,'Video changed only s2 with stale alignment',vc/'course.py','render','--out',root,'--ids','s2')
cli(False,'Audio s2 stale alignment',*args)
for out in [root,audio]:fixtures(out,units[1],5)
cli(True,'Audio local recovery',*args)
rg.verify(root,c,p,c['units']);print('Video same s1 s3 and renewed s2: verified')
put(speaker,dict(sp,voice_consent=False))
cli(False,'Audio consent withdrawn',*args)
try:rg.verify(root,c,p,c['units'])
except ValueError as e:print('Video blocked consent',e)
else:raise AssertionError('revoked consent accepted')
put(speaker,sp)
mk(ref,2);cli(False,'Audio ref changed',*args)
mk(ref,1)
put(script,dict(title='虚构课',units=units,protected_terms=['AI']))
ac=read(audio/'course.json');ac['protected_terms']=['AI'];put(audio/'course.json',ac);cli(False,'Global terms stale',*args)
setup_audio()
for key in ('bert','hubert'):
 model=base/key;model.mkdir();(model/'fictional').write_bytes(b'changed')
 a=read(audio/'profile.runtime.json');a['model_paths']={key:str(model)};put(audio/'profile.runtime.json',a)
 cli(False,'Model changed '+key,*args)
setup_audio()
(base/rg.T2S).write_bytes(b'changed');cli(False,'Model t2s changed',*args);(base/rg.T2S).write_bytes(b'fictional-test')

paper=root/'output/fixture.mp4';paper.write_bytes(b'fictional-mp4')
chapter=root/'output/testchapter.mp4';chapter.write_bytes(b'fictional-chapter')
srt=root/'subtitle/完整版.srt';srt.write_bytes(b'fictional-srt')
(root/'subtitle/testchapter.srt').write_bytes(b'fictional-chapter-srt')
scenes=[dict(id=x['id'],audio_sha256=sha(root/'voice'/(x['id']+'.wav'))) for x in c['units']]
m=dict(status='RENDERED_PENDING_QC',course_plan_sha256=sha(root/'course.json'),source_sha256=c['source_sha256'],full=str(paper.relative_to(root)),full_sha256=sha(paper),seconds=12,scenes=scenes,chapters=[dict(file=str(chapter.relative_to(root)),title='sample',start=0,seconds=12,id=1)])
put(root/'director.json',m)
qc_file=root/'report/media_qc.json'
receipt=dict(status='MACHINE_QC_PASSED_PENDING_PRIMARY_REVIEW',errors=[],source_sha256=c['source_sha256'],subtitle_sha256=cr.subtitle_hashes(root,m),media=[dict(file=str(f.relative_to(root)),sha256=sha(f),full_decode=True) for f in [paper,chapter]],full_video_sha256=sha(paper))
put(qc_file,receipt)
put(root/'report/primary_review.json',dict(status='PASSED',full_video_sha256=sha(paper),basis='Fictional, no media review',reviewed_scene_ids=['s1','s2','s3'],continuous_human_listening_performed=False,continuous_motion_watch_performed=False))
deliver=[vc/'course.py','deliver','--out',root]
cli(True,'Synthetic old deliver baseline',*deliver)
put(qc_file,dict(receipt,media=receipt['media'][:1]))
cli(False,'Missing chapter in QC',*deliver)
put(qc_file,receipt)
srt.write_bytes(b'changed')
cli(False,'Changed SRT after QC',*deliver)
srt.write_bytes(b'fictional-srt')
fixtures(root,units[1],7)
print('Mismatch old director against new WAV',scenes[1]['audio_sha256']!=sha(root/'voice/s2.wav'))
cli(False,'New audio after qualifying previous render',*deliver)
fixtures(root,units[1],5)
put(speaker,dict(sp,voice_consent=False));cli(False,'Video old profile deliver after consent revoked',*deliver);put(speaker,sp)
put(profile,dict(p,voice_consent=False));cli(False,'Video revoked current profile',*deliver);put(profile,p)
if os.environ.get('STUDIO_MEDIA_TEST')=='1':
 import shutil
 # Test the real file pipeline with synthetic PCM and timing. No voice model or human approval.
 p.update(ffmpeg=shutil.which('ffmpeg'),ffprobe=shutil.which('ffprobe'),font='C:/Windows/Fonts/msyh.ttc',bold_font='C:/Windows/Fonts/msyhbd.ttc')
 put(profile,p)
 c['units'][0]['visual']={'marks':[dict(kind='circle',box=[100,150,340,110],target='示意',start=.2)]}
 c['units'][1]['visual']={'board':dict(title='示例',items=[dict(text='复核',start=.6)])}
 put(root/'course.json',c);review()
 for u in c['units']:
  f=root/'subtitle'/(u['id']+'.json');q=read(f);q.update(seconds=4,cues=[dict(start=0,end=4,text=u['narration'])]);put(f,q)
 for stage,extras in [('render',['--ids','s2']),('render',[]),('qc',[])]:
  cli(True,'Actual FFmpeg '+stage+str(extras),vc/'course.py',stage,'--out',root,*extras)
 assert read(root/'report/media_qc.json')['status']=='MACHINE_QC_PASSED_PENDING_PRIMARY_REVIEW'
 cli(False,'Cannot reuse synthetic primary review for new video',*deliver)
 print('MEDIA SMOKE PASS',read(root/'director.json')['seconds'])
fixture.cleanup()

