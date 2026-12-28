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

def voice(root,ids=None,*,preview_models=None,formal_models=None):
    _require(preview_models is None or formal_models is None,"Incompatible voice lanes")
    models=preview_models if preview_models is not None else formal_models
    import numpy as np, soundfile as sf, torch
    root,c,p=validate(root);preflight(c['profile']);base=Path(p['gpt_sovits_root']);os.chdir(base)
    sys.path[:0]=[str(x) for x in [base,base/'GPT_SoVITS'] if str(x) not in sys.path];os.environ.update(version='v2',HF_HUB_OFFLINE='1',TOKENIZERS_PARALLELISM='false',NLTK_DATA=p['nltk_data'])
    from TTS_infer_pack.TTS import TTS,TTS_Config
    torch.set_num_threads(p.get('voice_threads',8));mp=p.get('model_paths',{})
    if models is not None and "engine" in models:
        engine,model_hash=models["engine"],models["hashes"]
    else:
        config=TTS_Config({'custom':{'device':'cpu','is_half':False,'version':'v2','t2s_weights_path':mp.get('t2s','GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s1bert25hz-5kh-longer-epoch=12-step=369668.ckpt'),'vits_weights_path':mp.get('vits','GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s2G2333k.pth'),'bert_base_path':mp.get('bert','GPT_SoVITS/pretrained_models/chinese-roberta-wwm-ext-large'),'cnhuhbert_base_path':mp.get('hubert','GPT_SoVITS/pretrained_models/chinese-hubert-base')}})
        # The upstream initializer saves its effective configuration on model load.
        # Keep that session output outside the immutable, verified installation.
        session_config=root.resolve()/"tts_infer.runtime.yaml"
        _require(not session_config.is_relative_to(Path(__file__).resolve().parents[1]),"TTS state must be outside installation")
        config.configs_path=str(session_config)
        engine=TTS(config)
        # Model bytes and profile identity are part of audio cache provenance.
        weights=[base/engine.configs.t2s_weights_path,base/engine.configs.vits_weights_path]
        model_hash=[sha(x) for x in weights]
        if models is not None:
            models.update(engine=engine,hashes=model_hash)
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

# This is a comparison-only contract. Never rewrite ASR text, source text, or
# word timestamps. Deliberately small: single-digit page ordinals and isolated
# minute counts after an explicit waiting verb. Other forms remain literal.
ALIGN_POLICY = 'studio-align-v6/anchored-context'
_COUNT = dict(zip('123456789','一二三四五六七八九'))
_NUM = '0-9０-９零〇一二两兩三四五六七八九十百千万萬亿億壹贰貳叁參肆伍陆陸柒捌玖拾佰仟'
_PAGE = re.compile(r'第([1-9一二三四五六七八九])[页頁]')
_MINUTE = re.compile(r'(等待|等候)([1-9一二三四五六七八九])分[钟鐘](?!['+_NUM+r'])')
_NUM_TOKEN = re.compile(r'([第￥¥$%％+＋−-]?)(['+_NUM+r']+(?:[.．,，/／:：%％-]['+_NUM+r']+)*)(分钟|分鐘|小时|小時|[%％元圆圓角分秒时時日年月页頁号號倍度克米升])?')
_NEGATIVE = re.compile(r'严禁|嚴禁|禁止|不得|不许|不許|不能|不可|无需|無需|没有|沒有|没|沒|无|無|未|勿|莫|非|不')

def _comparison_spelling(text):
    records=[]
    def replace(m,kind):
        digit=m[1] if kind=='page' else m[2]
        value=_COUNT.get(digit,digit)
        canonical='第'+value+'页' if kind=='page' else m[1]+value+'分钟'
        records.append(dict(kind=kind,offset=m.start(),original=m[0],canonical=canonical))
        return canonical
    # Same-length transformations preserve character coordinates for the evidence;
    # adjacency to extra ordinal suffix/digits is not a license to parse IDs.
    text=_PAGE.sub(lambda m:replace(m,'page'),text)
    text=_MINUTE.sub(lambda m:replace(m,'minute'),text)
    return text,records

def _sensitive(text):
    # Preserve literals, signs, punctuation within numerals, units and order.
    # This is stricter than a homophone or a high whole-sentence score.
    numeric=[m.group(0) for m in _NUM_TOKEN.finditer(text)]
    # Negation has local scope: do not accept a moved/missing negation merely
    # because a long remainder scores well. Preserve the next clause prefix.
    negative=[m.group(0)+''.join(ch for ch in text[m.end():m.end()+3] if ch.isalnum())
              for m in _NEGATIVE.finditer(text)]
    return numeric,negative

# Keep these patterns in lockstep with crates/media/src/reading-policy.json.
_FACT_NUMBER = re.compile('(?:百分之|第|[负負正￥¥$%％+＋−－-])?\\s*[0-9０-９零〇一二两兩三四五六七八九十百千万萬亿億壹贰貳叁參肆伍陆陸柒捌玖拾佰仟]+(?:[.．,/／:：-][0-9０-９零〇一二两兩三四五六七八九十百千万萬亿億]+)*(?:\\s*(?:[°℃℉][CF]?|[%％]|(?:千|兆|吉|毫|微|纳|奈|皮|分|厘|公)?(?:安培|牛顿米|牛米|牛顿|伏特|欧姆|帕斯卡|赫兹|焦耳|瓦特|开尔文|摄氏度|华氏度|摄氏|华氏|公斤|分钟|小时|马力|海里|英尺|英寸|磅|美元|英镑|句|段|项|个|台|件|张|章|处|安|伏|欧|帕|瓦|克|米|升|吨|秒|分|时|日|年|月|页|号|倍|度|元|圆|角)|[A-Za-zµμ]+(?:[/·⋅*^²³-][A-Za-zµμ0-9²³-]+)*|[\\u3400-\\u9fff]{1,3}))?(?:\\s*[/／每·⋅*]\\s*(?:[A-Za-zµμ°℃℉²³0-9^]+|[\\u3400-\\u9fff]+))*')
_FACT_NEG = re.compile('(?:严禁|嚴禁|禁止|不得|不许|不許|不能|不可|无需|無需|没有|沒有|没|沒|无|無|未|勿|莫|非|不)[^，,。.!！？?；;：:\\n\\r、]*')
_CLAUSE_BREAK = re.compile('[，,]+')
_SENTENCE_BREAK = re.compile('[。；;！？!?\\r\\n]+')
_ORDINARY_CLAUSE = re.compile('^(?:请)?(?:先|再)?(?:熟悉|阅读|浏览|查看|查阅|参阅|复习|学习|翻阅)(?:本|该|此|当前)?(?:页面|叶面|手册|首册|教材|课件|讲义)$')
_READY_CLAUSE = re.compile('^(?:已经|已|现已)?准备就[绪序]$')
_PAGE_HEADING = re.compile('^(第[一二三四五六七八九])(?:页|夜)(第[0-9０-９零〇一二两兩三四五六七八九十百千万萬亿億]+句)[：:]?')
_SECTION_LABEL = re.compile('^第[0-9０-９零〇一二两兩三四五六七八九十百千万萬亿億壹贰貳叁參肆伍陆陸柒捌玖拾佰仟]+(?:页|頁|段|句|章|项|項)$')
_ACTION = re.compile('严禁|嚴禁|禁止|不得|不许|不許|不能|不可|不要|无需|無需|没有|沒有|勿|允许|允許|许可|許可|可以|应当|應當|必须|必須|不得不|启动|啟動|停机|停機|开启|開啟|关闭|關閉|重启|重啟|切断|切斷|接通|断开|斷開|排放|投料|卸料|注入|转交|轉交|切换|切換|应该|應該|应予|應予|应由|應由|方可|才可|方能|才能|只能|务必|務必|有权|有權|无权|無權')
_QUANTITY_CONTEXT = re.compile('上限|下限|至少|至多|最大|最小|不超过|不低于|阈值|閾值|每|[/／]|[0-9０-９零〇一二两兩三四五六七八九十百千万萬亿億壹贰貳叁參肆伍陆陸柒捌玖拾佰仟]\\s*(?:[°℃℉%％]|(?:千|兆|吉|毫|微|纳|奈|皮|厘|公)?(?:安培|牛顿米|牛米|牛顿|伏特|欧姆|帕斯卡|赫兹|焦耳|瓦特|公斤|马力|海里|英尺|英寸|升|吨|克|米|安|伏|欧|帕|瓦|次|件|台|套|转|元))')
def _facts(text):
    line,_=_comparison_spelling(text)
    line=line.replace('頁','页').replace('鐘','钟')
    tight=lambda v: re.sub(r"""[\s"'“”‘’「」]""",'',v)
    quantities,actions=[],[]
    for sentence in _SENTENCE_BREAK.split(line):
        action_here=number_here=False
        context=[]
        for part in _CLAUSE_BREAK.split(sentence):
            clause=tight(part.rstrip('.'))
            if _ACTION.search(clause) or _FACT_NEG.search(clause):
                actions.append(clause)
                action_here=True
            numeric=bool(_FACT_NUMBER.search(clause))
            if numeric and _QUANTITY_CONTEXT.search(clause):
                quantities.append(clause)
            number_here=number_here or any(not _SECTION_LABEL.fullmatch(tight(m[0])) for m in _FACT_NUMBER.finditer(clause))
            # Exact, complete noncritical reading expressions only. Unknown
            # adjacent propositions remain literal, not inferred as harmless.
            if _ORDINARY_CLAUSE.fullmatch(clause):
                canonical=clause.replace('叶面','页面').replace('首册','手册')
            elif _READY_CLAUSE.fullmatch(clause):
                canonical=clause.replace('就序','就绪')
            else:
                # Page label projection avoids a duplicate scope flag only. Raw
                # number facts remain literal and still forbid auto approval.
                canonical=_PAGE_HEADING.sub(lambda m:m[1]+'页'+m[2],clause)
            context.append(canonical)
        # Any adjacent condition, even without a known marker, is protected
        # when this sentence contains a critical fact. No cross-sentence join.
        bound='@'+'，'.join(context)
        if action_here:actions.append(bound)
        if number_here:quantities.append(bound)
    return ([tight(m[0]) for m in _FACT_NUMBER.finditer(line)],
            [tight(m[0]) for m in _FACT_NEG.finditer(line)],
            [m[0] for m in re.finditer(r'[A-Za-z0-9_-]+',line)
             if re.search('[0-9]',m[0]) and re.search('[A-Za-z_-]',m[0])], quantities, actions)

def source_reading_flags(source,reading,critical,protected):
    flags=[]
    a,b=_facts(source),_facts(reading)
    for i,code in enumerate(('numeric_or_unit_mismatch','negation_scope_mismatch','identifier_mismatch',
                             'quantity_scope_mismatch','action_scope_mismatch')):
        if a[i]!=b[i]:flags.append(code)
    flags.extend(t for t in [*critical,*protected] if t and source.count(t)!=reading.count(t))
    return flags

def speech_comparison(expected, recognized, critical_phrases, protected_terms, original=None):
    def ratio(a,b):
        x,y=phonemes(a),phonemes(b)
        matcher=difflib.SequenceMatcher(None,x,y,autojunk=False)
        return sum(block.size for block in matcher.get_matching_blocks())/max(1,len(x))
    raw_ratio=ratio(expected,recognized)
    left,lrecords=_comparison_spelling(expected)
    right,rrecords=_comparison_spelling(recognized)
    # An equal recognized numeric expression must actually exist, in the same
    # order and with the same semantic context. An unmatched canonical phrase
    # cannot authorize a correction; retain the original score in that case.
    lkeys=[(r['kind'],r['canonical']) for r in lrecords]
    rkeys=[(r['kind'],r['canonical']) for r in rrecords]
    permitted=lkeys==rkeys
    reasons=[dict(expected=l,recognized=r) for l,r in zip(lrecords,rrecords)
             if l['original']!=r['original']] if permitted else []
    score=ratio(left,right) if permitted else raw_ratio
    flags=[x for x in critical_phrases if x in expected and x not in recognized]
    for term in protected_terms:
        if term and term in expected and expected.count(term)!=recognized.count(term) and term not in flags:
            flags.append(term)
    ln,lg=_sensitive(left if permitted else expected)
    rn,rg=_sensitive(right if permitted else recognized)
    if ln!=rn or not permitted:flags.append('numeric_or_unit_mismatch')
    identifiers=lambda t:[m[0] for m in re.finditer(r'[A-Za-z0-9_-]+',t) if any(ch.isdigit() for ch in m[0]) and any(ch.isalpha() or ch in '_-' for ch in m[0])]
    if identifiers(expected)!=identifiers(recognized):flags.append('identifier_mismatch')
    if lg!=rg:flags.append('negation_scope_mismatch')
    flags=list(dict.fromkeys(flags+source_reading_flags(expected,recognized,critical_phrases,protected_terms)+source_reading_flags(expected if original is None else original,expected,critical_phrases,protected_terms)))
    return dict(raw_phoneme_ratio=raw_ratio,phoneme_ratio=score,critical_flags=flags,
                numeric_equivalences=reasons,needs_speech_review=score<.95 or bool(flags))

def alignment_inputs(unit, course):
    return [unit['narration'],unit.get('tts_input'),course['protected_terms'],
            course['critical_phrases'],ALIGN_POLICY]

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

def align(root,ids=None,*,formal_models=None):
    import numpy as np,soundfile as sf
    from scipy.signal import resample_poly
    from faster_whisper import WhisperModel
    root,c,p=validate(root);os.environ['HF_HUB_OFFLINE']='1'
    model=formal_models.get('asr') if formal_models is not None else None
    if model is None:
        model=WhisperModel('small',device='cpu',compute_type='int8',cpu_threads=2,download_root=p['asr_root'],local_files_only=True)
        if formal_models is not None:formal_models['asr']=model
    for u in choose(c['units'],ids):
        wav=root/'voice'/f"{u['id']}.wav";dest=root/'subtitle'/f"{u['id']}.json";meta=read(wav.with_suffix('.json'));_require(sha(wav)==meta['sha256'],'Voice audio hash mismatch: '+u['id'])
        key=hashlib.sha256(wav.read_bytes()+json.dumps(alignment_inputs(u,c),ensure_ascii=False).encode()).hexdigest()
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
        comparison=speech_comparison(u.get('tts_input',text),recognized,c['critical_phrases'],c['protected_terms'],text);ratio=comparison['phoneme_ratio']
        peak=float(np.max(abs(wave)));frame=round(.02*sr);rr=np.sqrt(np.mean(np.pad(wave,(0,(-len(wave))%frame)).reshape(-1,frame)**2,axis=1))
        quiet=rr<10**(-45/20);runs=[];begin=None
        for i,q in enumerate([*quiet,False]):
            if q and begin is None:begin=i
            elif not q and begin is not None:
                if begin>0 and i<len(quiet):runs.append((i-begin)*.02)
                begin=None
        signal_ok=bool(np.all(np.isfinite(wave)) and peak<.99 and max(runs,default=0)<3.5)
        archive(dest);save(dest,{'cache_key':key,'audio_sha256':sha(wav),'narration':text,'seconds':duration,'cues':cues,'char_times':[boundary(i) for i in range(len(text)+1)],'recognized':recognized,'alignment_policy':ALIGN_POLICY,**comparison,'signal_ok':signal_ok,'words':words,'human_listening_performed':False});print('ALIGN_READY',u['id'],round(ratio,3),flush=True)

def assert_speech(root,units):
    accepted=read(root/'report/voice_review.json').get('units',{}) if (root/'report/voice_review.json').exists() else {};data={};errors=[]
    for u in units:
        uid=u['id'];a=read(root/'subtitle'/f'{uid}.json');wav=root/'voice'/f'{uid}.wav'
        if a.get('alignment_policy')!=ALIGN_POLICY or a['audio_sha256']!=sha(wav) or a['narration']!=u['narration']:errors.append('Stale alignment '+uid)
        if source_reading_flags(u['narration'],u.get('tts_input',u['narration']),[],[]):errors.append('Source and reading disagree '+uid)
        recognized=a.get('recognized')
        if (not isinstance(a.get('needs_speech_review'),bool) or not isinstance(recognized,str) or not recognized.strip()
                or (not a['needs_speech_review'] and source_reading_flags(u.get('tts_input',u['narration']),recognized,[],[]))):
            errors.append('Invalid automatic speech decision '+uid)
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
        _require(not source_reading_flags(u['narration'],u.get('tts_input',u['narration']),c['critical_phrases'],c['protected_terms']),'Source and reading disagree: '+uid)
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
