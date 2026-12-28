"""Read-only provenance check for the shared v2 CPU speech pipeline. No inference."""
from pathlib import Path
import argparse
import hashlib
import json
import re

T2S = 'GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s1bert25hz-5kh-longer-epoch=12-step=369668.ckpt'
VITS = 'GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s2G2333k.pth'


def read(path):
    return path.read_text(encoding='utf-8-sig')


def digest(path):
    h = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(1024 * 1024), b''):
            h.update(block)
    return h.hexdigest()


def speaker_check(profile):
    if profile.get('voice_consent') is not True or not str(profile.get('speaker_id') or '').strip():
        raise ValueError('Missing speaker identity or consent')
    if 'enrolment' in profile:
        link = profile['enrolment']
        f = Path(link['speaker_file'])
        raw = f.read_bytes()
        sp = json.loads(raw.decode('utf-8-sig'))
        if (sp.get('status') != 'READY' or sp.get('voice_consent') is not True
                or sp.get('speaker_id') != profile['speaker_id']
                or hashlib.sha256(raw).hexdigest() != link['sha256']):
            raise ValueError('Speaker changed or consent missing. Check original speaker.json')
        refs = {k:dict(file=str((f.parent/v['file']).resolve()),prompt_text=v['prompt_text'],sha256=v['sha256'])
                for k,v in sp['references'].items() if v.get('text_reviewed') is True}
        if refs != profile['references'] or 'neutral' not in refs:
            raise ValueError('Speaker references do not match enrolment')


def verify_render(root, units, director):
    scenes = director['scenes']
    if [s['id'] for s in scenes] != [u['id'] for u in units]:
        raise ValueError('Scene order or membership changed, render full course')
    for scene in scenes:
        uid = scene['id']
        if scene.get('audio_sha256') != digest(root/'voice'/(uid+'.wav')):
            raise ValueError('Audio changed after rendering, render and review again: '+uid)


def verify(root, plan, profile, units, *, preview_hashes=None):
    """Validate only selected output units. Also catches TTS-only and dictionary edits."""
    speaker_check(profile)
    if not units:
        raise ValueError('No audio selected')
    weights = profile.get('model_paths', {})
    base = Path(profile['gpt_sovits_root'])
    hashes = preview_hashes if preview_hashes is not None else [digest(base / weights.get(k, fallback)) for k, fallback in [('t2s', T2S), ('vits', VITS)]]
    checked = set()
    seen = set()
    if preview_hashes is None:
        # Load only the adjacent build-pinned implementation; never a caller-selected module.
        import importlib.util
        spec=importlib.util.spec_from_file_location('studio_alignment',Path(__file__).resolve().parents[3]/'app/speech_engine.py')
        engine=importlib.util.module_from_spec(spec)
        spec.loader.exec_module(engine)
    for u in units:
        uid = u['id']
        if not re.fullmatch('[a-z0-9_-]+', uid) or uid in seen or re.fullmatch(r'con|nul|aux|prn|(?:com|lpt)[1-9]',uid):
            raise ValueError('Invalid or duplicate speech ID')
        seen.add(uid)
        key = u.get('reference','neutral')
        auxkey = u.get('auxiliary_reference',profile.get('auxiliary_reference','neutral'))
        refs = profile['references']
        ref = refs[key]
        aux = refs[auxkey] if auxkey != key and auxkey is not None else None
        for name in (key, auxkey):
            if name is None or name in checked:
                continue
            item = refs[name]
            if (item.get('text_reviewed',True) is not True or not item['prompt_text'].strip()
                    or digest(Path(item['file'])) != item['sha256']):
                raise ValueError('Invalid reference: '+name)
            checked.add(name)
        wav = root / 'voice' / (uid+'.wav')
        receipt = json.loads(read(wav.with_suffix('.json')))
        req = dict(text=u.get('tts_input', u['narration']),text_lang=u.get('text_lang','all_zh'),
                   ref_audio_path=ref['file'],aux_ref_audio_paths=[aux['file']] if aux else [],
                   prompt_text=ref['prompt_text'],prompt_lang='all_zh',text_split_method='cut0',batch_size=1,
                   speed_factor=u.get('speed',.98),seed=u.get('seed',42),top_k=15,
                   top_p=.95,temperature=u.get('temperature',.85),
                   parallel_infer=True,use_cuda_graph=False,use_flash_attention=False,fragment_interval=.15)
        source = dict(req=req,refs=[ref['sha256'],aux['sha256'] if aux else None],speaker=profile['speaker_id'],
                      weights=hashes,process='mono activeRMS-21 peak-2 head100ms tail220ms fade3ms')
        expected = hashlib.sha256(json.dumps(source,sort_keys=True).encode()).hexdigest()
        audio = wav.read_bytes()
        checksum = hashlib.sha256(audio).hexdigest()
        if (receipt.get('cache_key') != expected or receipt.get('sha256') != checksum
                or receipt.get('speaker_id') != profile['speaker_id'] or receipt.get('reference') != key):
            raise ValueError('Stale voice, regenerate and align: '+uid)
        if preview_hashes is not None:
            # Audition is never publishable: no invented word timing/ASR result.
            if (root/'subtitle'/(uid+'.json')).exists():
                raise ValueError('Unexpected alignment in preview-only workspace')
            continue
        aligned = json.loads(read(root/'subtitle'/(uid+'.json')))
        evidence=engine.speech_comparison(u.get('tts_input',u['narration']),aligned['recognized'],plan['critical_phrases'],plan['protected_terms'],u['narration'])
        if any(aligned.get(k)!=v for k,v in evidence.items()):
            raise ValueError('Speech comparison disagrees with original inputs: '+uid)
        inputs = [u['narration'],u.get('tts_input'),plan['protected_terms'],plan['critical_phrases'], engine.ALIGN_POLICY]
        expected = hashlib.sha256(audio+json.dumps(inputs,ensure_ascii=False).encode()).hexdigest()
        if (aligned.get('alignment_policy') != engine.ALIGN_POLICY
                or aligned.get('cache_key') != expected or aligned.get('audio_sha256') != checksum
                or aligned.get('narration') != u['narration']):
            raise ValueError('Stale alignment, realign: '+uid)


def audio_check(root, speaker, script, *, preview_hashes=None):
    """Compare the original caller inputs with the offline audio workspace before export."""
    sp, plan = [json.loads(read(f)) for f in (speaker, script)]
    c = json.loads(read(root/'course.json'))
    p = json.loads(read(root/'profile.runtime.json'))
    if {'bert','hubert'}.intersection(p.get('model_paths',{})):
        raise ValueError('Offline audio requires the original bundled BERT and HuBERT paths')
    if (Path(c['profile']).resolve() != (root/'profile.runtime.json').resolve()
            or sp.get('status') != 'READY' or sp.get('voice_consent') is not True
            or sp['speaker_id'] != p['speaker_id'] or 'neutral' not in sp['references']):
        raise ValueError('Speaker is not ready or has changed')
    references = {}
    for key, ref in sp['references'].items():
        file = (speaker.parent/ref['file']).resolve()
        if ref.get('text_reviewed') is not True or not file.is_relative_to(speaker.parent):
            raise ValueError('Unverified reference: '+key)
        references[key] = dict(ref, file=str(file))
    if references != p['references']:
        raise ValueError('Voice references changed, regenerate')
    for u in plan['units']:
        u.setdefault('tts_input', u['narration'])
        u.setdefault('pause_after', .4)
    if (plan.get('title','培训配音') != c['title']
            or any(c[k] != plan.get(k,[]) for k in ('units','critical_phrases','protected_terms'))):
        raise ValueError('Input script differs from workspace')
    verify(root,c,p,c['units'],preview_hashes=preview_hashes)
    print('AUDIO_PREVIEW_ONLY' if preview_hashes is not None else 'AUDIO_INPUTS_CURRENT', len(c['units']))


if __name__ == '__main__':
    parser = argparse.ArgumentParser()
    for name in ('out','speaker','script'):
        parser.add_argument('--'+name, required=True,type=Path)
    a = parser.parse_args()
    audio_check(a.out.resolve(),a.speaker.resolve(),a.script.resolve())
