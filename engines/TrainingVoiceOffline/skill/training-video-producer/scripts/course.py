"""Notes-led training video runner; no course-specific text, page numbers or identity media."""
from pathlib import Path
from zipfile import ZipFile
import argparse, datetime, difflib, hashlib, json, math, os, posixpath, re, shutil, subprocess, sys
import xml.etree.ElementTree as ET

HERE = Path(__file__).resolve().parent
if str(HERE) not in sys.path:
    sys.path.insert(0,str(HERE))
import receipt_guard
NS = {'a':'http://schemas.openxmlformats.org/drawingml/2006/main','p':'http://schemas.openxmlformats.org/presentationml/2006/main','r':'http://schemas.openxmlformats.org/officeDocument/2006/relationships'}
FPS=25

def read(p): return json.loads(Path(p).read_text(encoding='utf-8-sig'))
def save(p,x):
    p=Path(p);p.parent.mkdir(parents=True,exist_ok=True)
    tmp=p.with_suffix(p.suffix+'.tmp');tmp.write_text(json.dumps(x,ensure_ascii=False,indent=2),encoding='utf-8');tmp.replace(p)
def sha(p):
    h=hashlib.sha256()
    with Path(p).open('rb') as stream:
        for block in iter(lambda:stream.read(1024*1024), b''): h.update(block)
    return h.hexdigest()
def archive(p):
    p=Path(p)
    if p.exists():
        d=p.parent/'history';d.mkdir(exist_ok=True)
        target=d/(p.stem+'_'+sha(p)[:16]+p.suffix)
        if not target.exists(): shutil.copy2(p,target)
def inside(root,p):
    root=Path(root).resolve();p=(root/p).resolve()
    if not p.is_relative_to(root): raise ValueError('Course path escapes isolated directory: '+str(p))
    return p
def run(args,cwd=None):
    p=subprocess.run([str(a) for a in args],cwd=cwd,capture_output=True,encoding='utf-8',errors='replace')
    if p.returncode: raise RuntimeError(p.stderr[-5000:])
    return p.stdout,p.stderr
def probe(path,profile): return json.loads(run([profile['ffprobe'],'-v','error','-show_streams','-show_format','-show_chapters','-of','json',path])[0])
def timestamp(sec,srt=False):
    n=round(sec*(1000 if srt else 100));h,n=divmod(n,3600*(1000 if srt else 100));m,n=divmod(n,60*(1000 if srt else 100));s,n=divmod(n,1000 if srt else 100)
    return f'{h:02}:{m:02}:{s:02},{n:03}' if srt else f'{h}:{m:02}:{s:02}.{n:02}'
def get(root):
    root=Path(root).resolve();c=read(root/'course.json');p=read(c['profile']);return root,c,p
def rels(z,name):
    path=posixpath.join(posixpath.dirname(name),'_rels',posixpath.basename(name)+'.rels')
    return {v.get('Id'):v for v in ET.fromstring(z.read(path))} if path in z.namelist() else {}
def resolve(name,target): return target.lstrip('/') if target.startswith('/') else posixpath.normpath(posixpath.join(posixpath.dirname(name),target))

def init(ppt,out,profile):
    root=Path(out).resolve()
    if root.exists() and any(root.iterdir()): raise ValueError('Use a new empty course directory; existing course preserved')
    for d in ['source','slides','voice','subtitle','render','output','report']: (root/d).mkdir(parents=True,exist_ok=True)
    source=Path(ppt).resolve();dest=root/'source/training.pptx';shutil.copy2(source,dest)
    pages=[]
    with ZipFile(dest) as z:
        pres=ET.fromstring(z.read('ppt/presentation.xml'));links=rels(z,'ppt/presentation.xml');size=pres.find('p:sldSz',NS)
        width,height=int(size.get('cx')),int(size.get('cy'));scale=min(1920/width,1080/height);ox=(1920-width*scale)/2;oy=(1080-height*scale)/2
        for i,s in enumerate(pres.findall('p:sldIdLst/p:sldId',NS),1):
            name=resolve('ppt/presentation.xml',links[s.get('{'+NS['r']+'}id')].get('Target'));xml=ET.fromstring(z.read(name))
            paragraphs=[''.join(t.text or '' for t in x.findall('.//a:t',NS)) for x in xml.findall('.//a:p',NS)];notes=[]
            nr=[v for v in rels(z,name).values() if v.get('Type','').endswith('/notesSlide')]
            if nr:
                note=ET.fromstring(z.read(resolve(name,nr[0].get('Target'))))
                for shape in note.findall('.//p:sp',NS):
                    ph=shape.find('.//p:ph',NS)
                    if ph is not None and ph.get('type')=='body': notes+=[''.join(t.text or '' for t in x.findall('.//a:t',NS)) for x in shape.findall('.//a:p',NS)]
            shapes=[]
            for shape in xml.findall('.//p:sp',NS):
                text=''.join(t.text or '' for t in shape.findall('.//a:t',NS));tr=shape.find('./p:spPr/a:xfrm',NS)
                if text and tr is not None and tr.find('a:off',NS) is not None and tr.find('a:ext',NS) is not None:
                    o=tr.find('a:off',NS);e=tr.find('a:ext',NS)
                    shapes.append({'text':text,'approx_box':[ox+int(o.get('x'))*scale,oy+int(o.get('y'))*scale,int(e.get('cx'))*scale,int(e.get('cy'))*scale],'note':'Group transforms and text line layout need actual-page inspection'})
            pages.append({'page':i,'xml':name,'paragraphs':[s for s in paragraphs if s.strip()],'notes':'\n'.join(notes),'tables':len(xml.findall('.//a:tbl',NS)),'shapes':shapes})
    inv={'source_original':str(source),'source_sha256':sha(dest),'page_count':len(pages),'source_size_emu':[width,height],'pages':pages}
    inv['review_binding']=1
    save(root/'inventory.json',inv)
    (root/'report/source_readback.md').write_text('\n\n'.join(f"## 第{p['page']}页\n"+'\n'.join(p['paragraphs'])+'\n\n备注：\n'+p['notes'] for p in pages),encoding='utf-8')
    save(root/'course.json',{'title':source.stem,'audience':'普通员工，包含零基础学员','source_sha256':inv['source_sha256'],'profile':str(Path(profile).resolve()),'chapters':[],'core_items':[],'units':[],'critical_phrases':[],'protected_terms':[]})
    print('COURSE_INITIALIZED',len(pages),root)

def normalize(root):
    from PIL import Image,ImageDraw
    root,c,p=get(root);inv=read(root/'inventory.json');thumbs=[]
    for page in inv['pages']:
        i=page['page'];raw=root/f'slides/raw_{i:03}.png';target=root/f'slides/slide_{i:03}.png'
        im=Image.open(raw if raw.exists() else target).convert('RGB');im.thumbnail((1920,1080))
        canvas=Image.new('RGB',(1920,1080),'white');canvas.paste(im,((1920-im.width)//2,(1080-im.height)//2));canvas.save(target)
        thumbs.append((i,canvas))
    for start in range(0,len(thumbs),12):
        chunk=thumbs[start:start+12];sheet=Image.new('RGB',(1440,290*math.ceil(len(chunk)/3)),'white');draw=ImageDraw.Draw(sheet)
        for j,(i,im) in enumerate(chunk):
            im=im.resize((480,270));x=j%3*480;y=j//3*290;sheet.paste(im,(x,y+20));draw.text((x+8,y+3),f'Page {i}',fill='black')
        sheet.save(root/f'report/source_pages_{start//12+1:02}.jpg')
    print('SLIDES_NORMALIZED',len(thumbs))

def preflight(profile):
    p=read(profile);checks={}
    receipt_guard.speaker_check(p)
    for key in ['python','ffmpeg','ffprobe','font','bold_font','gpt_sovits_root','asr_root','nltk_data']:
        checks[key]=Path(p[key]).exists()
    for key,v in p['references'].items(): checks['reference_'+key]=Path(v['file']).exists() and sha(v['file'])==v['sha256'] and bool(v['prompt_text'])
    base=Path(p['gpt_sovits_root']);paths=p.get('model_paths',{})
    defaults={'t2s':'GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s1bert25hz-5kh-longer-epoch=12-step=369668.ckpt','vits':'GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s2G2333k.pth','bert':'GPT_SoVITS/pretrained_models/chinese-roberta-wwm-ext-large','hubert':'GPT_SoVITS/pretrained_models/chinese-hubert-base'}
    for k,v in defaults.items(): checks['model_'+k]=(base/paths.get(k,v)).exists()
    checks['speaker_identity']=bool(p.get('speaker_id'));checks['voice_consent']=p.get('voice_consent') is True
    out,err=run([p['ffmpeg'],'-filters']);checks['ffmpeg_libass']=' ass ' in out+err or ' subtitles ' in out+err
    if not all(checks.values()): raise ValueError({'preflight_failed':checks})
    print(json.dumps({'preflight':'PASSED','checks':checks},ensure_ascii=False))

def validate(root,review=True):
    from PIL import Image
    root,c,p=get(root);inv=read(root/'inventory.json');n=inv['page_count'];errors=[]
    def check(ok,why):
        if not ok:errors.append(why)
    check(c['source_sha256']==inv['source_sha256']==sha(root/'source/training.pptx'),'Source hash changed: re-intake and review new source')
    chapters=c['chapters'];chapterids=[x['id'] for x in chapters];units=c['units'];cores=c['core_items'];coreids=[x['id'] for x in cores]
    check(bool(chapters) and len(chapterids)==len(set(chapterids)) and all(isinstance(i,int) and i>0 for i in chapterids),'Missing or invalid chapters')
    check(bool(units),'No teaching units');check(len(coreids)==len(set(coreids)) and bool(cores),'Missing or duplicate core items')
    check({x['page'] for x in cores}==set(range(1,n+1)),'Every source page needs reviewed core items')
    check({u['page'] for u in units}==set(range(1,n+1)),'Teaching must cover every actual page')
    check(set(x for u in units for x in u['core_ids'])==set(coreids),'Core coverage has missing or foreign IDs')
    seen=set();prevpage=0;prevchapter=-1;qids={};questions={}
    def timed(item,text,uid):
        sec=item.get('start')
        if 'start' in item:
            check(type(sec) in (int,float) and math.isfinite(sec) and sec>=0,'Invalid start: '+uid)
        else:
            check(bool((item.get('anchor') or '').strip()) and item['anchor'] in text,'Missing timing anchor: '+uid)
        draw=item.get('draw_seconds',1)
        check(type(draw) in (int,float) and math.isfinite(draw) and draw>0,'Invalid draw duration: '+uid)
    for u in units:
        uid=u['id'];check(bool(re.fullmatch('[a-z0-9_-]+',uid)) and uid not in seen,'Invalid or duplicate unit: '+uid);seen.add(uid)
        check(not re.fullmatch(r'con|nul|aux|prn|(?:com|lpt)[1-9]',uid),'Reserved Windows filename: '+uid)
        check(u['page']>=prevpage and u['chapter'] in chapterids,'Invalid page/chapter ordering: '+uid);prevpage=u['page']
        ci=chapterids.index(u['chapter']) if u['chapter'] in chapterids else -1;check(ci>=prevchapter,'Chapter reversal: '+uid);prevchapter=ci
        check(bool(u['narration'].strip()) and bool(u.get('tts_input',u['narration']).strip()),'Empty narration: '+uid)
        check(all(next((x['page'] for x in cores if x['id']==cid),None)==u['page'] for cid in u['core_ids']),'Core IDs must belong to current source page: '+uid)
        check(.5<=u.get('speed',.98)<=1.5 and .05<=u.get('temperature',.85)<=1.5,'Invalid voice settings: '+uid)
        check(u.get('reference','neutral') in p['references'],'Unknown voice reference: '+uid)
        check(0<=u.get('thinking_seconds',0)<=120 and 0<=u.get('pause_after',.4)<=10,'Invalid pause: '+uid)
        kind=u.get('kind','lecture');check(kind in ['lecture','question','answer','summary'],'Unknown scene kind: '+uid)
        if kind in ['question','answer']:
            qids.setdefault(str(u.get('question_id')),[]).append(kind);card=u.get('card',{})
            options=card.get('options')
            check(bool((card.get('question') or '').strip()) and isinstance(options,list) and len(options)>=2 and all(isinstance(t,str) and t.strip() for t in options),'Missing quiz card: '+uid)
            qid=str(u.get('question_id'))
            check(bool(qid.strip()),'Empty question ID: '+uid)
            if kind=='question': questions[qid]=(card.get('question'),options)
            else: check(questions.get(qid)==(card.get('question'),options),'Question/options differ from answer: '+uid)
            check(kind!='question' or not (card.get('answer') or card.get('takeaway')),'Quiz answer exposed: '+uid)
            check(kind!='answer' or bool(card.get('answer')),'Missing quiz answer: '+uid)
        v=u.get('visual',{})
        if v.get('image'):check(inside(root,v['image']).is_file(),'Missing generated image: '+uid)
        for e in v.get('marks',[]):
            timed(e,u['narration'],uid)
            x,y,w,h=e['box'];check(min(x,y)>=0 and w>0 and h>0 and x+w<=1920 and y+h<=1080,'Mark outside source: '+uid)
            check(e.get('kind','underline') in ['circle','underline','bracket','check'],'Invalid mark kind: '+uid)
            check(bool(re.fullmatch('[0-9a-fA-F]{6}',e.get('color','df5139'))),'Invalid mark color: '+uid)
            check(not e.get('anchor') or e['anchor'] in u['narration'],'Mark anchor absent: '+uid)
        board=v.get('board')
        if board:
            check(1<=len(board['items'])<=4,'Board supports 1–4 items: '+uid)
            for item in board['items']:
                timed(item,u['narration'],uid)
                check(bool(item['text']) and len(item['text'])<=12,'Board phrase too long: '+uid)
                check(not item.get('anchor') or item['anchor'] in u['narration'],'Board anchor absent: '+uid)
                for char in item['text']:
                    check(char in ['≠','＋','？'] or (HERE.parent/'assets/handwriting'/f'{char}.json').exists(),'Missing handwriting glyph: '+char)
        if u.get('presenter'):
            check(u['presenter'].get('verified_sync') is True,'Presenter needs actual sync review: '+uid)
            check(not board,'Presenter and board need separate scenes: '+uid)
            check(inside(root,u['presenter']['file']).is_file(),'Missing synchronized presenter file: '+uid)
    check(all(v==['question','answer'] for v in qids.values()) and 'None' not in qids,'Each quiz needs one question followed by one answer')
    check({u['chapter'] for u in units}==set(chapterids),'Empty chapter')
    for i in range(1,n+1):
        path=root/f'slides/slide_{i:03}.png';check(path.exists(),'Missing slide '+str(i))
        if path.exists():
            with Image.open(path) as im: check(im.size==(1920,1080),'Normalize source image '+str(i))
    if review:
        r=root/'report/content_review.json'
        if not r.exists():errors.append('Content review missing')
        else:
            r=read(r);check(r.get('status')=='PASSED' and r.get('source_sha256')==inv['source_sha256'] and set(r.get('reviewed_pages',[]))==set(range(1,n+1)) and set(r.get('core_ids_reviewed',[]))==set(coreids) and bool(r.get('basis')),'Content review does not match full source/core list')
            if inv.get('review_binding') or 'course_plan_sha256' in r:
                check(r.get('course_plan_sha256')==sha(root/'course.json'),'Changed plan: review edited content and bind current course_plan_sha256')
            else:
                print('LEGACY_UNBOUND_CONTENT_REVIEW',file=sys.stderr)
    report={'status':'PASSED' if not errors else 'NEEDS_REPAIR','pages':n,'chapters':len(chapters),'units':len(units),'core_items':len(cores),'quiz_count':len(qids),'errors':errors}
    archive(root/'report/plan_validation.json');save(root/'report/plan_validation.json',report)
    if errors: raise ValueError(report)
    return root,c,p

def choose(units,ids):
    if ids is None:return units
    wanted=ids.split(',')
    if not all(wanted) or len(wanted)!=len(set(wanted)) or set(wanted)-{u['id'] for u in units}:
        raise ValueError('Expected known, unique unit IDs: '+ids)
    return [u for u in units if u['id'] in wanted]
def voice(root,ids=None):
    import numpy as np, soundfile as sf, torch
    root,c,p=validate(root);preflight(c['profile']);base=Path(p['gpt_sovits_root']);os.chdir(base)
    sys.path[:0]=[str(base),str(base/'GPT_SoVITS')];os.environ.update(version='v2',HF_HUB_OFFLINE='1',TOKENIZERS_PARALLELISM='false',NLTK_DATA=p['nltk_data'])
    from TTS_infer_pack.TTS import TTS,TTS_Config
    torch.set_num_threads(p.get('voice_threads',8));mp=p.get('model_paths',{})
    engine=TTS(TTS_Config({'custom':{'device':'cpu','is_half':False,'version':'v2','t2s_weights_path':mp.get('t2s','GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s1bert25hz-5kh-longer-epoch=12-step=369668.ckpt'),'vits_weights_path':mp.get('vits','GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s2G2333k.pth'),'bert_base_path':mp.get('bert','GPT_SoVITS/pretrained_models/chinese-roberta-wwm-ext-large'),'cnhuhbert_base_path':mp.get('hubert','GPT_SoVITS/pretrained_models/chinese-hubert-base')}}))
    # Model bytes and profile identity are part of audio cache provenance.
    weights=[base/engine.configs.t2s_weights_path,base/engine.configs.vits_weights_path]
    model_hash=[sha(x) for x in weights]
    for u in choose(c['units'],ids):
        ref=p['references'][u.get('reference','neutral')];auxid=u.get('auxiliary_reference',p.get('auxiliary_reference','neutral'));aux=p['references'].get(auxid) if auxid!=u.get('reference','neutral') else None
        req={'text':u.get('tts_input',u['narration']),'text_lang':u.get('text_lang','all_zh'),'ref_audio_path':ref['file'],'aux_ref_audio_paths':[aux['file']] if aux else [],'prompt_text':ref['prompt_text'],'prompt_lang':'all_zh','text_split_method':'cut0','batch_size':1,'speed_factor':u.get('speed',.98),'seed':u.get('seed',42),'top_k':15,'top_p':.95,'temperature':u.get('temperature',.85),'parallel_infer':True,'use_cuda_graph':False,'use_flash_attention':False,'fragment_interval':.15}
        key=hashlib.sha256(json.dumps({'req':req,'refs':[ref['sha256'],aux['sha256'] if aux else None],'speaker':p['speaker_id'],'weights':model_hash,'process':'mono activeRMS-21 peak-2 head100ms tail220ms fade3ms'},sort_keys=True).encode()).hexdigest()
        dest=root/'voice'/f"{u['id']}.wav";receipt=dest.with_suffix('.json')
        if dest.exists() and receipt.exists() and read(receipt).get('cache_key')==key and read(receipt).get('sha256')==sha(dest):print('VOICE_CACHED',u['id'],flush=True);continue
        archive(dest);archive(receipt);parts=[];rate=None
        for sr,data in engine.run(req):
            if rate not in [None,sr]:raise ValueError('TTS sampling rate changed')
            rate=sr;parts.append(data.astype(np.float64)/(32768 if data.dtype.kind=='i' else 1))
        wave=np.concatenate(parts);assert len(wave)>.3*rate and np.all(np.isfinite(wave))
        active=np.flatnonzero(abs(wave)>10**(-45/20));assert len(active),'No speech signal'
        wave=wave[max(0,active[0]-round(.1*rate)):min(len(wave),active[-1]+round(.22*rate))]
        frame=round(rate*.02);frames=np.pad(wave,(0,(-len(wave))%frame)).reshape(-1,frame);rms=np.sqrt(np.mean(frames**2,axis=1));act=frames[rms>10**(-40/20)]
        gain=min(10**(-21/20)/max(float(np.sqrt(np.mean(act**2))),1e-9),10**(-2/20)/max(float(np.max(abs(wave))),1e-9));wave*=gain
        fade=min(round(.003*rate),len(wave)//2);wave[:fade]*=np.linspace(0,1,fade);wave[-fade:]*=np.linspace(1,0,fade)
        sf.write(dest,wave,rate,subtype='PCM_16');save(receipt,{'cache_key':key,'sha256':sha(dest),'seconds':len(wave)/rate,'rate':rate,'reference':u.get('reference','neutral'),'request':req,'speaker_id':p['speaker_id'],'model_hash':model_hash});print('VOICE_READY',u['id'],flush=True)

def phonemes(text):
    from pypinyin import lazy_pinyin
    return [lazy_pinyin(ch)[0].lower() if '\u4e00'<=ch<='\u9fff' else ch.lower() for ch in text if ch.isalnum()]
def caption_chunks(text):
    out=[];a=0
    while a<len(text):
        b=min(len(text),a+42)
        if b<len(text):
            cuts=[i+1 for i in range(a+12,b) if text[i] in '。？！；，：']
            if cuts:b=cuts[-1]
        out.append((a,b,text[a:b]));a=b
    return out
def wrap(text,terms):
    if len(text)<=24:return text
    forbidden=set()
    for term in terms:
        for m in re.finditer(re.escape(term),text):forbidden.update(range(m.start()+1,m.end()))
    for m in re.finditer('[A-Za-z0-9]+',text):forbidden.update(range(m.start()+1,m.end()))
    candidates=[i for i in range(max(10,len(text)-28),min(28,len(text)-8)+1) if i not in forbidden]
    if not candidates:raise ValueError('Caption cannot safely wrap: '+text)
    punct=[i for i in candidates if text[i-1] in '，。？！：；'];i=min(punct or candidates,key=lambda i:abs(i-len(text)/2));return text[:i]+'\n'+text[i:]
def align(root,ids=None):
    import numpy as np,soundfile as sf
    from scipy.signal import resample_poly
    from faster_whisper import WhisperModel
    root,c,p=validate(root);os.environ['HF_HUB_OFFLINE']='1';model=WhisperModel('small',device='cpu',compute_type='int8',cpu_threads=2,download_root=p['asr_root'],local_files_only=True)
    for u in choose(c['units'],ids):
        wav=root/'voice'/f"{u['id']}.wav";dest=root/'subtitle'/f"{u['id']}.json";meta=read(wav.with_suffix('.json'));assert sha(wav)==meta['sha256']
        key=hashlib.sha256(wav.read_bytes()+json.dumps([u['narration'],u.get('tts_input'),c['protected_terms'],c['critical_phrases']],ensure_ascii=False).encode()).hexdigest()
        if dest.exists() and read(dest).get('cache_key')==key:print('ALIGN_CACHED',u['id'],flush=True);continue
        wave,sr=sf.read(wav,dtype='float32');assert wave.ndim==1;duration=len(wave)/sr
        segments,_=model.transcribe(resample_poly(wave,16000,sr).astype(np.float32),language='zh',beam_size=3,vad_filter=False,word_timestamps=True)
        words=[];recognized='';target=[]
        for seg in segments:
            recognized+=seg.text
            for w in seg.words or []:
                words.append({'text':w.word,'start':w.start,'end':w.end});tokens=phonemes(w.word)
                target.extend((x,w.start+(w.end-w.start)*(i+.5)/len(tokens)) for i,x in enumerate(tokens))
        text=u['narration'];source=[(i,phonemes(ch)[0]) for i,ch in enumerate(text) if ch.isalnum()];anchors={}
        matcher=difflib.SequenceMatcher(None,[x for _,x in source],[x for x,_ in target],autojunk=False)
        for b in matcher.get_matching_blocks():
            for i in range(b.size):anchors[source[b.a+i][0]]=target[b.b+i][1]
        if not anchors:raise ValueError('No alignment '+u['id'])
        positions=np.array(sorted(anchors));times=np.maximum.accumulate([anchors[i] for i in positions])
        def boundary(i):return 0 if i==0 else duration if i>=len(text) else float(np.interp(i-.5,positions,times,left=0,right=duration))
        cues=[{'start':boundary(a),'end':boundary(b),'text':wrap(t,c['protected_terms'])} for a,b,t in caption_chunks(text)]
        assert ''.join(x['text'].replace('\n','') for x in cues)==text and all(x['end']>x['start'] for x in cues)
        expected=u.get('tts_input',text);em=difflib.SequenceMatcher(None,phonemes(expected),phonemes(recognized),autojunk=False);ratio=sum(b.size for b in em.get_matching_blocks())/max(1,len(phonemes(expected)))
        crit=[x for x in c['critical_phrases'] if x in expected and x not in recognized];peak=float(np.max(abs(wave)));frame=round(.02*sr);rr=np.sqrt(np.mean(np.pad(wave,(0,(-len(wave))%frame)).reshape(-1,frame)**2,axis=1))
        quiet=rr<10**(-45/20);runs=[];begin=None
        for i,q in enumerate([*quiet,False]):
            if q and begin is None:begin=i
            elif not q and begin is not None:
                if begin>0 and i<len(quiet):runs.append((i-begin)*.02)
                begin=None
        signal_ok=bool(np.all(np.isfinite(wave)) and peak<.99 and max(runs,default=0)<3.5)
        archive(dest);save(dest,{'cache_key':key,'audio_sha256':sha(wav),'narration':text,'seconds':duration,'cues':cues,'char_times':[boundary(i) for i in range(len(text)+1)],'recognized':recognized,'phoneme_ratio':ratio,'critical_flags':crit,'signal_ok':signal_ok,'needs_speech_review':ratio<.95 or bool(crit),'words':words,'human_listening_performed':False});print('ALIGN_READY',u['id'],round(ratio,3),flush=True)

def assert_speech(root,units):
    accepted=read(root/'report/voice_review.json').get('units',{}) if (root/'report/voice_review.json').exists() else {};data={};errors=[]
    for u in units:
        uid=u['id'];a=read(root/'subtitle'/f'{uid}.json');wav=root/'voice'/f'{uid}.wav'
        if a['audio_sha256']!=sha(wav) or a['narration']!=u['narration']:errors.append('Stale alignment '+uid)
        if not a['signal_ok']:errors.append('Signal failure '+uid)
        r=accepted.get(uid,{})
        if a['needs_speech_review'] and not (r.get('status')=='PASSED' and r.get('audio_sha256')==sha(wav) and r.get('reason')):errors.append('Speech needs review '+uid)
        data[uid]=a
    if errors:raise ValueError(errors)
    return data

ASS='''[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\nWrapStyle: 2\n[V4+ Styles]\nFormat: Name,Fontname,Fontsize,PrimaryColour,SecondaryColour,OutlineColour,BackColour,Bold,Italic,Underline,StrikeOut,ScaleX,ScaleY,Spacing,Angle,BorderStyle,Outline,Shadow,Alignment,MarginL,MarginR,MarginV,Encoding\nStyle: Caption,Microsoft YaHei,38,&H00FFFFFF,&H00FFFFFF,&H00101C32,&H00101C32,0,0,0,0,100,100,0,0,1,2,0,2,150,150,30,1\n[Events]\nFormat: Layer,Start,End,Style,Name,MarginL,MarginR,MarginV,Effect,Text\n'''
def ass_text(text):
    if any(x in text for x in ['{','}','\\']):raise ValueError('ASS control characters in visible text')
    return text.replace('\n','\\N')
def anchor_time(item,text,a):
    if 'start' in item:return float(item['start'])
    anchor=item.get('anchor');i=text.find(anchor) if anchor else -1
    if i<0:raise ValueError('Visual needs an actual anchor or start')
    return a['char_times'][i]
def fit(draw,text,font,width):
    lines=[];line=''
    for ch in text:
        if ch=='\n':lines.append(line);line='';continue
        if draw.textlength(line+ch,font=font)>width and line:lines.append(line);line=ch
        else:line+=ch
    if line:lines.append(line)
    return lines
def card_image(root,u,p):
    from PIL import Image,ImageDraw,ImageFont
    card=u['card'];im=Image.new('RGB',(1920,1080),'#f1f4f9');d=ImageDraw.Draw(im);f=ImageFont.truetype(p['font'],36);bold=ImageFont.truetype(p['bold_font'],44)
    d.text((120,60),'课堂互动 · '+str(u['question_id']),font=f,fill='#138668');y=135
    for line in fit(d,card['question'],bold,1660):d.text((120,y),line,font=bold,fill='#102d5b');y+=62
    y+=35
    for text in card['options']:
        for line in fit(d,text,f,1630):d.text((140,y),line,font=f,fill='#334c6d');y+=50
        y+=12
    if u['kind']=='answer':
        y+=15
        for text,col in [('正确判断：'+card['answer'],'#138668'),(card.get('takeaway',''),'#334c6d')]:
            for line in fit(d,text,f,1660):d.text((120,y),line,font=f,fill=col);y+=52
    if y>850:raise ValueError('Quiz card too dense, shorten visible text: '+u['id'])
    path=root/'render'/f"{u['id']}_card.png";im.save(path);return path

def scene(root,c,p,u,a):
    from PIL import Image,ImageDraw,ImageFont
    import pen
    pen.ROOT=HERE.parent/'assets'
    uid=u['id'];speech=a['seconds'];think=u.get('thinking_seconds',0);pause=u.get('pause_after',.4);duration=math.ceil((speech+think+pause)*FPS)/FPS
    v=u.get('visual',{});image=card_image(root,u,p) if u.get('kind') in ['question','answer'] else inside(root,v['image']) if v.get('image') else root/f"slides/slide_{u['page']:03}.png"
    im=Image.open(image).convert('RGB');assert im.size==(1920,1080)
    board=v.get('board');scheduled=[];ass=ASS;boardtiming=None
    for cue in a['cues']:ass+=f"Dialogue: 0,{timestamp(cue['start'])},{timestamp(cue['end'])},Caption,,0,0,0,,{ass_text(cue['text'])}\n"
    if think:ass+=f"Dialogue: 0,{timestamp(speech+pause)},{timestamp(duration)},Caption,,0,0,0,,思考时间：{think}秒 · 需要讨论可暂停视频\n"
    if board:
        items=[];cursor=0
        for i,item in enumerate(board['items']):
            start=max(anchor_time(item,u['narration'],a),cursor+.42);draw=item.get('draw_seconds',min(5,max(1,len(item['text'])*.45)))
            if start+draw>speech-.25:raise ValueError('Board writing exceeds speech: '+uid)
            end=min(duration-.3,item.get('end',duration-.3));x=dict(item,start=start,draw_seconds=draw,end=end);items.append(x);cursor=start+draw;scheduled.append((max(0,start-.32),cursor,'board'))
        boardtiming={'title':board['title'],'items':items,'flow':board.get('flow',False),'layout_start':max(0,items[0]['start']-.45)}
        canvas=Image.new('RGB',(1920,1080),'#101c32');canvas.paste(im.resize((1344,756)),(32,130));d=ImageDraw.Draw(canvas);d.rounded_rectangle((1412,125,1876,926),radius=16,fill='#fbf8f0');d.text((1443,158),board['title'],font=ImageFont.truetype(p['bold_font'],28),fill='#264a61');canvas.save(root/'render'/f'{uid}_board.png')
        ass+=pen.board_ass(boardtiming) if boardtiming['flow'] else ''.join(pen.word_ass(x,296+i*185,i==0) for i,x in enumerate(items))
    marks=[]
    for e in v.get('marks',[]):
        start=anchor_time(e,u['narration'],a);draw=e.get('draw_seconds',1);end=min(duration-.1,e.get('end',duration-.1))
        if start+draw>=end:raise ValueError('Pen interval outside scene '+uid)
        ee=dict(e,page=u['page'],start=start,draw_seconds=draw,end=end,color=e.get('color','df5139'),kind=e.get('kind','underline'));marks.append(ee);scheduled.append((max(0,start-.38),start+draw,'mark'))
        if boardtiming and start<boardtiming['layout_start']<end:raise ValueError('Split mark retention at board layout change '+uid)
        ass+=pen.mark_ass(ee,bool(boardtiming and start>=boardtiming['layout_start']))
    ordered=sorted(scheduled)
    if any(x[1]>y[0]+.005 for x,y in zip(ordered,ordered[1:])):raise ValueError('Two pens overlap: '+uid)
    path=root/'subtitle'/f'{uid}.ass';path.write_text(ass,encoding='utf-8-sig')
    inputs=['-loop','1','-framerate','25','-i',image];base='scale=1728:972,pad=1920:1080:96:0:color=0x101c32';artifactbytes=im.tobytes();filters=[]
    if think:
        base+=f",drawbox=x=120:y=870:w=1680:h=8:color=0x138668:t=fill:enable='gte(t,{speech+pause})'"
    if boardtiming:
        bi=root/'render'/f'{uid}_board.png';inputs+=['-loop','1','-framerate','25','-i',bi];artifactbytes+=bi.read_bytes()
        fc=f"[0:v]{base}[b];[1:v]format=rgba,fade=t=in:st={boardtiming['layout_start']}:d=0.24:alpha=1,fade=t=out:st={duration-.35}:d=0.24:alpha=1[p];[b][p]overlay=0:0:shortest=1,crop=1920:1076:0:0,pad=1920:1080:0:0:color=0x101c32,ass=subtitle/{uid}.ass[v]";filters=['-filter_complex',fc,'-map','[v]']
    elif u.get('presenter'):
        pr=u['presenter'];actor=inside(root,pr['file']);data=probe(actor,p);video=next(s for s in data['streams'] if s['codec_type']=='video')
        if pr['audio_sha256']!=a['audio_sha256'] or float(video.get('duration',data['format']['duration']))<duration-.05:raise ValueError('Presenter does not match complete current voice unit '+uid)
        x,y,w,h=[pr.get(k,d) for k,d in zip(['x','y','w','h'],[1320,630,360,450])];assert 0<=x and 0<=y and x+w<=1920 and y+h<=1080
        # Reserve the left caption area when presenter occupies the right bottom.
        ass=ass.replace('Style: Caption,Microsoft YaHei,38','Style: Caption,Microsoft YaHei,34').replace(',150,150,30,1',',150,660,30,1');path.write_text(ass,encoding='utf-8-sig')
        inputs+=['-i',actor];artifactbytes+=actor.read_bytes();filters=['-filter_complex',f'[0:v]{base}[b];[1:v]scale={w}:{h}[p];[b][p]overlay={x}:{y}:shortest=1,ass=subtitle/{uid}.ass[v]','-map','[v]']
    else:filters=['-vf',base+f',ass=subtitle/{uid}.ass']
    if board:
        artifactbytes+=b''.join((HERE.parent/'assets/handwriting'/f'{ch}.json').read_bytes() for it in board['items'] for ch in it['text'] if ch not in pen.SYMBOLS)
    key=hashlib.sha256(artifactbytes+ass.encode()+json.dumps([duration,filters,str(p['font']),sha(p['font']),sha(p['bold_font']),u],ensure_ascii=False,default=str).encode()+Path(__file__).read_bytes()+(HERE/'pen.py').read_bytes()).hexdigest()
    dest=root/'render'/f'{uid}.mp4';receipt=dest.with_suffix('.json')
    if not(dest.exists() and receipt.exists() and read(receipt).get('cache_key')==key and read(receipt).get('sha256')==sha(dest)):
        archive(dest);run([p['ffmpeg'],'-v','error',*inputs,*filters,'-frames:v',round(duration*FPS),'-an','-c:v','libx264','-threads','2','-crf','20','-preset','veryfast','-pix_fmt','yuv420p','-y',dest],cwd=root);save(receipt,{'cache_key':key,'sha256':sha(dest)})
    print('SCENE_READY',uid,flush=True)
    return {'id':uid,'page':u['page'],'chapter':u['chapter'],'seconds':duration,'speech_seconds':speech,'pause_after':pause,'thinking_seconds':think,'video':str(dest.relative_to(root)),'audio':f'voice/{uid}.wav','audio_sha256':a['audio_sha256'],'cues':a['cues'],'marks':marks,'board':boardtiming,'kind':u.get('kind','lecture'),'question_id':u.get('question_id'),'presenter':bool(u.get('presenter'))}

def srt(path,cues):Path(path).write_text('\n\n'.join(f"{i}\n{timestamp(x['start'],True)} --> {timestamp(x['end'],True)}\n{x['text']}" for i,x in enumerate(cues,1))+'\n',encoding='utf-8-sig')
def mux(root,p,scenes,name,metadata=None):
    import numpy as np,soundfile as sf
    from scipy.signal import resample_poly
    concat=root/'render'/f'{name}.concat';concat.write_text('\n'.join("file '"+str((root/s['video']).resolve()).replace('\\','/').replace("'","'\\''")+"'" for s in scenes),encoding='utf-8')
    wav=root/'voice'/f'{name}_master.wav'
    with sf.SoundFile(wav,'w',samplerate=48000,channels=1,subtype='PCM_16') as out:
        for s in scenes:
            wave,sr=sf.read(root/s['audio'],dtype='float32');wave=resample_poly(wave,48000,sr).astype(np.float32);n=round(s['seconds']*48000);assert len(wave)<=n
            out.write(wave);out.write(np.zeros(n-len(wave),dtype=np.float32))
    dest=root/'output'/f'{name}.mp4';archive(dest);args=[p['ffmpeg'],'-v','error','-f','concat','-safe','0','-i',concat,'-i',wav]
    if metadata:args+=['-i',metadata]
    args+=['-map','0:v:0','-map','1:a:0']
    if metadata:args+=['-map_metadata','2','-map_chapters','2']
    args+=['-c:v','copy','-c:a','aac','-b:a','192k','-ar','48000','-ac','1','-t',sum(s['seconds'] for s in scenes),'-movflags','+faststart','-y',dest];run(args)
    return str(dest.relative_to(root))
def render(root,ids=None):
    root,c,p=validate(root);units=choose(c['units'],ids)
    receipt_guard.verify(root,c,p,units)
    aligned=assert_speech(root,units);scenes=[scene(root,c,p,u,aligned[u['id']]) for u in units]
    cursor=0;cues=[]
    for s in scenes:
        s['start']=cursor;cues.extend(dict(x,start=x['start']+cursor,end=x['end']+cursor) for x in s['cues']);cursor+=s['seconds']
    if ids:
        file=mux(root,p,scenes,'代表检查片');srt(root/'subtitle/sample.srt',cues);save(root/'report/sample_manifest.json',{'scenes':scenes,'file':file,'seconds':cursor});return
    chapters=[]
    for ch in c['chapters']:
        seq=[s for s in scenes if s['chapter']==ch['id']];title=re.sub(r'[<>:"/\\|?*\x00-\x1f]','_',ch['title']).strip().rstrip('.') or '章节';name=f"{ch['id']:02}_{title}"
        file=mux(root,p,seq,name);cc=[dict(x,start=x['start']-seq[0]['start'],end=x['end']-seq[0]['start']) for x in cues if seq[0]['start']-.001<=x['start']<seq[-1]['start']+seq[-1]['seconds']-.001]
        srt(root/'subtitle'/f'{name}.srt',cc);chapters.append(dict(ch,file=file,start=seq[0]['start'],seconds=sum(s['seconds'] for s in seq)))
    def esc(t):return str(t).replace('\\','\\\\').replace('=','\\=').replace(';','\\;').replace('#','\\#').replace('\n',' ')
    metadata=';FFMETADATA1\ntitle='+esc(c['title'])+'\n'
    for ch in chapters:metadata+=f"[CHAPTER]\nTIMEBASE=1/1000\nSTART={round(ch['start']*1000)}\nEND={round((ch['start']+ch['seconds'])*1000)}\ntitle={esc(ch['title'])}\n"
    meta=root/'render/chapters.ffmeta';meta.write_text(metadata,encoding='utf-8');file=mux(root,p,scenes,'完整版',meta);srt(root/'subtitle/完整版.srt',cues)
    archive(root/'director.json');save(root/'director.json',{'status':'RENDERED_PENDING_QC','title':c['title'],'source_sha256':c['source_sha256'],'course_plan_sha256':sha(root/'course.json'),'scenes':scenes,'chapters':chapters,'full':file,'full_sha256':sha(root/file),'seconds':cursor,'cues':cues});print('FULL_VIDEO_READY',cursor,root/file)

def subtitle_hashes(root,m):
    names=['完整版']+[Path(ch['file']).stem for ch in m['chapters']]
    return {name:sha(root/'subtitle'/(name+'.srt')) for name in names}

def qc(root):
    import numpy as np
    from PIL import Image,ImageDraw
    root,c,p=validate(root);m=read(root/'director.json');errors=[];assert_speech(root,c['units'])
    receipt_guard.verify(root,c,p,c['units'])
    receipt_guard.verify_render(root,c['units'],m)
    if m['course_plan_sha256']!=sha(root/'course.json') or m['full_sha256']!=sha(root/m['full']):errors.append('Stale rendered course')
    records=[]
    for file,expected in [(m['full'],m['seconds'])]+[(ch['file'],ch['seconds']) for ch in m['chapters']]:
        info=probe(root/file,p);v=next(x for x in info['streams'] if x['codec_type']=='video');a=next(x for x in info['streams'] if x['codec_type']=='audio')
        if v['width']!=1920 or v['height']!=1080 or v['r_frame_rate']!='25/1' or a['sample_rate']!='48000' or abs(float(info['format']['duration'])-expected)>.08:errors.append('Media specification mismatch '+file)
        args=[p['ffmpeg'],'-hide_banner','-v','info','-xerror','-i',root/file,'-vf','blackdetect=d=0.4:pix_th=0.02:pic_th=0.98','-f','null','-'];_,log=run(args);logname='decode_'+Path(file).stem+'.log';(root/'report'/logname).write_text(log,encoding='utf-8')
        if 'black_start:' in log:errors.append('Unexpected black '+file)
        records.append({'file':file,'sha256':sha(root/file),'seconds':float(info['format']['duration']),'full_decode':True})
        if file==m['full'] and len(info.get('chapters',[]))!=len(m['chapters']):errors.append('Chapter metadata missing')
    prev=0
    for cue in m['cues']:
        if cue['start']<prev-.001 or cue['end']<=cue['start'] or len(cue['text'].splitlines())>2 or max(map(len,cue['text'].splitlines()))>28:errors.append('Caption boundary')
        prev=cue['end']
    if ''.join(x['text'].replace('\n','') for x in m['cues'])!=''.join(u['narration'] for u in c['units']):errors.append('Caption source differs')
    extracted=[];thinking=[]
    for s in m['scenes']:
        # Actual composed frames: every scene, every mark endpoint, each board and quiz stage.
        times=[min(s['speech_seconds']/2,2)]
        times += [min(s['seconds']-.1,e['start']+e['draw_seconds']+.15) for e in s['marks']]
        if s['board']:times += [min(s['seconds']-.1,it['start']+it['draw_seconds']+.1) for it in s['board']['items']]
        if s['thinking_seconds']:
            start=s['start']+s['speech_seconds']+s['pause_after'];wave=root/'report'/f"{s['id']}_think.f32"
            run([p['ffmpeg'],'-v','error','-i',root/m['full'],'-ss',start+.08,'-t',s['thinking_seconds']-.16,'-vn','-f','f32le','-ac','1','-ar','16000','-y',wave]);data=np.fromfile(wave,dtype=np.float32);assert len(data)
            db=float(20*np.log10(max(float(np.sqrt(np.mean(data**2))),1e-12)));wave.unlink()
            if db>-55:errors.append('Thinking is not silent '+s['id'])
            thinking.append({'id':s['id'],'seconds':s['thinking_seconds'],'actual_rms_dbfs':db});times.append(s['speech_seconds']+s['pause_after']+s['thinking_seconds']/2)
        for j,t in enumerate(times):
            dest=root/'report'/f"actual_{s['id']}_{j:02}.png";run([p['ffmpeg'],'-v','error','-ss',s['start']+t,'-i',root/m['full'],'-frames:v','1','-update','1','-y',dest]);extracted.append(str(dest.relative_to(root)))
    sheets=[]
    for a in range(0,len(extracted),12):
        rows=extracted[a:a+12];sheet=Image.new('RGB',(1440,290*math.ceil(len(rows)/3)),'white');d=ImageDraw.Draw(sheet)
        for j,file in enumerate(rows):
            x=j%3*480;y=j//3*290;im=Image.open(root/file).convert('RGB').resize((480,270));sheet.paste(im,(x,y+20));d.text((x+6,y+3),Path(file).stem,fill='black')
        dest=root/'report'/f'actual_contact_{a//12+1:02}.jpg';sheet.save(dest);sheets.append(str(dest.relative_to(root)))
    report={'status':'MACHINE_QC_PASSED_PENDING_PRIMARY_REVIEW' if not errors else 'NEEDS_REPAIR','source_sha256':m['source_sha256'],'full_video_sha256':m['full_sha256'],'media':records,'errors':errors,'thinking':thinking,'frames':extracted,'contact_sheets':sheets,'continuous_human_listening_performed':False,'note':'ASR is a screening tool; actual subjective audio and movement review must be recorded separately'}
    report['subtitle_sha256']=subtitle_hashes(root,m)
    archive(root/'report/media_qc.json');save(root/'report/media_qc.json',report)
    if errors:raise ValueError(errors)
    print('MACHINE_QC_PASSED',len(m['scenes']))

def deliver(root):
    root,c,p=validate(root);m=read(root/'director.json');q=read(root/'report/media_qc.json');r=read(root/'report/primary_review.json')
    assert_speech(root,c['units'])
    receipt_guard.verify(root,c,p,c['units'])
    receipt_guard.verify_render(root,c['units'],m)
    if m['course_plan_sha256']!=sha(root/'course.json') or m['full_sha256']!=sha(inside(root,m['full'])):
        raise ValueError('Rendered course changed')
    expected=[m['full']]+[ch['file'] for ch in m['chapters']]
    if (q['status']!='MACHINE_QC_PASSED_PENDING_PRIMARY_REVIEW' or q['errors']
        or q['full_video_sha256']!=m['full_sha256'] or q.get('source_sha256')!=c['source_sha256']
        or [x['file'] for x in q['media']]!=expected or len(expected)!=1+len(c['chapters'])
        or len(set(expected))!=len(expected) or q.get('subtitle_sha256')!=subtitle_hashes(root,m)
        or not all(x.get('full_decode') is True and sha(inside(root,x['file']))==x['sha256'] for x in q['media'])):
        raise ValueError('Incomplete or stale media/subtitle receipt: rerun qc')
    if (r['status']!='PASSED' or r['full_video_sha256']!=m['full_sha256']
        or set(r['reviewed_scene_ids'])!={s['id'] for s in m['scenes']} or not str(r.get('basis') or '').strip()
        or any(type(r.get(k)) is not bool for k in ('continuous_human_listening_performed','continuous_motion_watch_performed'))):
        raise ValueError('Primary review does not cover current course')
    link=lambda label,path:f'[{label}]({(root/path).as_posix()})'
    lines=['# '+c['title'],'',f"实际时长 {timestamp(m['seconds'],True).split(',')[0]}，1080p、25fps、中文字幕。",'',link('播放完整版',m['full']),'','| 章节 | 起点 | 时长 | 视频 |','|---|---:|---:|---|']
    for ch in m['chapters']:lines.append(f"| {ch['title']} | {timestamp(ch['start'],True).split(',')[0]} | {timestamp(ch['seconds'],True).split(',')[0]} | {link('播放',ch['file'])} |")
    lines+=['',link('字幕SRT','subtitle/完整版.srt'),'','机器检查：全片及章节解码、黑屏、规格与时间、字幕原文与边界、静音思考、逐段声音筛查。','', '实际审阅范围：'+r['basis'],'',f"连续人工全课试听：{r.get('continuous_human_listening_performed',False)}；连续运动观看：{r.get('continuous_motion_watch_performed',False)}。主观感受以用户看片为准。"]
    (root/'output/交付索引.md').write_text('\n'.join(lines),encoding='utf-8')
    (root/'output/全课讲稿.md').write_text('\n\n'.join(f"## 第{u['page']}页 · {u['id']}\n\n{u['narration']}" for u in c['units']),encoding='utf-8')
    m['status']='DELIVERED_WITH_QC';m['review']=r;save(root/'director.json',m);print('DELIVERED',root/'output/交付索引.md')

def main():
    if not __debug__:raise RuntimeError('Run without -O: validation requires assertions')
    a=argparse.ArgumentParser();a.add_argument('command',choices=['init','normalize-slides','preflight','validate','voice','align','render','qc','deliver']);a.add_argument('--ppt');a.add_argument('--out');a.add_argument('--profile');a.add_argument('--ids');args=a.parse_args()
    if args.ids is not None:
        if args.command not in ['voice','align','render']:a.error('--ids applies to voice/align/render only')
        choose(read(Path(args.out)/'course.json')['units'],args.ids)
    if args.command=='init':init(args.ppt,args.out,args.profile)
    elif args.command=='preflight':preflight(args.profile)
    elif args.command=='normalize-slides':normalize(args.out)
    elif args.command in ['voice','align','render']:globals()[args.command](args.out,args.ids)
    else:globals()[args.command](args.out)
if __name__=='__main__':main()
