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
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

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
    await view.get('audio[aria-label="原始正式疑音"]').trigger('ended');
    await view.get('.speech-review-panel input[type="checkbox"]').setValue(true);
    expect(button('接受此句（人工）').attributes('disabled')).toBeUndefined();
    await button('接受此句（人工）').trigger('click');await flushPromises();
    expect(invoke).toHaveBeenCalledWith('media_speech_review_decide',{req:expect.objectContaining({...lock,body:{unit_id:item.unit_id,review_id:item.review_id,segment_id:item.segment_id,ticket:'exact-ticket',accepted:true,heard:true}})});
    expect(view.text()).toContain('人工接受（非机器通过）');
    expect(button('从已复核断点续做')).toBeDefined();
    useEditorStore().draftSeq+=1;await flushPromises();
    expect(view.text()).not.toContain(item.recognized);
    expect(button('从已复核断点续做')).toBeUndefined();
    view.unmount();
  });

  it('rejects gaps, a foreign job, stale sequence, and bare success', async () => {
    const prod = realProject();
    for (const reply of [ack([]), ack([{ ...event, job_id: 'j-2' }]),
      { ...ack([event]), draft_seq: 8 }, ack([{ ...event, seq: 2 }])]) {
      prod.resetForProject(false);
      invoke.mockResolvedValueOnce(ack(job)).mockResolvedValueOnce(reply);
      await prod.startBackendJob();
      expect(prod.state).toBe('blocked');
      expect(prod.lastSeq).toBe(0);
      expect(prod.canReview).toBe(false);
    }
    prod.resetForProject(false);
    invoke.mockResolvedValueOnce(ack({ ...job, state: 'succeeded', error_code: null }))
      .mockResolvedValueOnce(ack([{ ...event, status: 'succeeded', done: 3 }]));
    expect(await prod.startBackendJob()).toBe(false);
    expect(prod.canReview).toBe(false);
    expect(prod.canPreviewDemo).toBe(false);
  });

  it('ignores late responses after switching courses', async () => {
    const prod = realProject();
    let resolve!: (result: unknown) => void;
    invoke.mockReturnValueOnce(new Promise((r) => { resolve = r; }));
    const previous = prod.startBackendJob();
    prod.resetForProject(false);
    resolve(ack(job));
    expect(await previous).toBe(false);
    expect(prod.state).toBe('idle');
    expect(prod.activeJobId).toBeNull();
    expect(prod.lastBackendError).toBeNull();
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
    const receipt = { job_id: 'j-1', qc_receipt_id: 'qc-1', scene_ids: useEditorStore().units.map(u=>u.id), reviewed: false };
    const hash = 'a'.repeat(64);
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
    invoke.mockResolvedValueOnce(ack({token:'native-dir-token',target:'C:/mock-delivery'}));
    expect(await prod.exportNative('课程')).toBe(false);expect(prod.exportPlan?.target).toBe('C:/mock-delivery');
    invoke.mockResolvedValueOnce(ack({
      target_dir: 'C:/mock-delivery', index: { bundle_name: '课程', reviewer: '审核人', media_bundle_sha256: hash,
      files: [{ relative_path: 'lesson.mp4', sha256: hash, bytes: 123 }] } }));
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
