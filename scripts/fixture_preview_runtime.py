#!/usr/bin/env python3
"""Test-only interpreter shim used by Rust integration tests in a new temp root.
Never imports a real TTS/ASR model. The production CLI, engine voice loop,
normalization and receipt verifier are used with a deterministic PCM fixture.
"""
import json, os, shutil, sys, types, wave
from pathlib import Path

cli_path = Path(sys.argv[sys.argv.index('utf8') + 1]).resolve()
root = cli_path.parents[1]
if not (root/'SYNTHETIC_FIXTURE_ONLY').is_file():
    raise SystemExit('Refusing non-fixture runtime')
sys.path.insert(0, str(cli_path.parent))
import cli, speech_engine
import numpy as np

def count(name):
    with (root/'counts').open('a',encoding='ascii') as f:
        f.write(name+'\n')
def fake_selftest(*,audition=False):
    assert audition and cli.socket.socket.connect is cli.network_disabled
    count('selftest')
    return dict(status='PASSED',root=str(root),base_prefix=str(root/'runtime/python'),
                device='cpu',models_local=True,modules_from_bundle=True,
                network_socket_connections='blocked',downloads=0)
def fake_enrol(manifest,out,speaker_id,consented,*,allow_transcription):
    assert consented and not allow_transcription
    count('enrol')
    entry=cli.read(manifest)['recordings'][0]
    d=Path(out);(d/'references').mkdir(parents=True)
    target=d/'references/neutral.wav';shutil.copyfile(entry['file'],target)
    checksum=cli.sha(target)
    cli.save(d/'speaker.json',dict(status='READY',voice_consent=True,speaker_id=speaker_id,
        references={'neutral':dict(file='references/neutral.wav',prompt_text=entry['text'],
                     text_reviewed=True,source_sha256=checksum,sha256=checksum)}))
    return {'metadata_sha256':cli.sha(d/'speaker.json'),'neutral_sha256':checksum}
def fail_asr(*a,**kw):
    count('ASR_UNEXPECTED')
    raise AssertionError('Audition must not generate alignment')
def save_wav(path,array,rate,subtype):
    assert subtype=='PCM_16'
    with wave.open(str(path),'wb') as f:
        f.setparams((1,2,rate,0,'NONE',''))
        f.writeframes(np.round(array*32767).astype('<i2').tobytes())
class Model:
    def __init__(self, cfg):
        count('TTS_load')
        self.configs=types.SimpleNamespace(t2s_weights_path='fake-t', vits_weights_path='fake-v')
    def run(self,request):
        count('inference')
        if request['text']=='阻塞。':
            import time;time.sleep(60)
        if request['text']=='崩溃。':
            os._exit(72)
        signal=np.tile(np.array([-1100,1100],dtype=np.int16),8000)
        yield 16000,signal
digest=speech_engine.sha
def fixture_sha(path):
    name=Path(path).name
    if name in ['fake-t','fake-v']:
        count('model_hash')
        return {'fake-t':'732f94e63b148066e24c7f9d2637f3374083e637635f07fbdb695dee20ddbe1f',
                'fake-v':'924fdccaa3c574bf139c25c9759aa1ed3b3f99e19a7c529ee996c2bc17663695'}[name]
    return digest(path)
def mod(name,**attrs):
    m=types.ModuleType(name);m.__dict__.update(attrs);sys.modules[name]=m
mod('soundfile',write=save_wav)
mod('torch',set_num_threads=lambda n: None)
mod('TTS_infer_pack')
mod('TTS_infer_pack.TTS',TTS=Model,TTS_Config=lambda x:x)
cli.selftest=fake_selftest;cli.enrol=fake_enrol
speech_engine.sha=fixture_sha;speech_engine.align=fail_asr
sys.argv=sys.argv[sys.argv.index(str(cli_path)):]
cli.main()
