"""S02 production comparison and receipt gates, deterministic ASR transcripts only.
Run with the pinned Windows Python. No inference, model loading, private media or mock pinyin.
"""
import hashlib, importlib.util, json, tempfile
from pathlib import Path

root=Path(__file__).resolve().parents[2]/'engines/TrainingVoiceOffline'

def load(name,p):
    spec=importlib.util.spec_from_file_location(name,root/p)
    m=importlib.util.module_from_spec(spec);spec.loader.exec_module(m);return m

e=load('speech_engine', 'app/speech_engine.py')
g=load('voice_receipt_guard','skill/training-voice-producer/scripts/receipt_guard.py')
digest=lambda b:hashlib.sha256(b).hexdigest()
prefix='请认真核对本次记录并根据现场情况检查设备运行状态确认每项操作均符合本次演练的要求。'
cases=[
 ('F1 exact recorded both failures','第二页第二句：等待六分钟。','第二頁第二句 等待6分鐘',[],[],True),
 ('F1 page Arabic source','第2页第二句：等待六分钟。','第二頁第二句 等待6分鐘',[],[],True),
 ('wrong long single number',prefix+'等待六分钟。',prefix+'等待八分钟。',[],[],False),
 ('wrong unit long',prefix+'等待六分钟。',prefix+'等待六秒。',[],[],False),
 ('unit shortened long',prefix+'等待六分钟。',prefix+'等待六分。',[],[],False),
 ('wrong percentage',prefix+'百分之六。',prefix+'百分之八。',[],[],False),
 ('missing percent',prefix+'6%。',prefix+'6。',[],[],False),
 ('wrong decimal',prefix+'6.2元。',prefix+'6.8元。',[],[],False),
 ('wrong amount',prefix+'60元。',prefix+'80元。',[],[],False),
 ('leading zero',prefix+'编号06。',prefix+'编号6。',[],[],False),
 ('identifier',prefix+'编号A6B。',prefix+'编号A6C。',[],[],False),
 ('unapproved literal number',prefix+'贵宾编号六。',prefix+'贵宾编号6。',[],[],False),
 ('negation missing',prefix+'不得启动。',prefix+'得启动。',[],[],False),
 ('negation changed',prefix+'不要启动。',prefix+'需要启动。',[],[],False),
 ('critical exact unchanged',prefix+'等待六分钟。',prefix+'等待6分鐘。',['等待六分钟'],[],False),
 ('protected phrase',prefix+'核对设备。',prefix+'核对装备。',[],['设备'],False),
 ('same ambiguous literal',prefix+'编号06，金额6.2元。',prefix+'编号06，金额6.2元。',[],[],True),
]
with tempfile.TemporaryDirectory(prefix='studio-asr-compare-') as t:
    d=Path(t)
    for sub in ['voice','subtitle','report']: (d/sub).mkdir()
    wav=d/'voice/u1.wav';wav.write_bytes(b'explicit synthetic receipt fixture; not playable')
    profile=dict(speaker_id='fictional',voice_consent=True,gpt_sovits_root=str(d),
                 references=dict(neutral=dict(file=str(d/'ref'),prompt_text='虚构测试',sha256=digest(b'ref'))))
    (d/'ref').write_bytes(b'ref')
    (d/'a').write_bytes(b'a');(d/'b').write_bytes(b'b')
    profile['model_paths']=dict(t2s='a',vits='b')
    for name,expected,recognized,critical,protected,allow in cases:
        u=dict(id='u1',narration=expected,tts_input=expected)
        course=dict(protected_terms=protected,critical_phrases=critical)
        evidence=e.speech_comparison(expected,recognized,critical,protected)
        assert evidence['needs_speech_review'] is not allow,(name,evidence)
        if name=='F1 exact recorded both failures':
            assert evidence['raw_phoneme_ratio']==10/11 and evidence['phoneme_ratio']==1
            assert evidence['numeric_equivalences'] and not evidence['critical_flags']
        if name=='wrong long single number':
            assert evidence['phoneme_ratio']>=.95 and 'numeric_or_unit_mismatch' in evidence['critical_flags']
        ref=profile['references']['neutral']
        req=dict(text=expected,text_lang='all_zh',ref_audio_path=ref['file'],aux_ref_audio_paths=[],prompt_text=ref['prompt_text'],prompt_lang='all_zh',text_split_method='cut0',batch_size=1,speed_factor=.98,seed=42,top_k=15,top_p=.95,temperature=.85,parallel_infer=True,use_cuda_graph=False,use_flash_attention=False,fragment_interval=.15)
        voice=dict(req=req,refs=[ref['sha256'],None],speaker='fictional',weights=[digest(b'a'),digest(b'b')],process='mono activeRMS-21 peak-2 head100ms tail220ms fade3ms')
        e.save(wav.with_suffix('.json'),dict(cache_key=digest(json.dumps(voice,sort_keys=True).encode()),sha256=e.sha(wav),speaker_id='fictional',reference='neutral'))
        receipt=dict(cache_key=digest(wav.read_bytes()+json.dumps(e.alignment_inputs(u,course),ensure_ascii=False).encode()),alignment_policy=e.ALIGN_POLICY,narration=expected,recognized=recognized,signal_ok=True,audio_sha256=e.sha(wav),**evidence)
        dest=d/'subtitle/u1.json';e.save(dest,receipt)
        g.verify(d,course,profile,[u])
        try:e.assert_speech(d,[u])
        except ValueError:
            assert not allow,name
        else:assert allow,name
        assert e.read(dest)['recognized']==recognized and e.read(dest)['narration']==expected
        print(json.dumps(dict(case=name,allow=allow,**evidence),ensure_ascii=True))
        # No old passed or failed alignment can be replayed into the migrated guard.
        old=dict(receipt,cache_key=digest(wav.read_bytes()+json.dumps(e.alignment_inputs(u,course)[:-1],ensure_ascii=False).encode()))
        old.pop('alignment_policy');e.save(dest,old)
        for check in [lambda:g.verify(d,course,profile,[u]),lambda:e.assert_speech(d,[u])]:
            try:check()
            except ValueError:pass
            else:raise AssertionError('old receipt accepted '+name)
print('PASS',len(cases),'production-comparison cases, independent provenance, and old receipts rejected')
