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
# (source, sent reading, recognized): original 17 always retain their original source.
directed=[
 ('R05-01','温度为六度。','温度为负六度。',False),
 ('R05-02','电流为6安培。','电流为6毫安培。',False),
 ('R05-03','扭矩为六牛米。','扭矩为六毫牛米。',False),
 ('R05-04',prefix+'本批次称量6公斤。',prefix+'本批次称量6吨。',False),
 ('R05-05',prefix+'目标浓度为六毫克。',prefix+'目标浓度为六微克。',False),
 ('R05-06',prefix+'温度为负六度。',prefix+'温度为六度。',False),
 ('R05-07',prefix+'温度为6°C。',prefix+'温度为6°F。',False),
 ('R05-08','等待6分钟。','等待八分钟。',True),
 ('R05-09','无需关闭。','需要关闭。',True),
 ('R05-10','等待6分钟。','等待八分钟。',False),
]
# Original independent R05/R06 inputs. Preserve per-role provenance even when
# the sent and recognized strings agree, or the raw score rounds to 1.
boundaries=[
 ('流量为6升/秒。','流量为6升/分。','numeric_or_unit_mismatch'),
 ('上限为6毫克/升。','上限为6毫克/毫升。','numeric_or_unit_mismatch'),
 ('甲泵不得启动，乙泵可以启动。','乙泵不得启动，甲泵可以启动。','action_scope_mismatch'),
]
scoped={}
for i,(a,b,flag) in enumerate(boundaries):
    for suffix,lead,replaced in [('short','',False),('long',prefix,False),('reading','',True)]:
        tag=f'R2-03-{i+1}-{suffix}'
        directed.append((tag,lead+a,lead+b,replaced))
        scoped[tag]=flag
conditions=[
 ('甲泵故障时，备用泵可以启动。','乙泵故障时，备用泵可以启动。'),
 ('甲泵检修后，备用泵不得启动。','乙泵检修后，备用泵不得启动。'),
]
for i,(a,b) in enumerate(conditions,1):
    for suffix,lead,replaced in [('short','',False),('long',prefix,False),('reading','',True)]:
        tag=f'R2-03-condition-{i}-{suffix}'
        directed.append((tag,lead+a,lead+b,replaced))
        scoped[tag]='action_scope_mismatch'
unproven=[
 ('甲泵检修过程中，备用泵不得启动。','乙泵检修过程中，备用泵不得启动。'),
 ('备用泵可以启动，且甲泵完成验收。','备用泵可以启动，且乙泵完成验收。'),
 ('甲泵检修中，备用泵不得启动。','乙泵检修中，备用泵不得启动。'),
 ('甲泵发生泄漏，备用泵不得启动。','乙泵发生泄漏，备用泵不得启动。')
]
for i,(a,b) in enumerate(unproven,1):
    for suffix,lead,replaced in [('short','',False),('long',prefix,False),('reading','',True)]:
        tag=f'R2-03-unproven-{i}-{suffix}'
        directed.append((tag,lead+a,lead+b,replaced))
        scoped[tag]='action_scope_mismatch'
sources={n:s for n,s,r,both in directed}
cases.extend((n,r if both else s,r,[],[],False) for n,s,r,both in directed)
controls=[
 ('先阅读手册，备用通道可以开启。','先阅读首册，备用通道可以开启。'),
 ('等待一分钟，备用泵可以启动。','等待1分钟，备用泵可以启动。'),
 ('甲泵检修过程中，备用泵不得启动。','甲泵检修过程中，备用泵不得启动。')
]
for i,(a,b) in enumerate(controls,1):
    tag=f'R2-03-control-{i}-long'
    sources[tag]=prefix+a
    cases.append((tag,prefix+a,prefix+b,[],[],True))
    tag=f'R2-03-control-{i}-reading'
    sources[tag]=a
    cases.append((tag,b,b,[],[],True))
# The existing, narrowly scoped human-listening diagnosis must remain a
# machine refusal, with only the original explicit page-label flag.
cases.append(('F1 pending exact page homophone','第一页第二句：等待六分钟。',
              '第一夜第二句 等待六分鐘',[],[],False))
scoped['F1 pending exact page homophone']='numeric_or_unit_mismatch'
spec=json.loads((root.parents[1]/'crates/media/src/reading-policy.json').read_text(encoding='utf8'))
assert e._FACT_NUMBER.pattern==spec['number'] and e._FACT_NEG.pattern==spec['negative']
for attr,field in [('_CLAUSE_BREAK','clauseBreak'),('_SENTENCE_BREAK','sentenceBreak'),('_ORDINARY_CLAUSE','ordinaryClause'),
                   ('_READY_CLAUSE','readyClause'),('_PAGE_HEADING','pageHeading'),('_SECTION_LABEL','sectionLabel'),('_ACTION','action'),('_QUANTITY_CONTEXT','quantityContext')]:
    assert getattr(e,attr).pattern==spec[field],field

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
        original=sources.get(name,expected)
        u=dict(id='u1',narration=original,tts_input=expected)
        course=dict(protected_terms=protected,critical_phrases=critical)
        evidence=e.speech_comparison(expected,recognized,critical,protected,original)
        assert evidence['needs_speech_review'] is not allow,(name,evidence)
        if name in scoped:
            assert scoped[name] in evidence['critical_flags'],(name,evidence)
            assert evidence['needs_speech_review'] is True
        if name=='F1 pending exact page homophone':
            assert evidence['raw_phoneme_ratio']==evidence['phoneme_ratio']==1
            assert evidence['critical_flags']==['numeric_or_unit_mismatch']
        if name=='F1 exact recorded both failures':
            assert evidence['raw_phoneme_ratio']==10/11 and evidence['phoneme_ratio']==1
            assert evidence['numeric_equivalences'] and not evidence['critical_flags']
        if name=='wrong long single number':
            assert evidence['phoneme_ratio']>=.95 and 'numeric_or_unit_mismatch' in evidence['critical_flags']
        ref=profile['references']['neutral']
        req=dict(text=expected,text_lang='all_zh',ref_audio_path=ref['file'],aux_ref_audio_paths=[],prompt_text=ref['prompt_text'],prompt_lang='all_zh',text_split_method='cut0',batch_size=1,speed_factor=.98,seed=42,top_k=15,top_p=.95,temperature=.85,parallel_infer=True,use_cuda_graph=False,use_flash_attention=False,fragment_interval=.15)
        voice=dict(req=req,refs=[ref['sha256'],None],speaker='fictional',weights=[digest(b'a'),digest(b'b')],process='mono activeRMS-21 peak-2 head100ms tail220ms fade3ms')
        e.save(wav.with_suffix('.json'),dict(cache_key=digest(json.dumps(voice,sort_keys=True).encode()),sha256=e.sha(wav),speaker_id='fictional',reference='neutral'))
        receipt=dict(cache_key=digest(wav.read_bytes()+json.dumps(e.alignment_inputs(u,course),ensure_ascii=False).encode()),alignment_policy=e.ALIGN_POLICY,narration=original,recognized=recognized,signal_ok=True,audio_sha256=e.sha(wav),**evidence)
        dest=d/'subtitle/u1.json';e.save(dest,receipt)
        g.verify(d,course,profile,[u])
        receipt_checks=['current_guard_verified']
        # A current-looking source hash alone cannot authorize altered quality results.
        forged=dict(receipt,needs_speech_review=not evidence['needs_speech_review'])
        e.save(dest,forged)
        try:g.verify(d,course,profile,[u])
        except ValueError:receipt_checks.append('forged_guard_refused')
        else:raise AssertionError('altered review flag accepted '+name)
        if name in scoped:
            try:e.assert_speech(d,[u])
            except ValueError:receipt_checks.append('forged_delivery_refused')
            else:raise AssertionError('altered review flag directly accepted '+name)
        e.save(dest,receipt)
        try:e.assert_speech(d,[u])
        except ValueError:
            assert not allow,name
        else:assert allow,name
        receipt_checks.append('current_delivery_matches_decision')
        assert e.read(dest)['recognized']==recognized and e.read(dest)['narration']==original
        receipt_checks.append('current_provenance_verified')
        # No old passed or failed alignment can be replayed into the migrated guard.
        old=dict(receipt,cache_key=digest(wav.read_bytes()+json.dumps(e.alignment_inputs(u,course)[:-1],ensure_ascii=False).encode()))
        old['alignment_policy']='studio-align-v2/bounded-counts'
        old['cache_key']=digest(wav.read_bytes()+json.dumps(e.alignment_inputs(u,course)[:-1]+[old['alignment_policy']],ensure_ascii=False).encode())
        e.save(dest,old)
        for layer,check in [('guard',lambda:g.verify(d,course,profile,[u])),
                            ('delivery',lambda:e.assert_speech(d,[u]))]:
            try:check()
            except ValueError:receipt_checks.append('v2_'+layer+'_refused')
            else:raise AssertionError('v2 receipt accepted '+name)
        old['alignment_policy']='studio-align-v3/source-reading-transcript'
        old['cache_key']=digest(wav.read_bytes()+json.dumps(e.alignment_inputs(u,course)[:-1]+[old['alignment_policy']],ensure_ascii=False).encode())
        e.save(dest,old)
        for layer,check in [('guard',lambda:g.verify(d,course,profile,[u])),
                            ('delivery',lambda:e.assert_speech(d,[u]))]:
            try:check()
            except ValueError:receipt_checks.append('v3_'+layer+'_refused')
            else:raise AssertionError('v3 receipt accepted '+name)
        old['alignment_policy']='studio-align-v4/scoped-facts'
        old['cache_key']=digest(wav.read_bytes()+json.dumps(e.alignment_inputs(u,course)[:-1]+[old['alignment_policy']],ensure_ascii=False).encode())
        e.save(dest,old)
        for layer,check in [('guard',lambda:g.verify(d,course,profile,[u])),
                            ('delivery',lambda:e.assert_speech(d,[u]))]:
            try:check()
            except ValueError:receipt_checks.append('v4_'+layer+'_refused')
            else:raise AssertionError('v4 receipt accepted '+name)
        old['alignment_policy']='studio-align-v5/condition-scopes'
        old['cache_key']=digest(wav.read_bytes()+json.dumps(e.alignment_inputs(u,course)[:-1]+[old['alignment_policy']],ensure_ascii=False).encode())
        e.save(dest,old)
        for layer,check in [('guard',lambda:g.verify(d,course,profile,[u])),
                            ('delivery',lambda:e.assert_speech(d,[u]))]:
            try:check()
            except ValueError:receipt_checks.append('v5_'+layer+'_refused')
            else:raise AssertionError('v5 receipt accepted '+name)
        old.pop('alignment_policy')
        old['cache_key']=digest(wav.read_bytes()+json.dumps(e.alignment_inputs(u,course)[:-1],ensure_ascii=False).encode())
        e.save(dest,old)
        for layer,check in [('guard',lambda:g.verify(d,course,profile,[u])),
                            ('delivery',lambda:e.assert_speech(d,[u]))]:
            try:check()
            except ValueError:receipt_checks.append('unstamped_'+layer+'_refused')
            else:raise AssertionError('old receipt accepted '+name)
        # Emit a case only after comparison, current receipt, altered flag and
        # all outdated cache/receipt assertions have actually executed.
        print(json.dumps(dict(case=name,allow=allow,receipt_checks=receipt_checks,**evidence),
                         ensure_ascii=True))
# Same fixture consumed by the Rust planner and the editor. Only compare facts
# here: benign alternate pronunciation is not a claim of a real ASR pass.
cross=json.loads((root.parents[1]/'crates/media/tests/fixtures/reading-boundaries.json').read_text(encoding='utf8'))
for index,(original,reading,allowed) in enumerate(cross,1):
    flags=e.source_reading_flags(original,reading,[],[])
    assert (not flags)==allowed,(original,reading,flags)
    print(json.dumps(dict(cross_case=f'R2-03-cross-{index:02}',original=original,
                          reading=reading,allow=not flags,critical_flags=flags),
                     ensure_ascii=True))
print('PASS',len(cross),'cross-layer scoped fact pairs')
print('PASS',len(cases),'production-comparison cases, independent provenance, and old receipts rejected')
