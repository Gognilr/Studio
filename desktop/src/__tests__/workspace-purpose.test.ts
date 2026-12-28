import { mount, flushPromises } from '@vue/test-utils';
import { createPinia, disposePinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { useImportSessionStore } from '../stores/session';
import AudioOnlyView from '../views/AudioOnlyView.vue';
import ProductionView from '../views/ProductionView.vue';
import SpeakerSheet from '../views/SpeakerSheet.vue';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));
let pinia:ReturnType<typeof createPinia>;
const row = (scope:string,rev=1,expires:number|null=null) => ({
  id:scope,display_name:'虚构讲师 '+scope,speaker_rev:rev,revoked:false,
  operator_attested_by:'TEST_ONLY',reference_duration_ms:4000,grant:{scope,keep_playback:false,expires_unix:expires},
});
const ok = (data:unknown) => ({ok:true,data});
beforeEach(()=>{vi.stubGlobal('__TAURI_INTERNALS__',{});pinia=createPinia();setActivePinia(pinia);invoke.mockReset();});
afterEach(()=>{disposePinia(pinia);vi.unstubAllGlobals();vi.useRealTimers();});

it.each([
  ['none',false,false,false],['audition',true,false,false],['production',true,true,false],['delivery',true,true,true],
  ['expired',false,false,false],['revoked',false,false,false],
] as const)('shows the production action only for current purpose: %s',async(kind,a,p,d)=>{
  const s=useImportSessionStore();
  const item=row(kind==='expired'||kind==='revoked'?'delivery':kind,1,kind==='expired'?1:null);
  invoke.mockResolvedValue(ok(kind==='none'?[]:[{...item,revoked:kind==='revoked'}]));
  await s.refreshSpeakers();s.selectSpeaker(item.id);
  expect([s.canSynthesizeVoice,s.canProduceVoice,s.canDeliverVoice]).toEqual([a,p,d]);
  const view=mount(ProductionView);
  try{
    const lamp=view.findAll('.lamp-card').find(c=>c.text().includes('讲师制作用途授权'))!;
    expect(lamp.classes().includes('is-ok')).toBe(p);
    const repair=view.findAll('button').find(b=>b.text().startsWith('改选或登记'));
    expect(!!repair).toBe(!p);
    if(repair){await repair.trigger('click');expect(view.emitted('openSpeaker')).toHaveLength(1);}
    expect(view.findAll('button').some(b=>b.text()==='开始全课制作')).toBe(p);
  }finally{view.unmount();}
});

it('offers only fitting known choices in the corrective picker; cancellation keeps current choice',async()=>{
  const s=useImportSessionStore();invoke.mockResolvedValue(ok(['audition','production','delivery'].map(x=>row(x))));
  await s.refreshSpeakers();s.selectSpeaker('audition');
  for(const purpose of ['production','delivery'] as const){
    const picker=mount(SpeakerSheet,{props:{triggerEl:null,purpose}});
    try{
      expect(picker.findAll('.speaker-actions button:disabled')).toHaveLength(purpose==='delivery'?2:1);
      await picker.get('[aria-label="关闭声音中心"]').trigger('click');
      expect(s.selectedSpeakerId).toBe('audition');expect(invoke.mock.calls.some(c=>c[0]==='speaker_import')).toBe(false);
    }finally{picker.unmount();}
  }
});

it('late catalog reply and revision replacement do not restore an old workspace choice', async()=>{
  const s=useImportSessionStore();invoke.mockResolvedValueOnce(ok([row('delivery')]));
  await s.refreshSpeakers();s.selectSpeaker('delivery');
  let finish!:(r:unknown)=>void;
  invoke.mockReturnValueOnce(new Promise(r=>finish=r));
  const pending=s.refreshSpeakers();s.enterVoiceOnlyMode();finish(ok([row('production')]));await pending;
  expect(s.selectedSpeakerId).toBeNull();s.selectSpeaker('delivery');expect(s.canDeliverVoice).toBe(true);
  s.resetProject();invoke.mockResolvedValueOnce(ok([row('delivery',2)]));await s.refreshSpeakers();
  s.enterVoiceOnlyMode();await flushPromises();expect(s.selectedSpeakerId).toBeNull();expect(s.canDeliverVoice).toBe(false);
});


it('discarded late standalone stage never appears as a candidate or a reviewed course',async()=>{
  const s=useImportSessionStore();
  let release!:(x:unknown)=>void;
  invoke.mockImplementation(async (cmd:string)=>{
    if(cmd==='speaker_list')return ok([row('delivery'),row('audition')]);
    if(cmd==='voice_draft_load')return {...ok({script:'独立测试稿',glossary:''}),draft_seq:1};
    if(cmd==='media_stage_audio')return new Promise(r=>release=r);
    if(cmd==='media_review_staged_audio')return ok(true);
    throw Error('unexpected command '+cmd);
  });
  await s.refreshSpeakers();s.enterVoiceOnlyMode();s.selectSpeaker('delivery');
  const view=mount(AudioOnlyView);
  try{
    await flushPromises();await view.get('button.btn-primary').trigger('click');await flushPromises();
    expect(release).toBeTypeOf('function');
    const stageRequests=invoke.mock.calls.filter(c=>c[0]==='media_stage_audio');
    expect(stageRequests).toHaveLength(1);
    const diagnosticToken=stageRequests[0]![1].req.body.diagnostic_token;
    expect(diagnosticToken).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i);
    const reviewActions=()=>invoke.mock.calls.filter(c=>c[0]==='media_review_staged_audio').map(c=>c[1].req.body);
    s.selectSpeaker('audition');
    // First cancellation occurs before the outstanding staging IPC resolves.
    // The native tombstone covers a stage that has not registered its nonce yet.
    expect(reviewActions()).toEqual([{action:'discard_diagnostic',token:diagnosticToken}]);
    release(ok({token:'synthetic-stage',segments:[],heard:[]}));
    await flushPromises();
    expect(view.find('.review-stage').exists()).toBe(false);
    expect(view.get('button.btn-primary').attributes('disabled')).toBeDefined();
    expect(view.get<HTMLTextAreaElement>('#audio-script').element.value).toBe('独立测试稿');
    // Reassert idempotent diagnostic cancellation after the late reply, even
    // if the first asynchronous discard did not reach native state in time.
    // The late success stage has a different token and must be discarded once.
    // Exact actions prohibit any read/listen, hearing attestation, or publish.
    expect(reviewActions()).toEqual([
      {action:'discard_diagnostic',token:diagnosticToken},
      {action:'discard_diagnostic',token:diagnosticToken},
      {action:'discard',token:'synthetic-stage'},
    ]);
    expect(view.find('[aria-label="独立配音仅诊断"]').exists()).toBe(false);
    expect(view.find('audio').exists()).toBe(false);
    expect(view.text()).not.toContain('已核听');
    expect(view.text()).not.toContain('已导出');
    expect(invoke.mock.calls.map(c=>c[0])).not.toContain('media_publish_staged_audio');
  }finally{view.unmount();}
});


it('a verified old-playback binding is not an active production or delivery choice', async()=>{
  const s=useImportSessionStore();
  s.restoreProject({
    project:{id:'read-only-fixture',title:'虚构课',root_ref:'projects/read-only-fixture',source_sha:'a'.repeat(64),active_rev:1,last_good_rev:null,last_step:'intake',last_unit:null,updated_at:'2026-01-01',archived_at:null},
    read_only:false,
    draft:{schema_version:1,title:'虚构课',audience:'',source_sha256:'a'.repeat(64),page_count:0,chapters:[],core_items:[],critical_phrases:[],protected_terms:[],units:[]},
    workspace:{speaker_id:'historic-owner',speaker_rev:1,source_slug:null,last_unit:null,last_step:'intake',teaching_style:'practical',reviewed_ids:[],annotations:[]},deck:null,
  });
  invoke.mockResolvedValueOnce(ok(true));await s.inspectHistoricPlayback();
  const view=mount(ProductionView);
  try{
    expect(view.text()).toContain('旧片仅可回放，不能制作新课');
    expect([s.canSynthesizeVoice,s.canProduceVoice,s.canDeliverVoice]).toEqual([false,false,false]);
    s.enterVoiceOnlyMode();expect(s.historicPlayback).toBeNull();expect(s.selectedSpeakerId).toBeNull();
    expect(invoke.mock.calls.map(c=>c[0])).toEqual(['speaker_playback_permission']);
  }finally{view.unmount();}
});
