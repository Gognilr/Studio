import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import {
  authorizeOutboundScope,
  createProject,
  deliverExportBundle,
  exportStandaloneAudio,
  fetchJobEvents,
  freezeCourse,
  importDeckBytes,
  importMarkdownScript,
  importSpeaker,
  inspectLegacyProject,
  listProjects,
  openProject,
  saveProjectWorkspace,
  probeRuntime,
  revokeSpeaker,
  reconcileStart,
  runMachineQc,
  saveDraft,
  selectSampleManifest,
  snapshotDeck,
  startJob,
  storeModelKey,
  synthesizePreviewAudio,
} from '../ipc/client';
import type { ProjectWorkspace } from '../ipc/types';
import { useEditorStore } from '../stores/editor';
import { useProductionStore } from '../stores/production';
import { useImportSessionStore } from '../stores/session';
import AudioOnlyView from '../views/AudioOnlyView.vue';
import LibraryView from '../views/LibraryView.vue';

const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
}));

vi.mock('@tauri-apps/api/core', () => ({
  invoke: invokeMock,
}));

const sampleCourse = {
  schema_version: 1 as const,
  title: '安全巡检示范课',
  audience: '一线巡检员',
  source_sha256: 'sha256-sample',
  page_count: 1,
  chapters: [{ id: 1, title: '第一章' }],
  core_items: [{ id: 'c-01', page: 1, text: '气体检测仪核对' }],
  critical_phrases: [],
  protected_terms: ['MCP'],
  units: [
    {
      id: 'u-01',
      page: 1,
      chapter: 1,
      kind: 'lecture' as const,
      narration: '进入作业区前先核对气体检测仪读数。',
      core_ids: ['c-01'],
      reference: 'neutral' as const,
      speed: 1.0,
      temperature: 0.7,
      pause_after_ms: 400,
      thinking_ms: 0,
      seed: 42,
      locked: false,
    },
  ],
};

describe('End-to-end Tauri IPC bridge (all 22 commands) & views', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    invokeMock.mockReset();
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  it('invokes all 22 Rust Tauri commands with v=1 envelopes when inside Tauri runtime', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    invokeMock.mockResolvedValue({ ok: true, revision: 1, draft_seq: 1, data: {} });

    await probeRuntime({ simulate_missing_office: false, simulate_missing_runtime: false });
    await listProjects();
    await openProject('proj-1');
    await saveProjectWorkspace('proj-1', 1, 1, {
      source_slug: null, last_step: 'script', last_unit: 'u-01',
      teaching_style: 'practical', annotations: [], reviewed_ids: [],
    });
    await createProject({ title: '测试课', source_sha256: 'abc', draft: sampleCourse });
    await saveDraft('proj-1', 1, 2, sampleCourse);
    // Legacy callers still send exactly the original versioned envelope.
    expect(invokeMock).toHaveBeenCalledWith('draft_save', {
      req: {
        v: 1, request_id: expect.any(String), project_id: 'proj-1',
        base_revision: 1, draft_seq: 2, body: { draft: sampleCourse },
      },
    });
    const lock = { project_id: 'proj-1', base_revision: 3, draft_seq: 7 };
    await startJob(lock, 'full_render');
    await fetchJobEvents(lock, 'job-1', 0);
    expect(invokeMock).toHaveBeenCalledWith('job_start', {
      req: expect.objectContaining({ ...lock, v: 1, request_id: expect.any(String), body: { kind: 'full_render' } }),
    });
    await snapshotDeck('E:\\slides\\demo.pptx', 'demo-slug');
    await importDeckBytes('真实课件.pptx', 'UEsDBAo=', 'real-slug');
    await importSpeaker({
      input: {
        id: 'spk-1',
        display_name: '张工',
        external_authorized_flag: true,
        reference_text: '欢迎来到安全培训课程',
        reference_audio_bytes: [1, 2, 3, 4],
      },
      operator_confirmed: true,
      grant:{scope:"audition",keep_playback:false,expires_unix:null},
      operator_name: '管理员',
    });
    await revokeSpeaker('spk-1',1);
    await storeModelKey('deepseek', 'https://api.deepseek.com/v1', 'sk-test-9999');
    await authorizeOutboundScope({
      source_sha256: 'a'.repeat(64),
      provider: 'deepseek',
      base_url: 'https://api.deepseek.com/v1',
      model: 'deepseek-chat',
      task: 'course_draft',
      context_sha256: 'b'.repeat(64),
      pages: [{ page: 1, include_text: true, include_image: false,
        text_sha256: 'c'.repeat(64), image_sha256: null }],
      max_calls: 10,
      max_retries: 1,
      budget_usd_cents: 100,
    });
    await importMarkdownScript({
      title: '手动导入课',
      audience: '新员工',
      source_sha256: 'sha-md',
      deck_page_count: 1,
      markdown: '# Page 1\n欢迎来到课程。',
    });
    await freezeCourse({ course: sampleCourse, reviewer: '王审校', reviewed_pages: [1] });
    await selectSampleManifest(sampleCourse, []);
    await runMachineQc(lock, 'job-1');
    await deliverExportBundle(lock, {
      job_id: 'job-1', bundle_name: 'safe_course', output_dir_token: 'token',
      collision_policy: 'new_version', confirmed_index_sha256: null, qc_receipt_id: 'qc-1',
    });
    expect(invokeMock).toHaveBeenCalledWith('export_deliver_bundle', {
      req: expect.objectContaining({ ...lock, body: expect.objectContaining({ collision_policy: 'new_version' }) }),
    });
    await synthesizePreviewAudio({
      speaker_id: 'spk-1', speaker_rev: 1,
      unit_id: 'u-01',
      page: 1,
      text: '进入作业区前先核对气体检测仪读数。',
      speed: 1.0,
    });
    await exportStandaloneAudio({
      speaker_id: 'spk-1', speaker_rev: 1, glossary: '',
      full_script: '纯音频安全播报',
    });
    await inspectLegacyProject('E:\\Legacy\\Course01');

    const calledCommands = invokeMock.mock.calls.map((c) => c[0]);
    expect(calledCommands).toEqual([
      'runtime_probe',
      'project_list',
      'project_open',
      'project_save_workspace',
      'project_create',
      'draft_save',
      'job_start',
      'job_events',
      'deck_snapshot',
      'deck_import_bytes',
      'speaker_import',
      'speaker_revoke',
      'model_store_key',
      'model_authorize_scope',
      'director_import_markdown',
      'director_freeze_course',
      'media_select_sample',
      'media_run_qc',
      'export_deliver_bundle',
      'media_synthesize_preview',
      'media_export_audio',
      'legacy_inspect_project',
    ]);

    // Every command with payload carries versioned req.v === 1
    for (const [cmd, args] of invokeMock.mock.calls) {
      if (cmd === 'project_list') continue;
      expect(args?.req?.v).toBe(1);
      expect(typeof args?.req?.request_id).toBe('string');
    }
  });

  it('sends the editable companion and explicit context advance with the same draft lock', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const workspace: ProjectWorkspace = {
      source_slug: 'deck-synthetic', slide_images: { 1: 'a'.repeat(64) },
      last_unit: 'u-01', last_step: 'script', teaching_style: 'interactive',
      reviewed_ids: [], model_sources: { 'u-01': '11111111-2222-4333-8444-555555555555:P1' },
      annotations: [{
        id: 'annotation-1', page: 1, unitId: 'u-01', kind: 'circle',
        coordinateSpace: 'image-v1', label: '合成标注', triggerWord: '读数',
        x: .1, y: .2, w: .3, h: .4,
      }],
    };
    const ack = { ok: true, revision: 3, draft_seq: 10, data: 10 };
    invokeMock.mockResolvedValueOnce(ack);
    expect(await saveDraft('proj-1', 3, 9, sampleCourse, true, workspace)).toEqual(ack);
    expect(invokeMock).toHaveBeenCalledTimes(1);
    expect(invokeMock).toHaveBeenCalledWith('draft_save', {
      advanceContext: true, editableWorkspace: workspace,
      req: {
        v: 1, request_id: expect.any(String), project_id: 'proj-1', base_revision: 3,
        draft_seq: 9, body: { draft: sampleCourse },
      },
    });
  });

  it('preserves the caller-owned production start ID, and keeps the lookup request separate', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const lock = { project_id: 'proj-1', base_revision: 3, draft_seq: 7 };
    const startId = '11111111-2222-4333-8444-555555555555';
    const job = {
      job_id: 'job-1', project_id: lock.project_id, revision: lock.base_revision,
      kind: 'full_render', state: 'running', attempt: 1, last_seq: 1, error_code: null,
    };
    const started = { ok: true, revision: 3, draft_seq: 7, data: { ...job, start_request_id: startId } };
    const lookup = { ok: true, revision: 3, draft_seq: 7, data: {
      start_request_id: startId, disposition: 'owned', job, owner_draft_seq: 7,
    } };
    invokeMock.mockResolvedValueOnce(started).mockResolvedValueOnce(lookup);
    expect(await startJob(lock, 'full_render', startId)).toEqual(started);
    expect(await reconcileStart(lock, startId)).toEqual(lookup);
    expect(invokeMock).toHaveBeenNthCalledWith(1, 'job_start', {
      req: { ...lock, v: 1, request_id: startId, body: { kind: 'full_render' } },
    });
    expect(invokeMock).toHaveBeenNthCalledWith(2, 'job_reconcile_start', {
      req: { ...lock, v: 1, request_id: expect.any(String), body: { start_request_id: startId } },
    });
    expect(invokeMock.mock.calls[1]![1].req.request_id).not.toBe(startId);
    expect(invokeMock).toHaveBeenCalledTimes(2);
  });

  it('validates browser-preview safety guards for credentials, QC, and export', async () => {
    const httpRejected = await storeModelKey('deepseek', 'http://insecure.example.com', 'sk-1234');
    expect(httpRejected.ok).toBe(false);

    const httpsOk = await storeModelKey('deepseek', 'https://api.deepseek.com/v1', 'sk-abcd1234');
    expect(httpsOk.ok).toBe(true);
    if (httpsOk.ok) {
      expect(httpsOk.data.masked_hint).toBe('****1234');
    }

    const lock = { project_id: 'p', base_revision: 1, draft_seq: 2 };
    expect((await startJob(lock, 'full_render')).ok).toBe(false);
    expect((await runMachineQc(lock, 'job')).ok).toBe(false);
    const exportBlocked = await deliverExportBundle(lock, {
      job_id: 'job', bundle_name: 'demo', output_dir_token: 't',
      collision_policy: 'new_version', confirmed_index_sha256: null, qc_receipt_id: 'qc',
    });
    expect(exportBlocked.ok).toBe(false);
  });

  it('wires editor, session, and production stores to backend IPC responses', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    const editor = useEditorStore();
    const production = useProductionStore();
    const session = useImportSessionStore();

    // Saving requires a real restored project lock, never the editor's demo fixture.
    const data = {
      project: {
        id: 'proj-1', title: '测试课', root_ref: 'projects/proj-1', source_sha: 'sha-1',
        active_rev: 3, last_good_rev: null, last_step: 'script', last_unit: 'u-01',
        updated_at: '2026-12-14T10:00:00Z', archived_at: null,
      },
      draft: { ...sampleCourse, title: '测试课', source_sha256: 'sha-1' },
      read_only: false, workspace: null, deck: null,
    };
    session.restoreProject(data);
    editor.restoreProject(data, 9);

    // Simulate REVISION_CONFLICT from draft_save
    invokeMock.mockResolvedValueOnce({
      ok: false,
      error: {
        code: 'REVISION_CONFLICT',
        stage: 'save',
        retryable: false,
        page: null,
        unit_id: null,
        message: '存在更新的版本，请先合并冲突',
        action: null,
        trace_id: 't-1',
      },
    });
    const saved = await editor.syncDraftToBackend('测试课', '巡检员', 'sha-1');
    expect(saved).toBe(false);
    expect(editor.saveState).toBe('conflict');
    expect(invokeMock).toHaveBeenCalledWith('draft_save', {
      req: {
        v: 1, request_id: expect.any(String), project_id: 'proj-1', base_revision: 3,
        draft_seq: 9, body: { draft: { ...sampleCourse, title: '测试课', audience: '巡检员', source_sha256: 'sha-1' } },
      },
      editableWorkspace: {
        source_slug: null, last_step: 'intake', last_unit: 'u-01',
        teaching_style: 'practical', model_sources: {}, reviewed_ids: [], annotations: [],
      },
    });
    expect(editor.draftSeq).toBe(9);
    // Rejecting the draft cannot advance the seq or publish a formal sidecar.
    expect(invokeMock.mock.calls.map(([name]) => name)).not.toContain('project_save_workspace');

    // Simulate deck_snapshot via importDeckFromPath
    invokeMock.mockResolvedValueOnce({
      ok: true,
      revision: null,
      draft_seq: null,
      data: {
        original_name: '厂区巡检.pptx',
        snapshot_path: 'E:\\data\\decks\\proj\\厂区巡检.pptx',
        sha256: 'real-sha-999',
        bytes: 8888,
      },
    });
    const imported = await session.importDeckFromPath('E:\\厂区巡检.pptx', 'proj');
    expect(imported).toBe(true);
    expect(session.deckSha256).toBe('real-sha-999');
    expect(session.deckLoaded).toBe(false);
    expect(session.slides).toHaveLength(0);

    // Browser/demo scene selections can never authorize a native delivery.
    production.resetForProject(false);
    production.simulateRepairAndRecheck();
    production.runSimulatedExport(true);
    expect(production.canPreviewDemo).toBe(false);
    expect(production.exportCompleted).toBe(false);
    expect(production.lastExportTargetDir).toBeNull();
    expect(invokeMock.mock.calls.map(([name]) => name)).not.toContain('export_deliver_bundle');
  });

  it('blocks simulated browser audio and permits legacy inspection in LibraryView', async () => {
    const audioWrapper = mount(AudioOnlyView);
    await audioWrapper.find('#audio-script').setValue('测试用讲稿');
    expect(audioWrapper.find('button.btn-primary').attributes('disabled')).toBeDefined();
    expect(audioWrapper.text()).not.toContain('已导出');
    const binding = { speaker_id: 'spk-1', speaker_rev: 1 };
    const preview = await synthesizePreviewAudio({ ...binding, unit_id: 'u1', page: 1, text: '试听' });
    const exportResult = await exportStandaloneAudio({ ...binding, full_script: '测试', glossary: '' });
    expect(preview.ok).toBe(false);
    expect(exportResult.ok).toBe(false);
    audioWrapper.unmount();

    const libWrapper = mount(LibraryView, { props: { projects: [] } });
    expect(libWrapper.text()).toContain('项目库与旧课迁移');
    expect(libWrapper.text()).toContain('browser_preview');
    expect(libWrapper.find('.legacy-input-group button').attributes('disabled')).toBeDefined();
  });
});
