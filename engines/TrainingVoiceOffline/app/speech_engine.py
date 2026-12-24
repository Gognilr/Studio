from pathlib import Path
import os,sys,json,hashlib,shutil,difflib,re,subprocess
def read(p): return json.loads(Path(p).read_text(encoding='utf-8-sig'))

def _require(cond,msg):
    if not cond: raise ValueError(msg)

def save(p,x):
    p=Path(p);p.parent.mkdir(parents=True,exist_ok=True)
    tmp=p.with_suffix(p.suffix+'.tmp');tmp.write_text(json.dumps(x,ensure_ascii=False,indent=2),encoding='utf-8');tmp.replace(p)

def sha(p):
    h=hashlib.sha256()
    with Path(p).open('rb') as stream:
        for block in iter(lambda:stream.read(1024*1024),b''): h.update(block)
    return h.hexdigest()

def archive(p):
    p=Path(p)
    if p.exists():
        d=p.parent/'history';d.mkdir(exist_ok=True)
        target=d/(p.stem+'_'+sha(p)[:16]+p.suffix)
        if not target.exists(): shutil.copy2(p,target)

def run(args,cwd=None):
    p=subprocess.run([str(a) for a in args],cwd=cwd,creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0),capture_output=True,encoding='utf-8',errors='replace')
    if p.returncode: raise RuntimeError(p.stderr[-5000:])
    return p.stdout,p.stderr

def voice(root,ids=None,*,preview_models=None):
    import numpy as np, soundfile as sf, torch
    root,c,p=validate(root);preflight(c['profile']);base=Path(p['gpt_sovits_root']);os.chdir(base)
    sys.path[:0]=[str(x) for x in [base,base/'GPT_SoVITS'] if str(x) not in sys.path];os.environ.update(version='v2',HF_HUB_OFFLINE='1',TOKENIZERS_PARALLELISM='false',NLTK_DATA=p['nltk_data'])
    from TTS_infer_pack.TTS import TTS,TTS_Config
    torch.set_num_threads(p.get('voice_threads',8));mp=p.get('model_paths',{})
    if preview_models is not None and "engine" in preview_models:
        engine,model_hash=preview_models["engine"],preview_models["hashes"]
    else:
        engine=TTS(TTS_Config({'custom':{'device':'cpu','is_half':False,'version':'v2','t2s_weights_path':mp.get('t2s','GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s1bert25hz-5kh-longer-epoch=12-step=369668.ckpt'),'vits_weights_path':mp.get('vits','GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s2G2333k.pth'),'bert_base_path':mp.get('bert','GPT_SoVITS/pretrained_models/chinese-roberta-wwm-ext-large'),'cnhuhbert_base_path':mp.get('hubert','GPT_SoVITS/pretrained_models/chinese-hubert-base')}}))
        # Model bytes and profile identity are part of audio cache provenance.
        weights=[base/engine.configs.t2s_weights_path,base/engine.configs.vits_weights_path]
        model_hash=[sha(x) for x in weights]
        if preview_models is not None:
            preview_models.update(engine=engine,hashes=model_hash)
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
        wave=np.concatenate(parts);_require(len(wave)>.3*rate and np.all(np.isfinite(wave)),'Invalid synthesized speech signal')
        active=np.flatnonzero(abs(wave)>10**(-45/20));_require(len(active),'No speech signal')
        wave=wave[max(0,active[0]-round(.1*rate)):min(len(wave),active[-1]+round(.22*rate))]
        frame=round(rate*.02);frames=np.pad(wave,(0,(-len(wave))%frame)).reshape(-1,frame);rms=np.sqrt(np.mean(frames**2,axis=1));act=frames[rms>10**(-40/20)]
        gain=min(10**(-21/20)/max(float(np.sqrt(np.mean(act**2))),1e-9),10**(-2/20)/max(float(np.max(abs(wave))),1e-9));wave*=gain
        fade=min(round(.003*rate),len(wave)//2);wave[:fade]*=np.linspace(0,1,fade);wave[-fade:]*=np.linspace(1,0,fade)
        if preview_models is not None:
            # Keep non-language signal gates for audition; never synthesize ASR evidence.
            frame=max(1,round(.02*rate));power=np.sqrt(np.mean(np.pad(wave,(0,(-len(wave))%frame)).reshape(-1,frame)**2,axis=1))
            voiced=np.flatnonzero(power>=10**(-45/20))
            _require(len(voiced)>0 and np.isfinite(wave).all() and np.max(abs(wave))<.99 and (len(voiced)<2 or (np.diff(voiced).max()-1)*.02<3.5),'Invalid audition signal')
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
        wav=root/'voice'/f"{u['id']}.wav";dest=root/'subtitle'/f"{u['id']}.json";meta=read(wav.with_suffix('.json'));_require(sha(wav)==meta['sha256'],'Voice audio hash mismatch: '+u['id'])
        key=hashlib.sha256(wav.read_bytes()+json.dumps([u['narration'],u.get('tts_input'),c['protected_terms'],c['critical_phrases']],ensure_ascii=False).encode()).hexdigest()
        if dest.exists() and read(dest).get('cache_key')==key:print('ALIGN_CACHED',u['id'],flush=True);continue
        wave,sr=sf.read(wav,dtype='float32');_require(wave.ndim==1,'Expected mono WAV: '+u['id']);duration=len(wave)/sr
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
        _require(''.join(x['text'].replace('\n','') for x in cues)==text and all(x['end']>x['start'] for x in cues),'Caption cue integrity failed: '+u['id'])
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

def validate(root):
    root=Path(root).resolve();c=read(root/'course.json');p=read(c['profile'])
    _require(p.get('voice_consent') is True and bool(str(p.get('speaker_id') or '').strip()),'Missing speaker identity or voice consent')
    seen=set()
    for u in c['units']:
        uid=u['id']
        _require(bool(re.fullmatch('[a-z0-9_-]+',uid)) and uid not in seen,'Invalid or duplicate unit: '+str(uid))
        _require(not re.fullmatch(r'con|nul|aux|prn|(?:com|lpt)[1-9]',uid),'Reserved Windows filename: '+uid)
        seen.add(uid);_require(bool(u['narration'].strip()) and u.get('reference','neutral') in p['references'],'Invalid narration or unknown reference: '+uid)
        _require(.5<=u.get('speed',.98)<=1.5 and 0<=u.get('pause_after',.4)<=10,'Invalid speed or pause_after: '+uid)
    return root,c,p
def choose(units,ids):
    if ids is None:return units
    wanted=ids.split(',')
    if not all(wanted) or len(wanted)!=len(set(wanted)) or set(wanted)-{u['id'] for u in units}:
        raise ValueError('Expected known, unique unit IDs: '+ids)
    return [u for u in units if u['id'] in wanted]
def preflight(profile):
    p=read(profile)
    for k in ['python','ffmpeg','gpt_sovits_root','asr_root','nltk_data']:_require(Path(p[k]).exists(),'Missing required path: '+k)
    for k,v in p['references'].items():_require(sha(v['file'])==v['sha256'] and bool(v['prompt_text']) and v.get('text_reviewed') is True,'Unverified reference: '+k)
