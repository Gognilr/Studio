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
  session.speakers=[{id:'fixture-speaker',name:'虚构讲师',role:'虚构',authorized:true,referenceText:'虚构参考句',noiseWarning:false,sampleDurationMs:4000,speakerRev:1}];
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

  it('accepts appended job events, requires current native QC, scene checks and explicit main review before export', async () => {
    const prod = realProject();
    const receipt = { job_id: 'j-1', qc_receipt_id: 'qc-1', scene_ids: ['sc-1', 'sc-2'], reviewed: false };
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
    prod.toggleNativeScene('sc-1'); // not yet opened
    expect(prod.nativeSceneChecks).toEqual([]);
    invoke.mockResolvedValueOnce(ack(true));
    await prod.playNativeCandidate();
    prod.toggleNativeScene('sc-1');
    expect(await prod.confirmNativeReview('审核人', true, true)).toBe(false);
    prod.toggleNativeScene('sc-2');
    expect(await prod.confirmNativeReview('审核人', false, true)).toBe(false);
    expect(prod.canExportNative).toBe(false);
    invoke.mockResolvedValueOnce(ack(true)).mockResolvedValueOnce(ack({ ...receipt, reviewed: true }));
    expect(await prod.confirmNativeReview('审核人', true, true)).toBe(true);
    expect(invoke).toHaveBeenCalledWith('media_primary_review', { req: expect.objectContaining({
      ...lock, body: { job_id: 'j-1', qc_receipt_id: 'qc-1', reviewed_scene_ids: ['sc-1','sc-2'],
        reviewer: '审核人', continuous_listening: true, continuous_watching: true }
    }) });
    expect(prod.canExportNative).toBe(true);
    invoke.mockResolvedValueOnce(ack('native-dir-token')).mockResolvedValueOnce(ack({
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
