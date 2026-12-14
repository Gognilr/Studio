"""Portable local speech workflow, intentionally no avatar, PPT or video generation."""
from pathlib import Path
import argparse,os,sys,json,hashlib,subprocess,shutil,socket
if hasattr(sys.stdout,'reconfigure'):sys.stdout.reconfigure(encoding='utf-8')
if hasattr(sys.stderr,'reconfigure'):sys.stderr.reconfigure(encoding='utf-8')
ROOT=Path(__file__).resolve().parents[1]
sys.path.insert(0,str(Path(__file__).resolve().parent))
os.environ.update(HF_HUB_OFFLINE='1',TRANSFORMERS_OFFLINE='1',TOKENIZERS_PARALLELISM='false',NLTK_DATA=str(ROOT/'runtime/nltk_data'))
os.environ['PATH']=str(ROOT/'runtime/ffmpeg/bin')+os.pathsep+os.environ.get('PATH','')
os.environ['HF_HOME']=str(ROOT/'runtime/cache');os.environ['TORCH_HOME']=str(ROOT/'runtime/cache/torch')
os.environ['FTLANG_CACHE']=str(ROOT/'runtime/GPT-SoVITS/GPT_SoVITS/pretrained_models/fast_langdetect')
from speech_engine import read,save,sha,run

def network_disabled(*args,**kwargs):raise RuntimeError('Offline audio package: network connection is disabled')
# Reject Python socket connections even if a dependency tries to fetch a missing asset.
socket.socket.connect=network_disabled;socket.socket.connect_ex=network_disabled;socket.create_connection=network_disabled

def _require(cond,msg):
    if not cond:raise ValueError(msg)

def environment():
    return {'python':str(ROOT/'runtime/python/python.exe'),'ffmpeg':str(ROOT/'runtime/ffmpeg/bin/ffmpeg.exe'),'ffprobe':str(ROOT/'runtime/ffmpeg/bin/ffprobe.exe'),'gpt_sovits_root':str(ROOT/'runtime/GPT-SoVITS'),'asr_root':str(ROOT/'runtime/asr_models'),'nltk_data':str(ROOT/'runtime/nltk_data'),'voice_threads':4,'auxiliary_reference':'neutral'}
def selftest():
    import torch,numpy,soundfile,scipy,PIL,pypinyin,faster_whisper,nltk
    from transformers import AutoTokenizer,AutoModelForMaskedLM,HubertModel
    p=environment();base=Path(p['gpt_sovits_root']);pre=base/'GPT_SoVITS/pretrained_models'
    required=[ROOT/'runtime/python/python312.dll',pre/'gsv-v2final-pretrained/s1bert25hz-5kh-longer-epoch=12-step=369668.ckpt',pre/'gsv-v2final-pretrained/s2G2333k.pth',base/'GPT_SoVITS/text/G2PWModel/g2pW.onnx',pre/'chinese-roberta-wwm-ext-large/model.safetensors',pre/'chinese-hubert-base/model.safetensors']
    _require(all(f.exists() for f in required),'Offline model file missing')
    AutoTokenizer.from_pretrained(str(pre/'chinese-roberta-wwm-ext-large'),local_files_only=True)
    faster_whisper.WhisperModel('small',device='cpu',compute_type='int8',cpu_threads=2,download_root=p['asr_root'],local_files_only=True)
    run([p['ffmpeg'],'-version']);_require(torch.version.cuda is None,'Expected CPU-only torch build')
    modules=[torch,numpy,soundfile,scipy,PIL,pypinyin,faster_whisper,nltk]
    _require(Path(sys.base_prefix).resolve()==(ROOT/'runtime/python').resolve(),'Must run with bundled Python')
    _require(all(Path(m.__file__).resolve().is_relative_to(ROOT/'runtime/python') for m in modules),'Library leaked from host Python')
    report={'status':'PASSED','root':str(ROOT),'base_prefix':sys.base_prefix,'python':sys.version,'torch':torch.__version__,'device':'cpu','network_socket_connections':'blocked','models_local':True,'modules_from_bundle':True,'downloads':0}
    save(ROOT/'selftest_result.json',report);print(json.dumps(report,ensure_ascii=False))

def enrol(manifest,out,speaker_id,consented):
    import numpy as np,soundfile as sf
    from faster_whisper import WhisperModel
    _require(consented,'Voice owner or authorized user must confirm use of the submitted recordings')
    entries=read(manifest);entries=entries['recordings'] if isinstance(entries,dict) else entries
    out=Path(out).resolve();_require(not out.exists() or not any(out.iterdir()),'Choose a new speaker directory')
    out.mkdir(parents=True,exist_ok=True);(out/'references').mkdir();p=environment();refs={};asr=None
    for entry in entries:
        rid=entry['id'];_require(rid in ['neutral','explanation','question','emphasis','closing','terms'] and rid not in refs,'Invalid or duplicate reference role: '+str(rid))
        source=Path(entry['file']).resolve();_require(source.is_file(),'Missing recording file: '+str(source));raw=out/'references'/f'{rid}_original.wav'
        args=[p['ffmpeg'],'-v','error','-i',source]
        if 'start' in entry:args+=['-ss',entry['start']]
        if 'end' in entry:args+=['-t',entry['end']-entry.get('start',0)]
        args+=['-vn','-ac','1','-ar','32000','-y',raw];run(args)
        wave,sr=sf.read(raw,dtype='float32');text=entry.get('text');confirmed=entry.get('text_confirmed',False)
        if not 3<=len(wave)/sr<=10 or not text:
            if asr is None:asr=WhisperModel('small',device='cpu',compute_type='int8',cpu_threads=2,download_root=p['asr_root'],local_files_only=True)
            from scipy.signal import resample_poly
            segments,_=asr.transcribe(resample_poly(wave,16000,sr).astype(np.float32),language='zh',beam_size=3,vad_filter=False)
            segs=list(segments)
            if len(wave)/sr>10:
                candidates=[s for s in segs if 3.2<=s.end-s.start<=9.5 and len(s.text.strip())>=8]
                if not candidates:raise ValueError('No complete 3–10 second sentence found in '+rid+'; WorkBuddy should select a complete phrase using ASR boundaries or request a shorter recording')
                s=candidates[0];wave=wave[max(0,round((s.start-.08)*sr)):min(len(wave),round((s.end+.12)*sr))];text=s.text.strip();confirmed=False
            elif not text:text=''.join(s.text for s in segs).strip();confirmed=False
        _require(3<=len(wave)/sr<=10 and text,'Reference length must be 3–10 seconds')
        _require(np.all(np.isfinite(wave)) and np.max(abs(wave))>1e-4,'No usable voice signal')
        active=wave[abs(wave)>10**(-45/20)];gain=min(10**(-22/20)/max(float(np.sqrt(np.mean(active**2))),1e-8),10**(-3/20)/max(float(np.max(abs(wave))),1e-8));wave*=gain
        target=out/'references'/f'{rid}.wav';sf.write(target,wave,sr,subtype='PCM_16');raw.unlink()
        refs[rid]={'file':f'references/{rid}.wav','prompt_text':text,'sha256':sha(target),'duration':len(wave)/sr,'text_reviewed':bool(confirmed),'source_sha256':sha(source)}
    _require('neutral' in refs,'Need at least one neutral reference')
    profile={'speaker_id':speaker_id,'voice_consent':True,'references':refs,'status':'READY' if all(v['text_reviewed'] for v in refs.values()) else 'REFERENCE_TEXT_REVIEW_PENDING'}
    save(out/'speaker.json',profile)
    (out/'核对录音文字.txt').write_text('\n\n'.join(k+'：'+v['prompt_text'] for k,v in refs.items())+'\n\n请对照录音确认文字；自动转写只作为草稿。',encoding='utf-8')
    print('SPEAKER_IMPORTED',out/'speaker.json',profile['status'])

def approve(speaker,rid,text):
    path=Path(speaker).resolve();p=read(path);v=p['references'][rid];_require(sha(path.parent/v['file'])==v['sha256'],'Reference audio hash mismatch: '+str(rid));v['prompt_text']=text;v['text_reviewed']=True
    p['status']='READY' if all(v['text_reviewed'] for v in p['references'].values()) else 'REFERENCE_TEXT_REVIEW_PENDING';save(path,p);print('REFERENCE_TEXT_CONFIRMED',rid)
def generate(speaker,script,out,ids=None):
    from speech_engine import voice,align
    speaker=Path(speaker).resolve();sp=read(speaker);_require(sp.get('status')=='READY' and sp.get('voice_consent') is True,'Confirm voice consent and reference transcript first')
    p=environment();p.update(speaker_id=sp['speaker_id'],voice_consent=sp['voice_consent'],references={k:dict(v,file=str(speaker.parent/v['file'])) for k,v in sp['references'].items()})
    out=Path(out).resolve();out.mkdir(parents=True,exist_ok=True)
    for d in ['voice','subtitle','report','output']:(out/d).mkdir(exist_ok=True)
    save(out/'profile.runtime.json',p);plan=read(script);units=plan['units']
    for u in units:
        if u.get('reference','neutral') not in p['references']:raise ValueError('Missing speaking context '+u['reference'])
        u.setdefault('tts_input',u['narration']);u.setdefault('pause_after',.4)
    c={'title':plan.get('title','培训配音'),'profile':str(out/'profile.runtime.json'),'units':units,'critical_phrases':plan.get('critical_phrases',[]),'protected_terms':plan.get('protected_terms',[])}
    save(out/'course.json',c);voice(out,ids);align(out,ids)
    print('SPEECH_GENERATED_PENDING_QC',out)
def export(out):
    import numpy as np,soundfile as sf
    from scipy.signal import resample_poly
    from speech_engine import assert_speech
    out=Path(out).resolve();c=read(out/'course.json');p=read(c['profile']);aligned=assert_speech(out,c['units']);dest=out/'output/完整配音.wav'
    with sf.SoundFile(dest,'w',samplerate=48000,channels=1,subtype='PCM_16') as f:
        for u in c['units']:
            wave,sr=sf.read(out/'voice'/f"{u['id']}.wav",dtype='float32');f.write(resample_poly(wave,48000,sr).astype(np.float32));f.write(np.zeros(round(u['pause_after']*48000),dtype='float32'))
    mp3=out/'output/完整配音.mp3';run([p['ffmpeg'],'-v','error','-i',dest,'-c:a','libmp3lame','-b:a','192k','-y',mp3]);run([p['ffmpeg'],'-v','error','-xerror','-i',mp3,'-f','null','-'])
    report={'status':'AUDIO_QC_PASSED','units':len(c['units']),'speaker_id':p['speaker_id'],'wav_sha256':sha(dest),'mp3_sha256':sha(mp3),'seconds':sf.info(dest).duration,'human_naturalness_acceptance_claimed':False,'network_socket_connections':'blocked','downloads':0}
    save(out/'report/audio_qc.json',report);(out/'output/讲稿.txt').write_text('\n\n'.join(u['narration'] for u in c['units']),encoding='utf-8');print('AUDIO_DELIVERED',dest,mp3)

def main():
    a=argparse.ArgumentParser();a.add_argument('command',choices=['selftest','enrol','approve','generate','export']);a.add_argument('--recordings');a.add_argument('--speaker');a.add_argument('--speaker-id');a.add_argument('--script');a.add_argument('--out');a.add_argument('--id');a.add_argument('--text');a.add_argument('--ids');a.add_argument('--consented',action='store_true');x=a.parse_args()
    if x.command=='selftest':selftest()
    elif x.command=='enrol':enrol(x.recordings,x.out,x.speaker_id,x.consented)
    elif x.command=='approve':approve(x.speaker,x.id,x.text)
    elif x.command=='generate':generate(x.speaker,x.script,x.out,x.ids)
    else:export(x.out)
if __name__=='__main__':main()
