import { mount, flushPromises } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { webcrypto } from 'node:crypto';
import StartView from '../views/StartView.vue';
import PreviewPlayer from '../components/PreviewPlayer/PreviewPlayer.vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { containRect, imagePoint, annotationStyle, boundedAnnotation } from '../components/PreviewPlayer/imageGeometry';
import type { ProjectSummary } from '../ipc/types';
const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

describe('audit regressions (fictional bytes, no model or Office)', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    invoke.mockReset();
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    vi.stubGlobal('crypto', webcrypto);
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  it('uses source image coordinates for 4:3, 16:9 and portrait frames, rejects letterbox clicks, clamps crops', () => {
    const f = containRect(1600, 900, 4, 3)!;
    expect(f).toEqual({ x: 200, y: 0, w: 1200, h: 900 });
    expect(imagePoint(320, 270, f)).toEqual({ x: .1, y: .3 });
    expect(imagePoint(50, 270, f)).toBeNull();
    expect(imagePoint(50, 270, f, true)?.x).toBe(0);
    expect(annotationStyle({ x: .1, y: .3, w: .2, h: .1 }, f, 1600, 900))
      .toEqual({ left: '20%', top: '30%', width: '15%', height: '10%' });
    expect(imagePoint(160, 90, containRect(800, 450, 16, 9)!)).toEqual({ x: .2, y: .2 });
    expect(imagePoint(400, 0, containRect(800, 450, 3, 4)!)?.y).toBe(0);
    const safe = boundedAnnotation({ x: .987, y: .99, w: .2, h: .1 });
    expect(safe.x + safe.w).toBeLessThanOrEqual(1);
    expect(safe.y + safe.h).toBeLessThanOrEqual(1);
  });

  it('maps actual PreviewPlayer drawing and overlay to the visible 4:3 image instead of the whiteboard', async () => {
    const session = useImportSessionStore(); session.loadDemoDeck();
    const editor = useEditorStore(); editor.loadDefaultDemo();
    const unit = editor.units[0]!;
    const slide = { ...session.slides[0]!, missingImage: false,
      imageDataUrl: 'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAQAAAADCAIAAAA7ljmRAAAADElEQVR4nGNgIAoAAAAnAAHKRxGqAAAAAElFTkSuQmCC' };
    const wrapper = mount(PreviewPlayer, { props: {
      slide, unit, mode: 'script', isPlaying: false, playbackRate: 1, subtitleMode: 'soft_track',
      showSubtitles: false, annotations: [{ id: 'source-mark', kind: 'circle', label: '测试', page: unit.page,
        unitId: unit.id, triggerWord: '', coordinateSpace: 'image-v1', x:.1, y:.3, w:.2, h:.1 }],
    } });
    const stage = wrapper.get('.slide-inner');
    vi.spyOn(stage.element, 'getBoundingClientRect').mockReturnValue(new DOMRect(0, 0, 1600, 900));
    const img = wrapper.get('.stage-slide-img').element as HTMLImageElement;
    Object.defineProperty(img, 'naturalWidth', { value: 4 });
    Object.defineProperty(img, 'naturalHeight', { value: 3 });
    await wrapper.get('.stage-slide-img').trigger('load');
    const overlay = wrapper.get('.ann-overlay').element as HTMLElement;
    expect(overlay.style.left).toBe('20%');
    expect(overlay.style.width).toBe('15%');
    await wrapper.get('.brush-pill').trigger('click');
    await stage.trigger('pointerdown', { clientX: 50, clientY: 270 });
    await stage.trigger('pointerup', { clientX: 50, clientY: 270 });
    expect(wrapper.emitted('addAnnotationAt')).toBeUndefined();
    await stage.trigger('pointerdown', { clientX: 320, clientY: 270 });
    await stage.trigger('pointermove', { clientX: 560, clientY: 360 });
    await stage.trigger('pointerup', { clientX: 560, clientY: 360 });
    const drawn = wrapper.emitted('addAnnotationAt')?.[0]?.[3] as { x: number; y: number; w: number; h: number };
    expect(drawn.x).toBeCloseTo(.1);
    expect(drawn.y).toBeCloseTo(.3);
    expect(drawn.w).toBeCloseTo(.2);
    expect(drawn.h).toBeCloseTo(.1);
    wrapper.unmount();
  });

  it('restores model provenance only with the exact undone text; default marks use segment head', () => {
    const session = useImportSessionStore(); session.loadDemoDeck();
    const editor = useEditorStore(); editor.loadDefaultDemo();
    const u = editor.units[0]!;
    const original = u.narration;
    const source = '11111111-2222-4333-8444-555555555555:P1';
    u.model_source = source;
    editor.updateUnitNarration(u.id, '改变原句');
    expect(u.model_source).toBeUndefined();
    editor.updateUnitTtsInput(u.id, '改变读音');
    expect(editor.undoLastEdit()).toBe(true);
    expect(editor.undoLastEdit()).toBe(true);
    expect(u.narration).toBe(original);
    expect(u.model_source).toBe(source);
    editor.updateUnitTtsInput(u.id, '新的读法');
    expect(editor.undoLastEdit()).toBe(true);
    expect(u.model_source).toBe(source);
    editor.addAnnotation(u.page, u.id, 'circle');
    const ann = editor.annotations.at(-1)!;
    expect(ann.triggerWord).toBe('');
    expect(ann.coordinateSpace).toBe('image-v1');
    editor.updateAnnotationCoords(ann.id, { triggerWord: '绝不会有的长句' });
    expect(editor.annotationTriggerProblems.some(a => a.id === ann.id)).toBe(true);
    editor.updateAnnotationCoords(ann.id, { triggerWord: ' ' });
    expect(editor.annotationTriggerProblems.some(a => a.id === ann.id)).toBe(false);
    editor.addAnnotationAt(u.page, u.id, 'highlight', { x: .99, y: .99, w: .2, h: .2 });
    const edge = editor.annotations.at(-1)!;
    expect(edge.x + edge.w).toBeLessThanOrEqual(1);
  });

  it('checks duplicates before any import writes; open/cancel 3 times and copy only on consent', async () => {
    const bytes = new TextEncoder().encode('fictional-ppt-placeholder');
    const sha = Buffer.from(await webcrypto.subtle.digest('SHA-256', bytes)).toString('hex');
    const existing: ProjectSummary = { id: 'old', title: '已有', root_ref: 'old-project', source_sha: sha,
      active_rev: 1, last_good_rev: null, last_step: 'script', last_unit: null, updated_at: 'test', archived_at: null };
    invoke.mockImplementation((cmd: string, args: { req?: { body?: { project_slug?: string } } }) => {
      if (cmd === 'project_list') return { ok: true, data: [existing] };
      if (cmd === 'deck_import_bytes') return { ok: true, data: {
        snapshot: { original_name: '虚构.pptx', snapshot_path: 'fake/' + args.req?.body?.project_slug, sha256: sha, bytes: bytes.length },
        page_count: 1, slides: [{ page: 1, slide_id: 22, title: '虚构', body_text: '', source_notes: '', has_chart: false,
          has_staticized_animation: false, missing_image: true }],
      }};
      throw new Error('unexpected IPC ' + cmd);
    });
    const session = useImportSessionStore();
    const wrapper = mount(StartView, { props: { projects: [], readOnlyStore: false, lastError: null } });
    const input = wrapper.get('input[type=file]');
    const choose = async () => {
      Object.defineProperty(input.element, 'files', { configurable: true, value: [new File([bytes], '虚构.pptx')] });
      await input.trigger('change'); await flushPromises();
      await vi.waitFor(() => expect(wrapper.find('[role=alertdialog]').exists()).toBe(true));
    };
    for (let i=0; i<3; i++) {
      await choose();
      await wrapper.get('[role=alertdialog] button.btn-secondary').trigger('click');
      expect(wrapper.emitted('resumeProject')?.at(-1)?.[0]).toEqual(existing);
      await choose();
      await wrapper.get('[role=alertdialog] button.btn-ghost').trigger('click');
      expect(session.duplicateConflict).toBeNull();
    }
    expect(invoke.mock.calls.filter(c => c[0] === 'deck_import_bytes')).toHaveLength(0);
    await choose();
    await wrapper.get('[role=alertdialog] button.btn-primary').trigger('click');
    await flushPromises();
    await vi.waitFor(() => expect(wrapper.emitted('openIntake')).toBeTruthy());
    expect(invoke.mock.calls.filter(c => c[0] === 'deck_import_bytes')).toHaveLength(1);
    expect(session.deckTitle).toBe('虚构-副本');
    wrapper.unmount();
  });
});
