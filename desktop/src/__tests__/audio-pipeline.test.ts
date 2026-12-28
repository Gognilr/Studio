import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia, getActivePinia, disposePinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import AudioOnlyView from '../views/AudioOnlyView.vue';
import SpeakerSheet from '../views/SpeakerSheet.vue';
import LessonDesk from '../views/LessonDesk.vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { useVoiceDraftStore } from '../stores/voiceDraft';
import { usePreviewAudioStore } from '../stores/previewAudio';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

function syntheticWav() {
  // Test fixture: four seconds of synthetic mono square wave, not a speaker.
  const bytes = new Uint8Array(44 + 64000);
  const view = new DataView(bytes.buffer);
  const text = (at: number, s: string) => bytes.set(new TextEncoder().encode(s), at);
  text(0, 'RIFF');
  view.setUint32(4, bytes.length - 8, true);
  text(8, 'WAVEfmt ');
  view.setUint32(16, 16, true);
  view.setUint16(20, 1, true);
  view.setUint16(22, 1, true);
  view.setUint32(24, 8000, true);
  view.setUint32(28, 16000, true);
  view.setUint16(32, 2, true);
  view.setUint16(34, 16, true);
  text(36, 'data');
  view.setUint32(40, bytes.length - 44, true);
  for (let i = 44; i < bytes.length; i += 2) view.setInt16(i, i % 80 < 40 ? 1500 : -1500, true);
  return bytes;
}

function selectFixture() {
  const session = useImportSessionStore();
  session.speakers.push({
    id: 'test', name: '测试', grant:{scope:'delivery',keep_playback:true,expires_unix:null},speakerRev: 7, authorized: true, sampleDurationMs: 4000,
    noiseWarning: false, referenceText: '仅用于接口测试', role: '合成音',
  });
  session.selectedSpeakerId = 'test';
}

function lesson() {
  const session = useImportSessionStore();
  session.loadDemoDeck();
  const editor = useEditorStore();
  editor.loadDefaultDemo();
  editor.units[1]!.page = 1;
  editor.units[0]!.pause_after_ms = 0;
  selectFixture();
  const wrapper = mount(LessonDesk, { props: { mode: 'sample' } });
  const buttons = wrapper.findAll('.sample-guide-actions button');
  return { session, editor, wrapper, generate: buttons[1]!, play: buttons[2]! };
}

function previewReply(body: Record<string, unknown>) {
  const wav = syntheticWav();
  const b64 = btoa(Array.from(wav, n => String.fromCharCode(n)).join(''));
  return { ok: true, data: { ...body, duration_ms: 4000, needs_review: false,
    engine: 'synthetic-test', audio_data_url: 'data:audio/wav;base64,' + b64 } };
}

// App.vue awaits the singleton draft before a user can leave. A bare
// mounted view has no App guard; emulate it before replacing test Pinia/IPC.
async function finishVoiceView(view: {unmount():void}) {
  try {
    const draft=useVoiceDraftStore();
    expect(await draft.flush()).toBe(true);
    expect(draft.dirty).toBe(false);
  } finally {
    view.unmount();
  }
}

describe('Desktop audio user actions with mocked transport (not model acceptance)', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    invoke.mockReset();
  });
  afterEach(() => {
    const pinia=getActivePinia();if(pinia)disposePinia(pinia);
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    vi.restoreAllMocks();
  });

  it.each([
    ['STANDALONE_READING_MISMATCH','u0002',true],
    ['STANDALONE_STAGE_BLOCKED','u0002',false],
    ['STANDALONE_READING_MISMATCH','u0088',false],
    ['REVOKED','u0002',false],
  ])('only locates current structured reading failure: %s/%s',async(code,id,allowed)=>{
    selectFixture();const original='甲段。\n乙段。';let save:Record<string,unknown>|undefined, seq=0;
    invoke.mockImplementation((cmd,args)=>{
      if(cmd==='voice_draft_load')return {ok:true,draft_seq:0,data:{script:'',glossary:''}};
      if(cmd==='voice_draft_save'){save=args.req.body;return {ok:true,draft_seq:++seq,data:null};}
      if(cmd==='media_stage_audio')return {ok:false,error:{code,unit_id:id,message:'第 u0002 段转写与读音不一致，需核对讲稿或词表后重新生成，未导出。'}};
      if(cmd==='media_plan_audio')return {ok:true,data:['甲段。','乙段。'].map((n,i)=>({source_key:'test-key:'+n,id:'u000'+(i+1),narration:n,tts_input:n}))};
      throw new Error('unexpected '+cmd);
    });
    const view=mount(AudioOnlyView,{attachTo:document.body});try{
      await flushPromises();await view.get('#audio-script').setValue(original);await view.get('button.btn-primary').trigger('click');await flushPromises();
      const action=view.find('button[data-fix-reading]');expect(action.exists()).toBe(allowed);
      if(allowed){
        await action.trigger('click');await flushPromises();const target=view.get('#reading-u0002');
        expect(document.activeElement).toBe(target.element);expect(view.text()).toContain('整稿重新核验');
        await target.setValue('乙段替读。');expect(view.get<HTMLTextAreaElement>('#audio-script').element.value).toBe(original);
      }
      expect(save?.script).toBe(original);expect(invoke.mock.calls.filter(c=>c[0]==='media_stage_audio')).toHaveLength(1);
      expect(invoke.mock.calls.some(c=>c[0]==='media_review_staged_audio')).toBe(false);
    }finally{await finishVoiceView(view);}
  });

  it('independent failed speech is read-only diagnostic, not a stage or receipt', async () => {
    selectFixture();let seq=0;let token='';
    const original='丙段保存结果。',source='source-unique';
    invoke.mockImplementation((cmd,args)=>{
      if(cmd==='voice_draft_load')return {ok:true,draft_seq:0,data:{script:'',glossary:''}};
      if(cmd==='voice_draft_save')return {ok:true,draft_seq:++seq,data:null};
      if(cmd==='media_stage_audio'){token=args.req.body.diagnostic_token;return {ok:false,error:{code:'STANDALONE_READING_MISMATCH_DIAGNOSTIC',unit_id:'u0001',message:'机检失败'}};}
      if(cmd==='media_plan_audio')return {ok:true,data:[{id:'u0001',source_key:source,narration:original,tts_input:original}]};
      if(cmd==='media_review_staged_audio'){
        expect(args.req.body.token).toBe(token);
        if(args.req.body.action==='listen_diagnostic')return {ok:true,draft_seq:seq,data:{id:'u0001',source_key:source,original,reading:original,recognized:'頂斷保存結果',sha:'a'.repeat(64),expires_ms:Date.now()+60000,url:'data:audio/wav;base64,UklGRgAAAAA='}};
        expect(args.req.body.action).toBe('discard_diagnostic');return {ok:true,data:true};
      }
      throw new Error(cmd);
    });
    const view=mount(AudioOnlyView);
    await flushPromises();await view.get('#audio-script').setValue(original);
    await view.get('button.btn-primary').trigger('click');await flushPromises();
    const button=(name:string)=>view.findAll('button').find(b=>b.text()===name);
    await button('加载本次失败音频（仅诊断）')!.trigger('click');await flushPromises();
    expect(view.text()).toContain('頂斷保存結果');expect(view.find('audio').exists()).toBe(true);
    expect(button('确认导出 WAV 和 MP3')).toBeUndefined();expect(view.text()).not.toContain('已核听');
    await button('删除本次诊断音频')!.trigger('click');await flushPromises();expect(view.find('audio').exists()).toBe(false);
    expect(invoke.mock.calls.filter(([n])=>n==='media_review_staged_audio').map(([,a])=>a.req.body.action)).toEqual(['listen_diagnostic','discard_diagnostic']);
    await finishVoiceView(view);
  });

  it('settles the previous edited reading before the next fixture can receive its autosave', async () => {
    vi.useFakeTimers({toFake:['setTimeout','clearTimeout']});
    const firstPinia=getActivePinia()!;
    const trace:{fixture:string;cmd:string;seq?:number;body:unknown}[]=[];
    let fixture='first',seq=0;
    const original='甲段。\n乙段。';
    const next='  🍃第一句。\n\n'+'长段落。'.repeat(500)+' 尾句  ';
    invoke.mockImplementation((cmd,{req})=>{
      trace.push({fixture,cmd,seq:req.draft_seq,body:req.body});
      if(cmd==='voice_draft_load')return {ok:true,draft_seq:seq,data:{script:'',glossary:''}};
      if(cmd==='voice_draft_save')return {ok:true,draft_seq:++seq,data:null};
      if(cmd==='media_stage_audio')return {ok:false,error:{code:'STANDALONE_READING_MISMATCH',unit_id:'u0002',message:'虚构读法需核对'}};
      if(cmd==='media_plan_audio')return {ok:true,data:['甲段。','乙段。'].map((n,i)=>({source_key:'test-key:'+n,id:'u000'+(i+1),narration:n,tts_input:n}))};
      throw Error(cmd);
    });
    selectFixture();
    const old=mount(AudioOnlyView);
    let current:{unmount():void}|undefined;
    try{
      await flushPromises();
      await old.get('#audio-script').setValue(original);
      await old.get('button.btn-primary').trigger('click');await flushPromises();
      await old.get('#reading-u0002').setValue('乙段替读。');
      const oldStore=useVoiceDraftStore();
      expect(oldStore.dirty).toBe(true);
      await finishVoiceView(old); // fixture leaves the same surface with a pending debounce
      console.log('exit',JSON.stringify({dirty:oldStore.dirty,timers:vi.getTimerCount(),trace}));
      disposePinia(firstPinia);
      setActivePinia(createPinia());fixture='next';seq=0;selectFixture();
      const nextView=mount(AudioOnlyView);current=nextView;await flushPromises();
      await nextView.get('#audio-script').setValue(next);
      await nextView.get('#audio-glossary').setValue('MCP => M-C-P');
      await nextView.get('button.btn-primary').trigger('click');await flushPromises();
      await vi.advanceTimersByTimeAsync(300);
      const writes=trace.filter(t=>t.fixture==='next'&&t.cmd==='voice_draft_save');
      console.log('next-fixture-writes',JSON.stringify(writes.map(t=>({seq:t.seq,script:((t.body as {script:string}).script).slice(0,24),readings:(t.body as {readings?:unknown}).readings}))));
      expect(trace.filter(t=>t.fixture==='next'&&(t.cmd==='voice_draft_save'||t.cmd==='media_stage_audio')).map(t=>t.cmd)).toEqual(['voice_draft_save','media_stage_audio']);
      expect(writes).toEqual([{fixture:'next',cmd:'voice_draft_save',seq:0,body:{script:next,glossary:'MCP => M-C-P'}}]);
      expect(trace.filter(t=>t.fixture==='first'&&t.cmd==='voice_draft_save').at(-1)?.body).toEqual({script:original,glossary:'',readings:{'test-key:乙段。':'乙段替读。'}});
    }finally{
      current?.unmount();
      vi.clearAllTimers();
      vi.useRealTimers();
    }
  });

  it('requires a chosen file, reviewed transcript and explicit operator; sends real file bytes, not a duration', async () => {
    const session = useImportSessionStore();
    const sheet = mount(SpeakerSheet, { props: { triggerEl: null } });
    const tabs = sheet.findAll('.step-tabs button');
    await tabs[1]!.trigger('click');
    await sheet.get('#spk-name').setValue('合成音');
    const input = sheet.get('#spk-recording');
    const wav = syntheticWav();
    const file = new File([wav], 'test.wav', { type: 'audio/wav' });
    Object.defineProperty(input.element, 'files', { value: [file] });
    await input.trigger('change');
    await tabs[2]!.trigger('click');
    await sheet.get('#spk-ref').setValue('人工核对文字');
    await tabs[3]!.trigger('click');
    await sheet.get('#spk-operator').setValue('测试确认人');
    expect(sheet.get('button.btn-primary').attributes('disabled')).toBeDefined();
    await sheet.get('input[type=checkbox]').setValue(true);
    invoke.mockImplementationOnce((_cmd, { req }) => {
      const { input } = req.body;
      return { ok: true, data: { ...input, grant:req.body.grant, speaker_rev: 1, revoked: false,
        reference_duration_ms: 4000, reference_audio_sha256: 'b'.repeat(64) } };
    });
    await sheet.get('button.btn-primary').trigger('click');
    await flushPromises();
    expect(invoke.mock.calls[0]?.[0]).toBe('speaker_import');
    const payload = invoke.mock.calls[0]![1].req.body;
    expect(payload.input.reference_audio_bytes).toHaveLength(wav.length);
    expect(payload.input).not.toHaveProperty('reference_duration_ms');
    expect(payload.operator_confirmed).toBe(true);
    expect(session.canSynthesizeVoice).toBe(true);
    expect(session.selectedSpeaker?.speakerRev).toBe(1);
    sheet.unmount();
  });

  it('sends the original unabridged text and no fake result fields, and rejects an unbound success', async () => {
    selectFixture();
    invoke.mockResolvedValueOnce({ ok: true, draft_seq: 0, data: { script: '', glossary: '' } });
    const view = mount(AudioOnlyView);
    await flushPromises();
    expect(invoke.mock.calls[0]?.[0]).toBe('voice_draft_load');
    invoke.mockClear();
    const script = '  🍃第一句。\n\n' + '长段落。'.repeat(500) + ' 尾句  ';
    await view.get('#audio-script').setValue(script);
    await view.get('#audio-glossary').setValue('MCP => M-C-P');
    invoke.mockResolvedValueOnce({ok:true,draft_seq:1,data:null}).mockResolvedValueOnce({ ok: true, data: { verified: true, audio_sha256: 'pretend' } });
    await view.get('button.btn-primary').trigger('click');
    await vi.waitFor(() => expect(view.find('[role=alert]').exists()).toBe(true));
    expect(view.text()).not.toContain('已导出');
    expect(invoke.mock.calls.map(c=>c[0])).toEqual(['voice_draft_save','media_stage_audio']);
    expect(invoke.mock.calls[1]?.[1].req.body).toEqual({
      speaker_id: 'test', speaker_rev: 7, full_script: script, glossary: 'MCP => M-C-P',
      diagnostic_token:expect.stringMatching(/^[0-9a-f-]{36}$/),
    });
    invoke.mockRejectedValueOnce(new Error('IPC unavailable'));
    await view.get('button.btn-primary').trigger('click');
    await flushPromises();
    expect(view.text()).toContain('本机配音请求未完成');
    expect(view.get('button.btn-primary').attributes('disabled')).toBeUndefined();
    invoke.mockResolvedValueOnce({ ok: true, draft_seq: 1, data: null });
    expect(await useVoiceDraftStore().flush()).toBe(true);
    view.unmount();
  });

  it('publishes a page only after every unit matches, plays both, and invalidates on speaker changes', async () => {
    const { session, editor, wrapper, generate, play } = lesson();
    const playSpy = vi.spyOn(HTMLMediaElement.prototype, 'play').mockResolvedValue(undefined);
    invoke.mockImplementation((_cmd, { req }) => previewReply(req.body));
    await generate.trigger('click');
    await flushPromises();
    expect(invoke.mock.calls.length).toBeGreaterThanOrEqual(2);
    expect(invoke.mock.calls[0]?.[1].req.body).toMatchObject({ speaker_id: 'test', speaker_rev: 7, page: 1 });
    expect(session.slides[0]?.sampleGenerated).toBe(true);
    const samples = usePreviewAudioStore();
    expect(samples.auditionedPages).not.toContain(1);
    await play.trigger('click');
    await flushPromises();
    expect(playSpy).toHaveBeenCalled();
    await wrapper.get('audio.hidden-audio').trigger('ended');
    await vi.waitFor(() => expect(editor.selectedUnitId).toBe(editor.units[1]!.id));
    expect(playSpy).toHaveBeenCalledTimes(2);
    await wrapper.get('audio.hidden-audio').trigger('ended');
    expect(editor.isPlaying).toBe(false);
    expect(samples.auditionedPages).toContain(1);
    session.selectedSpeakerId = null;
    expect(samples.auditionedPages).toHaveLength(0);
    expect(session.slides[0]?.sampleGenerated).toBe(false);
    expect(editor.units[0]?.audioDataUrl).toBeUndefined();
    wrapper.unmount();
  });

  it('plays a generated second sentence alone without rewinding or advancing',async()=>{
    const {editor,wrapper}=lesson();
    vi.spyOn(HTMLMediaElement.prototype,'play').mockResolvedValue(undefined);
    invoke.mockImplementation((_cmd,{req})=>previewReply(req.body));
    const u=editor.units[1]!;
    editor.selectUnit(u.id);
    await usePreviewAudioStore().generateSampleUnit(u.id);
    expect(editor.units[0]!.audioDataUrl).toBeUndefined();
    const single=wrapper.findAll('button').find(b=>b.text()==='只听选中句')!;
    await single.trigger('click');await flushPromises();expect(editor.selectedUnitId).toBe(u.id);expect(editor.isPlaying).toBe(true);
    await wrapper.get('audio.hidden-audio').trigger('ended');expect(editor.isPlaying).toBe(false);expect(editor.selectedUnitId).toBe(u.id);
    wrapper.unmount();
  });

  it('keeps A until a real response for B is explicitly accepted and drops the comparison on revocation', async () => {
    const { session, wrapper, editor, generate } = lesson();
    invoke.mockImplementation((_cmd, { req }) => previewReply(req.body));
    await generate.trigger('click');
    await flushPromises();
    const current = editor.selectedUnit!;
    const oldSpeed = current.speed;
    const prior = current.audioDataUrl;
    const speed = oldSpeed === 1.2 ? 1.1 : 1.2;
    await wrapper.get('.sample-tune-box input[type=number]').setValue(String(speed));
    await wrapper.get('.tune-actions button').trigger('click');
    await flushPromises();
    expect(editor.pendingRedub?.activeTrack).toBe('B');
    expect(current.speed).toBe(oldSpeed);
    expect(current.audioDataUrl).toBe(prior);
    await wrapper.get('.ab-actions button').trigger('click');
    expect(editor.pendingRedub?.activeTrack).toBe('A');
    expect(wrapper.get('.ab-box audio').attributes('src')).toBe(prior);
    await wrapper.get('.ab-actions button.btn-primary').trigger('click');
    expect(current.speed).toBe(speed);
    expect(current.audioDataUrl).toBeTruthy();
    expect(editor.pendingRedub).toBeNull();
    await wrapper.get('.tune-actions button').trigger('click');
    await flushPromises();
    expect(editor.pendingRedub).not.toBeNull();
    invoke.mockResolvedValueOnce({ ok: true, data: 8 });
    await session.revokeSpeakerInBackend('test');
    expect(editor.pendingRedub).toBeNull();
    expect(current.audioDataUrl).toBeUndefined();
    wrapper.unmount();
  });

  it('never installs a partial page, a stale response after A→B→A, or an uncontrolled fallback voice', async () => {
    const { session, editor, wrapper, generate } = lesson();
    invoke.mockImplementationOnce((_cmd, { req }) => previewReply(req.body))
      .mockResolvedValueOnce({ ok: false, error: { message: '运行依赖缺失' } });
    await generate.trigger('click');
    await flushPromises();
    expect(wrapper.text()).toContain('运行依赖缺失');
    expect(editor.units[0]?.audioDataUrl).toBeUndefined();
    let finish!: () => void;
    invoke.mockImplementationOnce((_cmd, { req }) => new Promise(resolve => {
      finish = () => resolve(previewReply(req.body));
    }));
    await generate.trigger('click');
    session.selectedSpeakerId = null;
    session.selectedSpeakerId = 'test';
    finish();
    await flushPromises();
    expect(editor.units[0]?.audioDataUrl).toBeUndefined();
    expect(session.slides[0]?.sampleGenerated).not.toBe(true);
    wrapper.unmount();
  });

  it('keeps page preview synthesis alive across view unmount/remount and resumes state automatically', async () => {
    const { session, editor, wrapper, generate } = lesson();
    const resolvers: Array<() => void> = [];
    invoke.mockImplementation((_cmd, { req }) => new Promise(resolve => {
      resolvers.push(() => resolve(previewReply(req.body)));
    }));

    await generate.trigger('click');
    expect(wrapper.text()).toContain('正在合成第 1 页试听语音...');
    expect(generate.attributes('disabled')).toBeDefined();

    // 模拟切换到其他页面（卸载 LessonDesk）
    wrapper.unmount();

    // 重新切回预览样片页面（重新挂载 LessonDesk）：应自动接续“合成中”状态，禁用重复触发
    const remounted = mount(LessonDesk, { props: { mode: 'sample' } });
    const remountButtons = remounted.findAll('.sample-guide-actions button');
    expect(remounted.text()).toContain('正在合成第 1 页试听语音...');
    expect(remountButtons[0]?.text()).toContain('正在合成语音...');
    expect(remountButtons[1]?.attributes('disabled')).toBeDefined();

    // 即使在合成中再次点击，也不应重复发送 IPC 请求
    const callsBeforeClick = invoke.mock.calls.length;
    await remountButtons[1]!.trigger('click');
    expect(invoke.mock.calls.length).toBe(callsBeforeClick);

    // 第 1 段完成，触发第 2 段；再卸载并等待全部在后台完成
    resolvers.shift()?.();
    await flushPromises();
    remounted.unmount();

    resolvers.shift()?.();
    await flushPromises();

    // 合成在离开页面期间完成后，再次回到预览样片应直接显示已合成并可试听
    const returned = mount(LessonDesk, { props: { mode: 'sample' } });
    const returnedButtons = returned.findAll('.sample-guide-actions button');
    expect(session.slides[0]?.sampleGenerated).toBe(true);
    expect(editor.units[0]?.audioDataUrl).toBeTruthy();
    expect(editor.units[1]?.audioDataUrl).toBeTruthy();
    expect(returnedButtons[2]?.text()).toContain('试听当前页');
    expect(returnedButtons[2]?.attributes('disabled')).toBeUndefined();
    returned.unmount();
  });
  it('reports partial representative generation honestly and continues independent pages', async () => {
    const { session, editor, wrapper } = lesson();
    const sample = usePreviewAudioStore();
    // Use an exact three-page fixture with one unit each.
    session.slides = session.slides.slice(0, 3);
    editor.units = editor.units.slice(0, 3).map((u, i) => ({ ...u, page: i+1 }));
    session.slides.forEach(s => s.sampleGenerated = false);
    invoke.mockImplementation((_cmd, { req }) => req.body.page === 2
      ? { ok: false, error: { message: '模拟页2失败' } } : previewReply(req.body));
    expect(await sample.generateRepresentativeSamples()).toBe(false);
    expect(sample.batchResult).toEqual({ completed: [1,3], failed: [2], pending: [] });
    expect(sample.generatedPages).toEqual([1,3]);
    expect(sample.auditionedPages).toHaveLength(0);
    expect(sample.synthError).toContain('失败页 2');
    expect(editor.impactNotice).not.toContain('已完成样片验收');
    // Retry just the failed page, not the successful pages or a new batch.
    invoke.mockClear().mockImplementation((_cmd, { req }) => previewReply(req.body));
    expect(await sample.generateSamplePage(2)).toBe(true);
    expect(invoke.mock.calls.map(([, args]) => args.req.body.page)).toEqual([2]);
    expect(sample.batchResult).toEqual({ completed: [1,2,3], failed: [], pending: [] });
    expect(sample.generatedPages).toEqual([1,2,3]);
    expect(sample.auditionedPages).toHaveLength(0);
    expect(sample.synthError).not.toContain('失败页');
    wrapper.unmount();
  });

});
