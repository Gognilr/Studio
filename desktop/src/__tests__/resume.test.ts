import { flushPromises, mount, type VueWrapper } from '@vue/test-utils';
import { createHash } from 'node:crypto';
import { createPinia, disposePinia, setActivePinia, type Pinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import App from '../App.vue';
import { createProject, saveDraft, type OpenProjectResult } from '../ipc/client';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { useProductionStore } from '../stores/production';
import { useStudioStore } from '../stores/studio';

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }));

const sha = 'e'.repeat(64);
// Synthetic 4 × 3 black slide, generated from an RGB buffer (no user material).
const pagePng = 'iVBORw0KGgoAAAANSUhEUgAAAAQAAAADCAIAAAA7ljmRAAAADElEQVR4nGNgIAoAAAAnAAHKRxGqAAAAAElFTkSuQmCC';
const pageHash = 'd3a67710b6bcc7b5cb13cfa10d2fd256d372a44903e1c4056f00fabba1a073c0';
const pageFile = () => new File([Uint8Array.from(atob(pagePng), (c) => c.charCodeAt(0))], 'slide_014.PNG', { type: 'image/png' });
const pageReceipt = { page: 1, slide_id: 825, source_sha256: sha, sha256: pageHash, width: 4, height: 3, aspect_mismatch: true };
const fixture = (): OpenProjectResult => ({
  project: {
    id: 'course-A', title: '已存课程', root_ref: 'projects/course-A', source_sha: sha,
    active_rev: 4, last_good_rev: 2, last_step: 'review', last_unit: 'a1',
    updated_at: '2026-12-15T04:00:00Z', archived_at: null,
  },
  draft: {
    schema_version: 1, title: '已存课程', audience: '内训', source_sha256: sha, page_count: 1,
    chapters: [{ id: 2, title: '原始章节' }],
    core_items: [{ id: 'core', text: '原始要点', page: 1, quote: '引用原文' }],
    critical_phrases: ['关键句'], protected_terms: ['保留词'],
    units: [{
      id: 'a1', page: 1, chapter: 2, kind: 'lecture', narration: '磁盘上的修订讲稿',
      tts_input: '磁盘上的读法', core_ids: ['core'], reference: 'emphasis', speed: 1,
      temperature: 0.8, pause_after_ms: 350, thinking_ms: 0, seed: 42, locked: false,
      visual: { marks: [], board: { title: '原板书', flow: false, items: [{ text: '要点' }] } },
    }],
  },
  read_only: false,
  workspace: {
    source_slug: 'deck-a', last_unit: 'a1', last_step: 'script', teaching_style: 'interactive',
    reviewed_ids: ['a1'], annotations: [],
  },
  deck: {
    snapshot: { original_name: '课件.pptx', snapshot_path: 'synthetic/decks/deck-a/source.pptx', sha256: sha, bytes: 123 },
    page_count: 1,
    slides: [{
      page: 1, slide_id: 825, title: '原封面', source_notes: '原备注，不是讲稿', body_text: '幻灯片文字',
      has_chart: false, has_staticized_animation: false, missing_image: false,
    }],
  },
});

const ok = <T>(data: T, revision: number | null = null, draft_seq: number | null = null) =>
  ({ ok: true, data, revision, draft_seq });
const fail = (code: string) => ({ ok: false, error: { code, message: '模拟写入失败' } });
function saveShortcut() {
  const event = new KeyboardEvent('keydown', { key: 's', ctrlKey: true, cancelable: true });
  window.dispatchEvent(event);
  expect(event.defaultPrevented).toBe(true);
}
function requests(command: string) {
  return invokeMock.mock.calls.filter(([name]) => name === command).map(([, args]) => args.req);
}

describe('Project entry points and receipt-driven persistence', () => {
  let pinia: Pinia;
  let wrapper: VueWrapper;
  let opened: OpenProjectResult;

  beforeEach(async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    pinia = createPinia();
    setActivePinia(pinia);
    opened = fixture();
    invokeMock.mockReset().mockImplementation((cmd, args) => {
      if (cmd === 'runtime_probe') return ok({ os: 'win', arch: 'test', read_only_store: false });
      if (cmd === 'project_list') return ok([opened.project]);
      if (cmd === 'legacy_list_copies') return ok([]);
      if (cmd === 'project_open') return ok(opened, opened.project.active_rev, 9);
      const { req } = args;
      if (cmd === 'draft_save') return ok(req.draft_seq + 1, req.base_revision, req.draft_seq + 1);
      if (cmd === 'project_save_workspace') return ok(req.draft_seq, req.base_revision, req.draft_seq);
      if (cmd === 'deck_import_bytes') return ok(opened.deck);
      if (cmd === 'project_create') return ok({
        ...opened.project, id: 'new-project', title: req.body.title, active_rev: 1,
        source_sha: req.body.source_sha256, last_step: 'intake',
      }, 1, 1);
      throw new Error('Unexpected IPC ' + cmd);
    });
    wrapper = mount(App, { attachTo: document.body, global: { plugins: [pinia] } });
    await flushPromises();
  });

  afterEach(() => {
    wrapper.unmount();
    disposePinia(pinia);
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    vi.restoreAllMocks();
  });

  it('saves the current selection and audience after refusing a review of a damaged replacement', async () => {
    opened.project.active_rev = 1;
    opened.workspace!.slide_images = {1: pageHash};
    opened.deck!.slides[0]!.missing_image = true;
    await openRecent();
    const editor = useEditorStore(), session = useImportSessionStore();
    const original = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd,args) => {
      if (cmd === 'project_save_workspace' && args.req.body.reviewed_ids.includes('a1')) {
        return fail('WORKSPACE_SAVE_FAILED');
      }
      return original(cmd,args);
    });
    expect(editor.unreviewedCount).toBe(1);
    await wrapper.get('button.review-btn').trigger('click');
    expect(await editor.saveCurrentDraft()).toBe(false);
    expect(editor.saveState).toBe('error');
    await wrapper.get('button.review-btn').trigger('click');
    session.audience = '新班次';
    expect(await editor.saveCurrentDraft()).toBe(true);
    const attempts = requests('project_save_workspace');
    expect(attempts.map(r => r.body.reviewed_ids)).toEqual([['a1'], []]);
    expect(attempts.at(-1)?.body.slide_images[1]).toBe(pageHash);
    expect(requests('draft_save').at(-1)?.body.draft.audience).toBe('新班次');
    expect(editor.saveState).toBe('saved');
  });

  it('archives, finds and restores the same course from Library, and removes archived rows from Home', async () => {
    const listCalls = invokeMock.mock.calls.filter(([cmd]) => cmd === 'project_list');
    expect(listCalls[0]?.[1]).toEqual({ includeArchived: true });
    await wrapper.get('.footer-left button').trigger('click');
    invokeMock.mockResolvedValueOnce(ok('2026-12-23T12:00:00Z'));
    await wrapper.get('.row-actions button:last-child').trigger('click');
    await flushPromises();
    expect(requests('project_set_archived')[0]).toMatchObject({ v: 1, project_id: 'course-A',
      body: { archived: true, expected_update: opened.project.updated_at } });
    expect(wrapper.find('.row').exists()).toBe(false);
    expect(useStudioStore().projects).toHaveLength(0);
    await wrapper.get('.chk input').setValue(true);
    expect(wrapper.get('.archive-badge').text()).toBe('已归档');
    expect(wrapper.get('.row-actions').text()).toBe('恢复');
    invokeMock.mockResolvedValueOnce(ok('2026-12-23T12:01:00Z'));
    await wrapper.get('.row-actions button').trigger('click');
    await flushPromises();
    expect(requests('project_set_archived')[1]).toMatchObject({ project_id: 'course-A',
      body: { archived: false, expected_update: '2026-12-23T12:00:00Z' } });
    expect(useStudioStore().projects.map(p => p.id)).toEqual(['course-A']);
    expect(wrapper.get('.row-actions button').text()).toBe('打开');
    expect(requests('project_open')).toHaveLength(0);
  });

  it('keeps the row active on a rejected archive and disables writes for a read-only library', async () => {
    await wrapper.get('.footer-left button').trigger('click');
    await flushPromises();
    expect(requests('legacy_list_copies')).toHaveLength(1);
    invokeMock.mockResolvedValueOnce(fail('PROJECT_BUSY'));
    await wrapper.get('.row-actions button:last-child').trigger('click');
    await flushPromises();
    expect(wrapper.get('.library-view [role="alert"]').text()).toContain('模拟写入失败');
    expect(wrapper.find('.row').exists()).toBe(true);
    expect(wrapper.find('.archive-badge').exists()).toBe(false);
    const studio = useStudioStore();
    studio.probe = { ...studio.probe!, read_only_store: true };
    await flushPromises();
    expect(wrapper.get('.row-actions button:last-child').attributes('disabled')).toBeDefined();
  });

  async function openRecent() {
    await wrapper.get('.resume-row button').trigger('click');
    await flushPromises();
  }

  it('retains the selected course, filter, scroll and keyboard focus after returning to a 100-course library', async () => {
    const rows = Array.from({length:100}, (_, index) => ({
      ...opened.project, id:'synthetic-'+index, title:'虚构培训专题 '+index,
    }));
    const keep = invokeMock.getMockImplementation()!;
    invokeMock.mockImplementation((cmd,args) => {
      if (cmd === 'project_list') return ok(rows);
      if (cmd === 'project_open') return ok({...opened,project:rows[98]}, opened.project.active_rev, 9);
      return keep(cmd,args);
    });
    await useStudioStore().refreshProjects();
    await wrapper.get('.footer-left button').trigger('click');
    await flushPromises();
    expect(wrapper.findAll('.resume-row')).toHaveLength(100);
    await wrapper.get('.resume-search').setValue('虚构培训');
    wrapper.get('ul.resume-list').element.scrollTop = 360;
    await wrapper.get('[data-open="synthetic-98"]').trigger('click'); await flushPromises();
    expect(wrapper.find('.library-view').exists()).toBe(false);
    await wrapper.get('.brand-home-btn').trigger('click'); await flushPromises();
    expect(wrapper.find('.library-view').exists()).toBe(true);
    expect((wrapper.get('.resume-search').element as HTMLInputElement).value).toBe('虚构培训');
    expect(wrapper.get('ul.resume-list').element.scrollTop).toBe(360);
    expect(document.activeElement?.getAttribute('data-open')).toBe('synthetic-98');
  });

  it('keeps unchanged saves at the same version and asks to review an alternate reading', async () => {
    await openRecent();
    const editor = useEditorStore();
    const old = editor.draftSeq;
    for (let i = 0; i < 3; i++) {
      saveShortcut(); await flushPromises();
    }
    expect(editor.draftSeq).toBe(old);
    expect(requests('draft_save')).toHaveLength(0);
    editor.updateUnitTtsInput('a1', '可以开门');
    expect(editor.selectedUnit?.reviewed).toBe(false);
    expect(editor.undoLastEdit()).toBe(true);
    expect(editor.selectedUnit?.reviewed).toBe(false);
  });

  it('reports known capability gaps and read-only state instead of claiming the runtime is ready', async () => {
    const studio = useStudioStore();
    const base = { app_version: 'test', os: 'windows', arch: 'x64', read_only_store: false };
    studio.probe = { ...base, capabilities: [
      { id: 'office', label: 'Office', level: 'degradable', status: 'not_probed', detail: '', repair_hint: '' },
    ] };
    await flushPromises();
    expect(wrapper.get('.footer-status .status-dot').classes()).toContain('normal');
    expect(wrapper.get('.footer-status .status-msg').text()).toContain('未验证');
    const item = { id: 'voice', label: 'voice', level: 'degradable', status: 'missing', detail: '', repair_hint: '' };
    studio.probe = { ...base, capabilities: [item] };
    await flushPromises();
    expect(wrapper.get('.footer-status .status-dot').classes()).toContain('warn');
    expect(wrapper.get('.footer-status .status-msg').text()).toContain('1 项环境能力不可用');
    studio.probe = { ...base, capabilities: [{ ...item, status: 'ok' }] };
    await flushPromises();
    expect(wrapper.get('.footer-status .status-dot').classes()).toContain('ok');
    expect(wrapper.get('.footer-status .status-msg').text()).toContain('环境检查通过');
    studio.probe = { ...base, read_only_store: true, capabilities: [{ ...item, status: 'ok' }] };
    await flushPromises();
    expect(wrapper.get('.footer-status .status-dot').classes()).toContain('warn');
    expect(wrapper.get('.footer-status .status-msg').text()).toContain('只读');
  });

  it('opens the real draft, not the launcher title or a demo, and queues mutations during Ctrl+S', async () => {
    await openRecent();
    const session = useImportSessionStore();
    const editor = useEditorStore();
    expect(requests('project_open')[0]).toMatchObject({ v: 1, project_id: 'course-A' });
    expect(session.demoMode).toBe(false);
    expect(session.slides[0]?.sourceNotes).toBe('原备注，不是讲稿');
    expect(session.slides[0]?.missingImage).toBe(true);
    expect(editor.selectedUnit?.narration).toBe('磁盘上的修订讲稿');
    expect(editor.selectedUnit?.reviewed).toBe(true);
    expect(wrapper.get('.save-badge').text()).toBe('已载入');
    expect(wrapper.findAll('.step-btn').map((b) => b.attributes('disabled') !== undefined))
      .toEqual([false, false, true, true, true]);
    expect(requests('draft_save')).toHaveLength(0);
    editor.setUnitAudio('a1', 'data:audio/wav;base64,AA==', 400);
    session.slides[0]!.sampleGenerated = true;
    editor.frozenPlanSha256 = 'stale-plan';
    await wrapper.get('textarea.cue-textarea').setValue('首次修订');
    expect(editor.selectedUnit?.audioDataUrl).toBeUndefined();
    expect(editor.selectedUnit?.tts_input).toBeUndefined();
    expect(editor.selectedUnit?.reviewed).toBe(false);
    expect(session.slides[0]?.sampleGenerated).toBe(false);
    expect(editor.frozenPlanSha256).toBeNull();
    expect(wrapper.get('.save-badge').text()).toContain('未保存');

    let finish!: (ack: unknown) => void;
    invokeMock.mockImplementationOnce(() => new Promise((resolve) => { finish = resolve; }));
    saveShortcut();
    saveShortcut();
    expect(requests('draft_save')).toHaveLength(1);
    expect(editor.saveState).toBe('saving');
    await wrapper.get('textarea.cue-textarea').setValue('在保存期间再次修订');
    finish(ok(10, 4, 10));
    await flushPromises();
    expect(requests('draft_save')).toMatchObject([
      { project_id: 'course-A', base_revision: 4, draft_seq: 9,
        body: { draft: { units: [{ narration: '首次修订' }] } } },
      { project_id: 'course-A', base_revision: 4, draft_seq: 10,
        body: { draft: { units: [{ narration: '在保存期间再次修订' }] } } },
    ]);
    const last = requests('draft_save')[1].body.draft;
    expect(last.chapters).toEqual(opened.draft.chapters);
    expect(last.core_items).toEqual(opened.draft.core_items);
    expect(last.protected_terms).toEqual(opened.draft.protected_terms);
    expect(last.units[0].visual).toEqual(opened.draft.units[0]!.visual);
    expect(last.units[0]).not.toHaveProperty('audioDataUrl');
    expect(requests('project_save_workspace')[1].body.reviewed_ids).toEqual([]);
    expect(editor.activeRevision).toBe(4);
    expect(editor.draftSeq).toBe(11);
    expect(wrapper.get('.save-badge').text()).toBe('已保存');
  });

  it('does not lose local text or claim success after autosave conflict, even when closing', async () => {
    await openRecent();
    const editor = useEditorStore();
    invokeMock.mockResolvedValueOnce(fail('REVISION_CONFLICT'));
    await wrapper.get('textarea.cue-textarea').setValue('只在本窗口');
    await vi.waitFor(() => expect(editor.saveState).toBe('conflict'), { timeout: 2500 });
    expect(editor.draftSeq).toBe(9);
    expect(editor.conflictLocalDraft?.text).toBe('只在本窗口');
    const confirm = vi.spyOn(window, 'confirm').mockReturnValue(false);
    await wrapper.get('.brand-home-btn').trigger('click');
    await flushPromises();
    expect(confirm).toHaveBeenCalledOnce();
    await wrapper.get('.conflict-box button').trigger('click');
    expect(editor.saveState).toBe('dirty');
    expect(editor.units[0]?.narration).toBe('只在本窗口');
    expect(requests('draft_save')).toHaveLength(1);
    expect(requests('project_save_workspace')).toHaveLength(0);
  });

  it('retries only missing editor metadata at the acknowledged seq and rejects incorrect receipts', async () => {
    await openRecent();
    const editor = useEditorStore();
    const session = useImportSessionStore();
    editor.setUnitAudio('a1', 'data:audio/wav;base64,AA==', 1111);
    session.slides[0]!.sampleGenerated = true;
    await wrapper.get('.tts-input').setValue('更新读音');
    expect(editor.selectedUnit?.reviewed).toBe(false);
    expect(editor.selectedUnit?.audioDataUrl).toBeUndefined();
    expect(session.slides[0]!.sampleGenerated).toBe(false);
    invokeMock.mockResolvedValueOnce(ok(10, 4, 10)).mockResolvedValueOnce(fail('WORKSPACE_SAVE_FAILED'));
    saveShortcut();
    await flushPromises();
    expect(editor.saveState).toBe('error');
    expect(editor.draftSeq).toBe(10);
    expect(wrapper.text()).toContain('编排状态未保存');
    saveShortcut();
    await flushPromises();
    expect(editor.saveState).toBe('saved');
    expect(requests('draft_save')).toHaveLength(1);
    expect(requests('project_save_workspace').map((r) => r.draft_seq)).toEqual([10, 10]);
    await wrapper.get('.tts-input').setValue('再次修改');
    invokeMock.mockResolvedValueOnce(ok(11, 11, 11));
    saveShortcut();
    await flushPromises();
    expect(editor.saveState).toBe('error');
    expect(editor.activeRevision).toBe(4);
    expect(editor.draftSeq).toBe(10);
  });

  it('keeps a reopened project on the production console during an outage and releases library navigation only after terminal confirmation',async()=>{
    const original=invokeMock.getMockImplementation()!;
    let connected=false;
    invokeMock.mockImplementation((cmd,args)=>{
      if(cmd==='project_resume_media')return ok({sample:null,production:{job_id:'j-1',project_id:'course-A',revision:4,kind:'full_render',state:'running',last_seq:1,attempt:1,error_code:null}},4,9);
      if(cmd==='job_events'){
        if(!connected)throw Error('虚构断联');
        return ok(['running','cancelled'].map((status,i)=>({v:1,job_id:'j-1',project_id:'course-A',revision:4,seq:i+1,stage:'render',status,done:0,total:null,event:'fixture'})),4,9);
      }
      return original(cmd,args);
    });
    await openRecent();const prod=useProductionStore();
    expect(prod.activeJobId).toBe('j-1');expect(useStudioStore().activeStep).toBe('produce');
    await wrapper.get('.brand-home-btn').trigger('click');await flushPromises();
    expect(wrapper.text()).toContain('尚未确认原任务结束，不能离开');
    await wrapper.get('footer .btn-secondary').trigger('click');await flushPromises();
    expect(useStudioStore().activeStep).toBe('produce');
    expect(requests('project_open')).toHaveLength(1);
    connected=true;await wrapper.findAll('button').find(b=>b.text()==='重新核取任务事件')!.trigger('click');await flushPromises();
    expect(prod.isActiveJob).toBe(false);
    await wrapper.get('.brand-home-btn').trigger('click');await flushPromises();
    await wrapper.get('.footer-left button').trigger('click');await flushPromises();
    expect(wrapper.find('.library-view').exists()).toBe(true);expect(requests('job_start')).toHaveLength(0);
  });
  it('switches via the project library with no stale production/review state and no writes in read-only mode', async () => {
    await openRecent();
    const prod = useProductionStore();
    const session = useImportSessionStore();
    const studio = useStudioStore();
    const editor = useEditorStore();
    prod.state = 'completed';
    prod.lastExportTargetDir = 'other-project';
    prod.activeJobId = 'job-old';
    prod.exportCompleted = true;
    prod.doneCount = 8;
    prod.resetReviewAndExport();
    prod.exportCompleted = true;
    prod.lastExportTargetDir = 'other-project';
    session.authorizedProvider = 'deepseek';
    session.lastScopeSha = 'external-scope';
    await wrapper.get('.brand-home-btn').trigger('click');
    await flushPromises();
    await wrapper.get('.footer-left button').trigger('click');
    opened = { ...fixture(), read_only: true, workspace: null, deck: null };
    opened.draft.units[0]!.narration = '只读项目草稿';
    await wrapper.get('.library-view .row button').trigger('click');
    await flushPromises();
    expect(editor.selectedUnit?.narration).toBe('只读项目草稿');
    expect(session.sourceMissing).toBe(true);
    expect(session.slides[0]?.sourceNotes).toBe('');
    expect(wrapper.text()).toContain('原课件快照缺失');
    expect(wrapper.text()).toContain('只读');
    expect(wrapper.get('.cue-textarea').attributes('disabled')).toBeDefined();
    expect(prod.state).toBe('idle');
    expect(prod.activeJobId).toBeNull();
    expect(prod.doneCount).toBe(0);
    expect(prod.lastExportTargetDir).toBeNull();
    expect(prod.exportCompleted).toBe(false);
    expect(prod.scenes).toEqual([]);
    expect(prod.issues).toEqual([]);
    expect(studio.activeStep).toBe('script');
    expect(session.authorizedProvider).toBeNull();
    expect(session.lastScopeSha).toBeNull();
    expect(editor.unreviewedCount).toBe(1);
    editor.updateUnitNarration('a1', '不得生效');
    saveShortcut();
    expect(requests('draft_save')).toHaveLength(0);
    expect(editor.selectedUnit?.narration).toBe('只读项目草稿');
  });

  it('imports a hash-matched duplicate as a real independent project and preserves a long Unicode script exactly', async () => {
    const notes = '这是原文。'.repeat(120) + '🧪\n第二段，完整保留。'.repeat(65);
    opened.deck!.slides[0]!.source_notes = notes;
    const digest = createHash('sha256').update('mock-pptx').digest('hex');
    opened.project.source_sha = digest;
    opened.deck!.snapshot.sha256 = digest;
    const input = wrapper.get('input[type=file]');
    Object.defineProperty(input.element, 'files', { value: [new File(['mock-pptx'], '不同名字.pptx')] });
    await input.trigger('change');
    await vi.waitFor(() => expect(wrapper.find('.duplicate-box').exists()).toBe(true));
    expect(requests('project_create')).toHaveLength(0);
    expect(requests('deck_import_bytes')).toHaveLength(0);
    await wrapper.get('.duplicate-box .btn-primary').trigger('click');
    await vi.waitFor(() => expect(requests('project_save_workspace')).toHaveLength(1));
    await flushPromises();
    const session = useImportSessionStore();
    const editor = useEditorStore();
    expect(session.demoMode).toBe(false);
    expect(session.deckTitle).toBe('课件-副本');
    expect(editor.units.length).toBeGreaterThan(1);
    expect(editor.units.map((u) => u.narration).join('')).toBe(notes);
    expect(editor.unreviewedCount).toBe(editor.units.length);
    expect(editor.units.every((u) => u.page === 1 && u.core_ids[0] === 'c-p1')).toBe(true);
    expect(editor.projectId).toBe('new-project');
    expect(editor.activeRevision).toBe(1);
    expect(editor.draftSeq).toBe(1);
    expect(requests('project_create')).toHaveLength(1);
    expect(requests('project_save_workspace')[0].body.source_slug).toBe(requests('deck_import_bytes')[0].body.project_slug);
    expect(requests('draft_save')).toHaveLength(0);
    expect(editor.saveState).toBe('saved');
  });

  it('applies the selected PNG to the requested logical page and saves only its digest with the project', async () => {
    opened.workspace!.last_step = 'intake';
    await openRecent();
    const session = useImportSessionStore();
    const editor = useEditorStore();
    const button = wrapper.get('.missing-item button');
    expect(button.attributes('disabled')).toBeUndefined();
    expect(wrapper.find('.slide-thumb-img').exists()).toBe(false);
    await button.trigger('click');
    const picker = wrapper.get('input[aria-label="选择页面 PNG"]');
    Object.defineProperty(picker.element, 'files', { value: [pageFile()] });
    invokeMock.mockResolvedValueOnce(ok(pageReceipt));
    await picker.trigger('change');
    await vi.waitFor(() => expect(requests('project_save_workspace')).toHaveLength(1));
    expect(requests('deck_stage_image')[0].body).toEqual({
      source_slug: 'deck-a', source_sha256: sha, page: 1, slide_id: 825, bytes_base64: pagePng,
    });
    expect(wrapper.get('.slide-thumb-img').attributes('src')).toBe('data:image/png;base64,' + pagePng);
    expect(wrapper.find('.missing-item').exists()).toBe(false);
    expect(wrapper.text()).toContain('分辨率偏低');
    expect(wrapper.text()).toContain('比例不一致');
    expect(session.slides[0]?.missingImage).toBe(false);
    expect(editor.unreviewedCount).toBe(1);
    const saved = requests('project_save_workspace')[0];
    expect(saved.body.slide_images).toEqual({ 1: pageHash });
    expect(JSON.stringify(saved)).not.toContain(pagePng);
    expect(saved.body.reviewed_ids).toEqual([]);
    expect(editor.saveState).toBe('saved');
    await wrapper.get('.brand-home-btn').trigger('click');
    await flushPromises();
    expect(session.slideImages).toEqual({});
    opened.workspace = saved.body;
    opened.deck!.slides[0]!.image_data_url = 'data:image/png;base64,' + pagePng;
    await openRecent();
    expect(session.slideImages).toEqual({ 1: pageHash });
    expect(session.missingImagePages).toHaveLength(0);
    expect(wrapper.get('.slide-thumb-img').attributes('src')).toBe('data:image/png;base64,' + pagePng);
  });

  it('keeps a damaged manual selection when saving only audience at seq 9 to 10', async () => {
    opened.workspace!.slide_images = {1: pageHash};
    opened.deck!.slides[0]!.missing_image = true;
    await openRecent();
    const editor = useEditorStore(), session = useImportSessionStore();
    session.audience = '新学员';
    expect(await editor.saveCurrentDraft()).toBe(true);
    const saved = requests('project_save_workspace').at(-1);
    expect(saved.draft_seq).toBe(10);
    expect(saved.body.slide_images).toEqual({1:pageHash});
    expect(saved.body.reviewed_ids).toEqual([]);
    expect(session.missingImagePages).toHaveLength(1);
  });

  it('preserves an existing image on cancelled replacement and restores the verified original only after confirmation',async()=>{
    opened.workspace!.last_step='intake';opened.workspace!.slide_images={1:pageHash};
    opened.deck!.slides[0]!.image_data_url='data:image/png;base64,'+pagePng;
    opened.deck!.slides[0]!.missing_image=false;await openRecent();
    const click=async(t:string)=>{await wrapper.findAll('button').find(b=>b.text()===t)!.trigger('click');await flushPromises()};
    const session=useImportSessionStore();
    await click('更换本页图片');
    const input=wrapper.get('input[aria-label="选择页面 PNG"]');
    Object.defineProperty(input.element,'files',{value:[pageFile()]});await input.trigger('change');
    await click('取消');expect(requests('deck_stage_image')).toHaveLength(0);
    expect(session.slideImages[1]).toBe(pageHash);
    await click('恢复原页图');expect(requests('deck_original_image')).toHaveLength(0);
    invokeMock.mockResolvedValueOnce(ok(null));await click('确认本页更改');
    await vi.waitFor(()=>expect(requests('project_save_workspace')).toHaveLength(1));
    expect(requests('deck_original_image')[0].body).toEqual({page:1,source_slug:'deck-a',source_sha256:sha,slide_id:825});
    expect(session.missingImagePages).toHaveLength(1);expect(session.slideImages[1]).toBeUndefined();
  });

  it.each([true, false])('does not create a draft change for identical PNG bytes (repair=%s)', async (repair) => {
    opened.workspace!.slide_images = repair ? {1:pageHash} : {};
    opened.deck!.slides[0]!.missing_image = repair;
    opened.deck!.slides[0]!.image_data_url = repair ? undefined : 'data:image/png;base64,'+pagePng;
    await openRecent();
    const session = useImportSessionStore(), editor = useEditorStore();
    const pending = editor.unreviewedCount;
    invokeMock.mockResolvedValueOnce(ok(pageReceipt));
    expect(await session.addSlideImage(1,pageFile())).toBe(false);
    expect(session.slides[0]!.missingImage).toBe(false);
    expect(session.slideImages).toEqual(repair?{1:pageHash}:{});
    expect(editor.unreviewedCount).toBe(pending);
    expect(requests('draft_save')).toHaveLength(0);
  });

  it('keeps missing pages on rejected PNGs, mismatched receipts or late replies after switching projects', async () => {
    opened.workspace!.last_step = 'intake';
    await openRecent();
    const session = useImportSessionStore();
    invokeMock.mockResolvedValueOnce(fail('DECK_IMAGE_FAILED'));
    expect(await session.addSlideImage(1, pageFile())).toBe(false);
    expect(session.imageNotice).toContain('模拟写入失败');
    invokeMock.mockResolvedValueOnce(ok({ ...pageReceipt, slide_id: 12 }));
    expect(await session.addSlideImage(1, pageFile())).toBe(false);
    expect(session.missingImagePages).toHaveLength(1);
    let complete!: () => void;
    invokeMock.mockImplementationOnce(() => new Promise((resolve) => { complete = () => resolve(ok(pageReceipt)); }));
    const late = session.addSlideImage(1, pageFile());
    await vi.waitFor(() => expect(complete).toBeTypeOf('function'));
    session.restoreProject({ ...fixture(), read_only: true });
    complete();
    expect(await late).toBe(false);
    expect(session.slides[0]?.imageDataUrl).toBeUndefined();
    expect(session.slideImages).toEqual({});
    expect(session.canStageImage(1)).toBe(false);
    expect(requests('project_save_workspace')).toHaveLength(0);
  });

  it('does not classify a same-name PPTX with a different SHA as a duplicate or turn it into a demo', async () => {
    opened.deck!.snapshot.original_name = opened.project.title + '.pptx';
    const digest = createHash('sha256').update('mock').digest('hex');
    opened.deck!.snapshot.sha256 = digest;
    const input = wrapper.get('input[type=file]');
    Object.defineProperty(input.element, 'files', { value: [new File(['mock'], opened.deck!.snapshot.original_name)] });
    await input.trigger('change');
    await vi.waitFor(() => expect(requests('project_create')).toHaveLength(1));
    expect(wrapper.find('.duplicate-box').exists()).toBe(false);
    expect(useImportSessionStore().demoMode).toBe(false);
    expect(useImportSessionStore().slides[0]?.title).toBe('原封面');
    expect(requests('project_create')[0].body.source_sha256).toBe(digest);
  });

  it('does not open a different project or manufacture browser save receipts', async () => {
    const other = fixture();
    other.project.id = 'wrong-id';
    invokeMock.mockResolvedValueOnce(ok(other, 4, 9));
    await openRecent();
    expect(wrapper.text()).toContain('未载入');
    expect(useEditorStore().units).toHaveLength(0);
    expect(wrapper.find('.lesson-desk').exists()).toBe(false);
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
    expect((await createProject({ title: '示例', source_sha256: sha, draft: opened.draft })).ok).toBe(false);
    expect((await saveDraft('wrong-id', 1, 1, opened.draft)).ok).toBe(false);
  });
  it('reopens obsolete reviewed readings as pending without changing source or saving', async () => {
    const orig='甲柜出现绛纹，备用柜必须关闭。';
    const spoken='乙柜出现绛纹，备用柜必须关闭。';
    const u=opened.draft.units[0]!;
    opened.draft.units=[
      {...u,narration:orig,tts_input:spoken},
      {...u,id:'a2',narration:'等待6分钟。',tts_input:'等待六分钟。'},
      {...u,id:'a3',narration:'MCP 第二段。',tts_input:'M-C-P 第二段。'},
    ];
    opened.workspace!.reviewed_ids=['a1','a2','a3'];
    await openRecent();
    const editor=useEditorStore();
    expect(editor.units.map(row=>[row.id,row.reviewed])).toEqual([['a1',false],['a2',true],['a3',true]]);
    expect([editor.units[0]!.narration,editor.units[0]!.tts_input]).toEqual([orig,spoken]);
    expect(editor.selectedUnitId).toBe('a1');
    expect(requests('draft_save')).toHaveLength(0);
    expect(requests('project_save_workspace')).toHaveLength(0);
    editor.markUnitReviewed('a1',true);
    expect(editor.units[0]!.reviewed).toBe(false);
  });

  it('persists recovered model provenance after undo and restores it on reopening', async () => {
    const source = '11111111-2222-4333-8444-555555555555:P1';
    opened.workspace!.model_sources = { a1: source };
    await openRecent();
    const editor = useEditorStore();
    const original = editor.units[0]!.narration;
    expect(editor.units[0]!.model_source).toBe(source);
    editor.updateUnitNarration('a1', '修改原稿');
    expect(editor.units[0]!.model_source).toBeUndefined();
    expect(editor.undoLastEdit()).toBe(true);
    expect(editor.units[0]!.narration).toBe(original);
    expect(await editor.saveCurrentDraft()).toBe(true);
    const savedWorkspace = requests('project_save_workspace').at(-1).body;
    const savedDraft = requests('draft_save').at(-1).body.draft;
    expect(savedWorkspace.model_sources).toEqual({ a1: source });
    const receipt = { ...opened, draft: savedDraft, workspace: savedWorkspace };
    const session = useImportSessionStore();
    session.restoreProject(receipt);
    editor.restoreProject(receipt, editor.draftSeq);
    expect(editor.units[0]!.model_source).toBe(source);
    expect(editor.units[0]!.narration).toBe(original);
  });

});
