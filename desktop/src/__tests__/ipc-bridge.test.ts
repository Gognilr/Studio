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
  runMachineQc,
  saveDraft,
  selectSampleManifest,
  snapshotDeck,
  startJob,
  storeModelKey,
  synthesizePreviewAudio,
} from '../ipc/client';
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
    await startJob('proj-1', 'full_render');
    await fetchJobEvents('job-1', 0);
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
      operator_name: '管理员',
    });
    await revokeSpeaker('spk-1');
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
    await runMachineQc({
      expected_plan_sha256: 'sha-1',
      actual_plan_sha256: 'sha-1',
      video_decodable: true,
      black_frame_at_ms: null,
      expected_unit_ids: ['u-01'],
      present_wav_unit_ids: ['u-01'],
      srt_content: '1\n00:00:00,000 --> 00:00:04,200\n进入作业区前先核对气体检测仪读数。\n',
    });
    await deliverExportBundle({
      bundle_name: 'safe_course',
      source_files: [['course.mp4', 'E:\\tmp\\course.mp4']],
      output_parent_dir: 'E:\\StudioOutput',
      collision_policy: 'NewVersion',
      current_media_bundle_sha256: 'media-sha-1',
      primary_review: {
        reviewer: '王审校',
        approved: true,
        reviewed_scene_count: 3,
        total_scene_count: 3,
        media_bundle_sha256: 'media-sha-1',
      },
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

  it('validates browser-preview safety guards for credentials, QC, and export', async () => {
    const httpRejected = await storeModelKey('deepseek', 'http://insecure.example.com', 'sk-1234');
    expect(httpRejected.ok).toBe(false);

    const httpsOk = await storeModelKey('deepseek', 'https://api.deepseek.com/v1', 'sk-abcd1234');
    expect(httpsOk.ok).toBe(true);
    if (httpsOk.ok) {
      expect(httpsOk.data.masked_hint).toBe('****1234');
    }

    const qcBlocked = await runMachineQc({
      expected_plan_sha256: 'a',
      actual_plan_sha256: 'a',
      video_decodable: true,
      black_frame_at_ms: 1200,
      expected_unit_ids: ['u-01'],
      present_wav_unit_ids: ['u-01'],
      srt_content: '',
    });
    expect(qcBlocked.ok).toBe(false);

    const exportBlocked = await deliverExportBundle({
      bundle_name: 'demo',
      source_files: [],
      output_parent_dir: 'E:\\Out',
      collision_policy: 'NewVersion',
      current_media_bundle_sha256: 'sha',
      primary_review: {
        reviewer: '主审',
        approved: true,
        reviewed_scene_count: 1,
        total_scene_count: 3,
        media_bundle_sha256: 'sha',
      },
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
      req: expect.objectContaining({ project_id: 'proj-1', base_revision: 3, draft_seq: 9 }),
    });
    expect(editor.draftSeq).toBe(9);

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

    // Resolve all blocking issues and scenes, then call runBackendExport
    for (const issue of production.issues) {
      if (issue.hardFailure) production.resolveIssue(issue.id, 'redub');
    }
    for (const sc of production.scenes) {
      if (!sc.reviewed) production.toggleSceneReviewed(sc.id);
    }
    invokeMock.mockResolvedValueOnce({
      ok: true,
      revision: null,
      draft_seq: null,
      data: {
        target_dir: 'E:\\StudioOutput\\safe_course_v2',
        index: {
          bundle_name: 'safe_course',
          exported_at: '2026-12-14T12:00:00Z',
          reviewer: '主审员',
          media_bundle_sha256: 'media-sha',
          files: [],
        },
      },
    });
    const exported = await production.runBackendExport({
      bundleName: 'safe_course',
      sourceFiles: [['course.mp4', 'E:\\tmp\\course.mp4']],
      outputParentDir: 'E:\\StudioOutput',
      mediaBundleSha256: 'media-sha',
      reviewer: '主审员',
    });
    expect(exported).toBe(true);
    expect(production.lastExportTargetDir).toBe('E:\\StudioOutput\\safe_course_v2');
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
    await libWrapper.find('#legacy-dir-input').setValue('E:\\Legacy\\Safety2025');
    await libWrapper.find('.legacy-input-group button').trigger('click');
    await vi.waitFor(() => {
      expect(libWrapper.text()).toContain('browser_preview');
    });
  });
});
