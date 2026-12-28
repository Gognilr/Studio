import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import ProductionView from '../views/ProductionView.vue';
import ReviewView from '../views/ReviewView.vue';
import ExportSheet from '../views/ExportSheet.vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { useProductionStore } from '../stores/production';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({invoke:async (cmd:string,...args:unknown[])=>{
  const r=await invoke(cmd,...args);
  return cmd==='job_start' && r?.ok ? {...r,data:{...r.data,start_request_id:(args[0] as {req:{request_id:string}}).req.request_id}} : r;
}}));

const lock = { project_id: 'project-1', base_revision: 3, draft_seq: 9 };
const job = {
  job_id: 'j-1', project_id: lock.project_id, revision: lock.base_revision, kind: 'full_render',
  state: 'blocked', attempt: 1, last_seq: 1, error_code: 'FULL_RENDER_UNAVAILABLE',
};
const event = {
  v: 1, job_id: job.job_id, project_id: lock.project_id, revision: 3, seq: 1,
  stage: 'preflight', status: 'blocked', done: 0, total: 3, event: job.error_code,
};
const ack = (data: unknown) => ({ ok: true, data, revision: 3, draft_seq: 9 });

function realProject() {
  const editor = useEditorStore();
  editor.loadStressFixture(3);
  const session=useImportSessionStore();
  session.speakers=[{id:'fixture-speaker',name:'虚构讲师',role:'虚构',authorized:true,referenceText:'虚构参考句',noiseWarning:false,sampleDurationMs:4000,grant:{scope:'delivery',keep_playback:true,expires_unix:null},speakerRev:1}];
  session.selectedSpeakerId='fixture-speaker';
  editor.saveState='saved';
  for (const unit of editor.units) unit.reviewed = true;
  editor.projectId = lock.project_id;
  editor.activeRevision = lock.base_revision;
  editor.draftSeq = lock.draft_seq;
  const prod = useProductionStore();
  prod.resetForProject(false);
  return prod;
}

describe('production and review entry points', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    invoke.mockReset();
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
  });
  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  const hash='a'.repeat(64), file=(relative_path:string,bytes=30)=>({relative_path,bytes,sha256:hash});
  const sources=[file('course.mp4'),file('course.srt')];
  const target='C:/fiction/A/课程_v2';
  const ts='2026-12-27T10:00:00Z';
  const good=()=>({files_verified:true,job_id:'j-1',qc_receipt_id:'qc-1',target_dir:target,history_recorded:true,index:{bundle_name:'课程_v2',reviewer:'复核人',exported_at:ts,media_bundle_sha256:hash,files:[...sources.map(f=>({...f})),file('review.json')]}});
  async function prepare(selected=target,files=sources){
    const p=realProject(), receipt={job_id:'j-1',qc_receipt_id:'qc-1',scene_ids:useEditorStore().units.map(u=>u.id),reviewed:false,source_files:files,media_bundle_sha256:hash};
    invoke.mockResolvedValueOnce(ack({...job,state:'succeeded',error_code:null})).mockResolvedValueOnce(ack([{...event,status:'succeeded',done:3}])).mockResolvedValueOnce(ack({passed:true,checked_units:3,next_state:'review'})).mockResolvedValueOnce(ack(receipt));
    expect(await p.startBackendJob()).toBe(true);invoke.mockResolvedValueOnce(ack(true));await p.playNativeCandidate();
    for(const id of receipt.scene_ids)p.toggleNativeScene(id);
    invoke.mockResolvedValueOnce(ack(true)).mockResolvedValueOnce(ack({...receipt,reviewed:true,reviewer:'复核人'}));expect(await p.confirmNativeReview('复核人',true,true)).toBe(true);
    invoke.mockResolvedValueOnce(ack({token:'test-dir',target:selected}));expect(await p.exportNative('课程')).toBe(false);return p;
  }
  it('FIX11 refuses mismatched selected A / returned B, unrelated file and unwritten history',async()=>{
    const p=await prepare(); const data=good();data.target_dir='C:/fiction/B/课程_v2';data.index.files=[file('lesson.mp4')];data.history_recorded=false;
    invoke.mockResolvedValueOnce(ack(data));expect(await p.exportNative('课程')).toBe(false);expect(p.exportCompleted).toBe(false);expect(p.nativeExport).toBeNull();
  });
  const ledger=(d:ReturnType<typeof good>)=>[{media_bundle_sha256:d.index.media_bundle_sha256,delivery_name:d.index.bundle_name,version:3,seq:9,delivered_at:d.index.exported_at,files:d.index.files.map(x=>x.relative_path)}];
  it.each(['job','qc','files-not-verified','directory','bundle','reviewer','digest','timestamp','metadata','nohistory','missing','duplicate','extra','no-review','bytes','sha','wrong-extension','returned-null'])('FIX11 isolates inconsistent %s',async(key)=>{
    const p=await prepare(), d:any=good();
    switch(key){
      case 'files-not-verified':d.files_verified=false;break;case 'job':d.job_id='other';break;case 'qc':delete d.qc_receipt_id;break;
      case 'directory':d.target_dir='C:/fiction/B/课程_v2';break;case 'bundle':d.index.bundle_name='课程';break;
      case 'reviewer':d.index.reviewer='其他';break;case 'digest':d.index.media_bundle_sha256='f'.repeat(64);break;
      case 'timestamp':delete d.index.exported_at;break;case 'nohistory':delete d.history_recorded;break;
      case 'missing':d.index.files.splice(1,1);break;case 'duplicate':d.index.files[1]={...d.index.files[0]};break;
      case 'extra':d.index.files.push(file('extra.mp4'));break;case 'no-review':d.index.files.pop();break;
      case 'bytes':d.index.files[1].bytes++;break;case 'sha':d.index.files[0].sha256='f'.repeat(64);break;
      case 'wrong-extension':d.index.files[0].relative_path='course.exe';break;
    }
    invoke.mockResolvedValueOnce(key==='metadata'?{...ack(d),draft_seq:8}:ack(key==='returned-null'?null:d));
    expect(await p.exportNative('课程')).toBe(false);expect(p.exportCompleted).toBe(false);expect(p.nativeExport).toBeNull();
    const count=invoke.mock.calls.length;expect(await p.exportNative('课程')).toBe(false);expect(invoke.mock.calls.length).toBe(count);
  });
  it('FIX11 written files only become complete after matching history; repeated recovery never re-exports',async()=>{
    const p=await prepare(), d=good();invoke.mockResolvedValueOnce(ack({...d,history_recorded:false}));
    expect(await p.exportNative('课程')).toBe(false);expect(p.nativeExport?.target_dir).toBe(target);expect(p.exportCompleted).toBe(false);
    invoke.mockResolvedValueOnce(ack([])).mockResolvedValueOnce(ack(false));expect(await p.retryNativeHistory()).toBe(false);
    invoke.mockResolvedValueOnce(ack([])).mockResolvedValueOnce(ack(true)).mockResolvedValueOnce(ack(ledger(d)));
    expect(await p.retryNativeHistory()).toBe(true);expect(p.exportCompleted).toBe(true);expect(await p.retryNativeHistory()).toBe(false);
    expect(invoke.mock.calls.filter(c=>c[0]==='export_deliver_bundle')).toHaveLength(1);
  });
  it('FIX11 independently checks ledger even after claimed success',async()=>{
    const p=await prepare(), d=good();invoke.mockResolvedValueOnce(ack(d)).mockResolvedValueOnce(ack([{...ledger(d)[0],media_bundle_sha256:'b'.repeat(64)}]));
    expect(await p.exportNative('课程')).toBe(false);expect(p.exportCompleted).toBe(false);
    invoke.mockResolvedValueOnce(ack(ledger(d)));expect(await p.retryNativeHistory()).toBe(true);
    expect(invoke.mock.calls.filter(c=>c[0]==='export_retry_history')).toHaveLength(0);
  });
  it.each(['C:/fiction/A/课程','C:/fiction/B/课程_v22'])('FIX11 matches an independently chosen target %s with all chapter files and review.json',async(selected)=>{
    const entries=[...sources,file('chapter-1.mp4'),file('chapter-1.srt')];
    const p=await prepare(selected,entries),d=good();d.target_dir='\\\\?\\'+selected.replaceAll('/','\\');d.index.bundle_name=selected.split('/').pop()!;
    d.index.files=[file('review.json'),...entries].reverse();
    invoke.mockResolvedValueOnce(ack(d)).mockResolvedValueOnce(ack(ledger(d)));expect(await p.exportNative('课程')).toBe(true);
    expect(p.exportCompleted).toBe(true);expect(await p.exportNative('课程')).toBe(false);
  });
  it('FIX11 discards a ledger reply arriving after draft switch',async()=>{
    const p=await prepare(), d=good();let reply!:(v:unknown)=>void;
    invoke.mockResolvedValueOnce(ack(d)).mockReturnValueOnce(new Promise(r=>{reply=r;}));
    const pending=p.exportNative('课程');await flushPromises();useEditorStore().draftSeq++;reply(ack(ledger(d)));
    expect(await pending).toBe(false);expect(p.nativeExport).toBeNull();expect(p.exportCompleted).toBe(false);
  });

  it('clicks the real preflight entry with both locks, no simulation or invented completion', async () => {
    const prod = realProject();
    invoke.mockResolvedValueOnce(ack(job)).mockResolvedValueOnce(ack([event]));
    const view = mount(ProductionView);
    expect(view.text()).not.toContain('演示');
    await view.get('button').trigger('click');
    await flushPromises();
    expect(invoke).toHaveBeenCalledWith('job_start', {
      req: expect.objectContaining({ ...lock, body: { kind: 'full_render' } }),
    });
    expect(invoke).toHaveBeenCalledWith('job_events', {
      req: expect.objectContaining({ ...lock, body: { job_id: 'j-1', after_seq: 0 } }),
    });
    expect(view.get('[role="alert"]').text()).toContain('未生成视频');
    expect(view.find('[role="progressbar"]').exists()).toBe(false);
    expect(prod.totalCount).toBe(3);
    expect(prod.doneCount).toBe(0);
    expect(prod.lastSeq).toBe(1);
    prod.startSimulation();
    prod.advanceSimulatedStep();
    expect(prod.state).toBe('blocked');
    prod.state = 'completed'; // old UI state cannot be a renderer receipt
    expect(prod.canReview).toBe(false);
    const review = mount(ReviewView);
    expect(review.text()).toContain('暂无可核验成片');
    expect(review.find('button').exists()).toBe(false);
    review.unmount();
    view.unmount();
  });

  it('formal speech review requires explicit complete playback and version-bound choice (mock IPC; no human signing)', async () => {
    const prod=realProject();
    prod.state='blocked';
    const item={review_id:'formal-key',unit_id:'stress-u-001',page:1,segment_id:'u0002',source:'第1页第二句：等待6分钟。',spoken:'第一页第二句：等待六分钟。',recognized:'第一夜第二句 等待六分鐘',wav_sha:'a'.repeat(64),srt_sha:'b'.repeat(64),machine_receipt_sha:'c'.repeat(64),seconds:2.9,machine_reason:'原机器未通过',decision:'pending'};
    let accepted=false;
    invoke.mockImplementation(async (command:string) => {
      if(command==='media_speech_review_list')return ack([{...item,decision:accepted?'accepted':'pending'}]);
      if(command==='media_speech_review_play')return ack({item,ticket:'exact-ticket',audio_data_url:'data:audio/wav;base64,UklGRgAAAAA='});
      if(command==='media_speech_review_decide'){accepted=true;return ack(true)}
      throw new Error('unexpected command '+command);
    });
    const view=mount(ProductionView);
    const button=(name:string)=>view.findAll('button').find(b=>b.text()===name)!;
    await button('查看正式疑音复听').trigger('click');await flushPromises();
    expect(view.text()).toContain(item.recognized);
    await button('加载原始正式句音频').trigger('click');await flushPromises();
    expect(button('接受此句（人工）').attributes('disabled')).toBeDefined();
    expect(invoke).not.toHaveBeenCalledWith('media_speech_review_decide',expect.anything());
    const audio=view.get('audio'); let spans:number[][]=[[2.7,2.9]];
    Object.defineProperties(audio.element,{duration:{value:2.9},played:{get:()=>({length:spans.length,start:(i:number)=>spans[i]![0],end:(i:number)=>spans[i]![1]})}});
    await audio.trigger('ended');
    const confirm=view.get('.speech-review-panel input[type="checkbox"]');
    expect(confirm.attributes('disabled')).toBeDefined();
    spans=[[0,1],[1.2,2.9]];await audio.trigger('timeupdate');
    expect(confirm.attributes('disabled')).toBeDefined();
    spans=[[0,2.9]];await audio.trigger('pause');
    expect(confirm.attributes('disabled')).toBeUndefined();
    expect(button('接受此句（人工）').attributes('disabled')).toBeDefined();
    expect(invoke).not.toHaveBeenCalledWith('media_speech_review_decide',expect.anything());
    useEditorStore().draftSeq+=1;await flushPromises();
    expect(view.text()).not.toContain(item.recognized);
    expect(button('从已复核断点续做')).toBeUndefined();
    view.unmount();
  });

  it('diagnostic-only failed audio can be deleted but not signed or resumed', async () => {
    const prod=realProject();prod.state='blocked';
    const item={review_id:'diag-key',unit_id:'stress-u-001',page:1,segment_id:'u0001',source:'哪项应先核对？',spoken:'哪项应先核对？',recognized:'哪像陰仙河队',wav_sha:'a'.repeat(64),srt_sha:'b'.repeat(64),machine_receipt_sha:'c'.repeat(64),seconds:1.771,machine_reason:'仅诊断',decision:'diagnostic',diagnostic_expires_ms:Date.now()+600000};
    invoke.mockImplementation(async(command:string)=>{
      if(command==='media_speech_review_list')return ack([item]);
      if(command==='media_speech_review_play')return ack({item,ticket:'',audio_data_url:'data:audio/wav;base64,UklGRgAAAAA='});
      if(command==='media_speech_review_decide')return ack(true);
      throw new Error(command);
    });
    const view=mount(ProductionView);
    const button=(name:string)=>view.findAll('button').find(b=>b.text()===name);
    await button('查看正式疑音复听')!.trigger('click');await flushPromises();
    await button('加载原始正式句音频')!.trigger('click');await flushPromises();
    expect(view.text()).toContain(item.recognized);
    expect(view.find('audio').exists()).toBe(true);
    expect(button('接受此句（人工）')).toBeUndefined();
    expect(button('从已复核断点续做')).toBeUndefined();
    await button('删除本次诊断音频')!.trigger('click');await flushPromises();
    expect(view.find('audio').exists()).toBe(false);
    expect(invoke.mock.calls.find(([name])=>name==='media_speech_review_decide')?.[1]).toMatchObject({req:{body:{accepted:false,confirmed:false,ticket:'',played_ms:[]}}});
    view.unmount();
  });
  it('rejects gaps, a foreign job, stale sequence, and bare success', async () => {
    let prod = realProject();
    for (const reply of [ack([]), ack([{ ...event, job_id: 'j-2' }]),
      { ...ack([event]), draft_seq: 8 }, ack([{ ...event, seq: 2 }])]) {
      setActivePinia(createPinia()); prod=realProject();
      invoke.mockResolvedValueOnce(ack(job)).mockResolvedValueOnce(reply);
      await prod.startBackendJob();
      expect(prod.isActiveJob).toBe(true);
      expect(prod.state).toBe('blocked');
      expect(prod.lastSeq).toBe(0);
      expect(prod.canReview).toBe(false);
    }
    setActivePinia(createPinia()); prod=realProject();
    invoke.mockResolvedValueOnce(ack({ ...job, state: 'succeeded', error_code: null }))
      .mockResolvedValueOnce(ack([{ ...event, status: 'succeeded', done: 3 }]));
    expect(await prod.startBackendJob()).toBe(false);
    expect(prod.canReview).toBe(false);
    expect(prod.canPreviewDemo).toBe(false);
  });

  it('cannot discard ownership while job_start is pending; rejects wrong-project late receipts', async () => {
    const prod = realProject();
    let resolve!: (result: unknown) => void;
    invoke.mockReturnValueOnce(new Promise((r) => { resolve = r; }));
    const previous = prod.startBackendJob();
    prod.resetForProject(false);
    resolve(ack({...job,project_id:'other-course'}));
    expect(await previous).toBe(false);
    expect(prod.state).toBe('blocked');
    expect(prod.activeJobId).toBeNull();
    expect(prod.lastBackendError).toContain('未收到当前项目');
    expect(invoke).toHaveBeenCalledTimes(1);
  });

  it('rejects an incomplete, duplicate or reordered current scene list before any operator review', async () => {
    const prod = realProject();
    const ids=useEditorStore().units.map(u=>u.id);
    for(const scenes of [ids.slice(0,2),[ids[0],ids[0],ids[2]],[...ids].reverse(),['old',...ids.slice(1)]]){
      prod.resetForProject(false);
      invoke.mockResolvedValueOnce(ack({...job,state:'succeeded'}))
        .mockResolvedValueOnce(ack([{...event,status:'succeeded',done:3}]))
        .mockResolvedValueOnce(ack({passed:true,checked_units:3,next_state:'review'}))
        .mockResolvedValueOnce(ack({job_id:'j-1',qc_receipt_id:'qc-1',scene_ids:scenes,reviewed:false}));
      expect(await prod.startBackendJob()).toBe(false);
      expect(prod.canReview).toBe(false);
    }
  });

  it('accepts appended job events, requires current native QC, scene checks and explicit main review before export', async () => {
    const prod = realProject();
    const receipt = { job_id: 'j-1', qc_receipt_id: 'qc-1', scene_ids: useEditorStore().units.map(u=>u.id), reviewed: false, reviewer:'审核人',media_bundle_sha256:hash,source_files:sources };

    invoke.mockResolvedValueOnce(ack({ ...job, state: 'running', error_code: null }))
      .mockResolvedValueOnce(ack([{ ...event, status: 'running' }, { ...event, seq: 2, status: 'succeeded', done: 3 }]))
      .mockResolvedValueOnce(ack({ passed: true, checked_units: 3, next_state: 'review' }))
      .mockResolvedValueOnce(ack(receipt));
    expect(await prod.startBackendJob()).toBe(true);
    expect(prod.lastSeq).toBe(2);
    expect(prod.canReview).toBe(true);
    expect(prod.canExportNative).toBe(false);
    await prod.exportNative('课程');
    expect(invoke).toHaveBeenCalledTimes(4);
    prod.toggleNativeScene(receipt.scene_ids[0]!); // not yet opened
    expect(prod.nativeSceneChecks).toEqual([]);
    invoke.mockResolvedValueOnce(ack(true));
    await prod.playNativeCandidate();
    prod.toggleNativeScene(receipt.scene_ids[0]!);
    expect(await prod.confirmNativeReview('审核人', true, true)).toBe(false);
    prod.toggleNativeScene(receipt.scene_ids[1]!);
    prod.toggleNativeScene(receipt.scene_ids[2]!);
    expect(await prod.confirmNativeReview('审核人', false, true)).toBe(false);
    expect(prod.canExportNative).toBe(false);
    invoke.mockResolvedValueOnce(ack(true)).mockResolvedValueOnce(ack({ ...receipt, reviewed: true }));
    expect(await prod.confirmNativeReview('审核人', true, true)).toBe(true);
    expect(invoke).toHaveBeenCalledWith('media_primary_review', { req: expect.objectContaining({
      ...lock, body: { job_id: 'j-1', qc_receipt_id: 'qc-1', reviewed_scene_ids: receipt.scene_ids,
        reviewer: '审核人', continuous_listening: true, continuous_watching: true }
    }) });
    expect(prod.canExportNative).toBe(true);
    invoke.mockResolvedValueOnce(ack({token:'native-dir-token',target:'C:/mock-delivery/课程'}));
    expect(await prod.exportNative('课程')).toBe(false);expect(prod.exportPlan?.target).toBe('C:/mock-delivery/课程');
    const delivered=good();delivered.index.bundle_name='课程';delivered.target_dir='C:/mock-delivery/课程';delivered.index.reviewer='审核人';
    invoke.mockResolvedValueOnce(ack(delivered)).mockResolvedValueOnce(ack(ledger(delivered)));
    expect(await prod.exportNative('课程')).toBe(true);
    expect(invoke).toHaveBeenCalledWith('export_deliver_bundle', { req: expect.objectContaining({
      ...lock, body: expect.objectContaining({ output_dir_token: 'native-dir-token', collision_policy: 'new_version', qc_receipt_id: 'qc-1' })
    }) });
    expect(prod.exportCompleted).toBe(true);
    useEditorStore().draftSeq = 10;
    expect(prod.canExportNative).toBe(false);
    expect(prod.exportCompleted).toBe(false);
  });

  it('does not release review with foreign QC metadata or a failed check', async () => {
    const prod = realProject();
    const succeeded = { ...event, status: 'succeeded', done: 3 };
    for (const qc of [ack({ passed: false, checked_units: 3 }), { ...ack({ passed: true, checked_units: 3 }), draft_seq: 8 }]) {
      prod.resetForProject(false);
      invoke.mockResolvedValueOnce(ack({ ...job, state: 'succeeded' })).mockResolvedValueOnce(ack([succeeded]))
        .mockResolvedValueOnce(qc);
      expect(await prod.startBackendJob()).toBe(false);
      expect(prod.canReview).toBe(false);
      expect(prod.canExportNative).toBe(false);
    }
  });

  it('polls running work; native control acknowledgement alone never fabricates paused state', async () => {
    vi.useFakeTimers();
    const prod = realProject();
    try {
      invoke.mockResolvedValueOnce(ack({ ...job, state: 'running' })).mockResolvedValueOnce(ack([{ ...event, status: 'running' }]));
      expect(await prod.startBackendJob()).toBe(true);
      invoke.mockResolvedValueOnce(ack(true));
      await prod.requestNativeControl('pause');
      expect(prod.state).toBe('running');
      invoke.mockResolvedValueOnce(ack([{ ...event, seq: 2, status: 'paused' }]));
      await vi.advanceTimersByTimeAsync(1000);
      expect(prod.state).toBe('paused');
      expect(prod.lastSeq).toBe(2);
      expect(prod.canReview).toBe(false);
    } finally {
      prod.resetForProject(false);
      vi.useRealTimers();
    }
  });

  it('keeps demo preview distinct, requires overwrite confirmation and invalidates on repair', async () => {
    useImportSessionStore().loadDemoDeck();
    const prod = useProductionStore();
    prod.resetForProject(true);
    prod.startSimulation();
    while (prod.state === 'running') prod.advanceSimulatedStep();
    prod.simulateRepairAndRecheck();
    for (const scene of prod.scenes) prod.toggleSceneReviewed(scene.id);
    expect(prod.canPreviewDemo).toBe(true);
    const modal = mount(ExportSheet, { props: { triggerEl: null } });
    await modal.get('input[value="overwrite"]').setValue(true);
    expect(modal.get('button.btn-primary').attributes('disabled')).toBeDefined();
    await modal.get('input[type="checkbox"]').setValue(true);
    await modal.get('button.btn-primary').trigger('click');
    expect(prod.demoExportCompleted).toBe(true);
    expect(prod.exportCompleted).toBe(false);
    expect(prod.lastExportTargetDir).toBeNull();
    expect(invoke).not.toHaveBeenCalled();
    prod.requestRepair('iss-block-1', 'edit_script');
    expect(prod.canPreviewDemo).toBe(false);
    expect(prod.demoExportCompleted).toBe(false);
    expect(prod.unresolvedBlockingCount).toBe(1);
    modal.unmount();
  });
});
