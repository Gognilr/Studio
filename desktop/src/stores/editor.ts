import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import {
  createDemoAnnotations,
  createDemoUnits,
  createStressUnits,
  type AnnotationBox,
  type AnnotationKind,
  type DemoSlideMeta,
  type DemoUnitExtended,
} from '../fixtures/demoCourse';
import { freezeCourse, importMarkdownScript, saveDraft } from '../ipc/client';
import type { DraftCourse, VoiceTone } from '../ipc/types';

export interface TimelineSpan {
  unitId: string;
  page: number;
  startMs: number;
  endMs: number;
  durationMs: number;
  pauseAfterMs: number;
}

export interface UndoSnapshot {
  unitId: string;
  narration: string;
  tts_input?: string;
}

export interface PendingRedubCandidate {
  unitId: string;
  tone: VoiceTone;
  speed: number;
  pauseAfterMs: number;
  impactSummary: string;
  activeTrack: 'A' | 'B';
}

export const useEditorStore = defineStore('editor', () => {
  const projectId = ref<string>('proj-demo-local');
  const activeRevision = ref<number>(1);
  const draftSeq = ref<number>(0);
  const frozenPlanSha256 = ref<string | null>(null);
  const lastBackendSyncError = ref<string | null>(null);

  const units = ref<DemoUnitExtended[]>(createDemoUnits());
  const selectedPage = ref(1);
  const selectedUnitId = ref<string>('u-01');
  const timeMs = ref(0);
  const isPlaying = ref(false);
  const playbackRate = ref<0.75 | 1 | 1.25 | 1.5>(1);
  const autoFollow = ref(true);
  const subtitleMode = ref<'soft_track' | 'burned'>('soft_track');
  const showSubtitles = ref(true);

  const saveState = ref<'idle' | 'saving' | 'saved' | 'error' | 'conflict'>('saved');
  const conflictLocalDraft = ref<{ unitId: string; text: string } | null>(null);
  const impactNotice = ref<string | null>(null);

  const undoStack = ref<UndoSnapshot[]>([]);
  const annotations = ref<AnnotationBox[]>(createDemoAnnotations());
  const pendingRedub = ref<PendingRedubCandidate | null>(null);

  // Real unit-duration timeline (never fixed 8s per unit)
  const timeline = computed<TimelineSpan[]>(() => {
    const spans: TimelineSpan[] = [];
    let cursor = 0;
    for (const u of units.value) {
      const startMs = cursor;
      const endMs = startMs + u.duration_ms + u.pause_after_ms;
      spans.push({
        unitId: u.id,
        page: u.page,
        startMs,
        endMs,
        durationMs: u.duration_ms,
        pauseAfterMs: u.pause_after_ms,
      });
      cursor = endMs;
    }
    return spans;
  });

  const totalDurationMs = computed(() => {
    const last = timeline.value[timeline.value.length - 1];
    return last ? last.endMs : 0;
  });

  const selectedUnit = computed(
    () => units.value.find((u) => u.id === selectedUnitId.value) ?? units.value[0] ?? null
  );

  const unitsOnSelectedPage = computed(() =>
    units.value.filter((u) => u.page === selectedPage.value)
  );

  const unreviewedCount = computed(() => units.value.filter((u) => !u.reviewed).length);

  function buildDraftCoursePayload(
    title: string,
    audience: string,
    sourceSha256: string
  ): DraftCourse {
    const pages = Array.from(new Set(units.value.map((u) => u.page))).sort((a, b) => a - b);
    const maxPage = pages[pages.length - 1] ?? 1;
    const chapterIds = Array.from(new Set(units.value.map((u) => u.chapter))).sort((a, b) => a - b);
    return {
      schema_version: 1,
      title,
      audience,
      source_sha256: sourceSha256,
      page_count: maxPage,
      chapters: chapterIds.map((id) => ({ id, title: `第 ${id} 章` })),
      core_items: pages.map((page) => ({ id: `c-p${page}`, page, text: `第 ${page} 页要点` })),
      critical_phrases: [],
      protected_terms: [],
      units: units.value.map((u) => ({
        id: u.id,
        page: u.page,
        chapter: u.chapter,
        kind: u.kind,
        narration: u.narration,
        ...(u.tts_input ? { tts_input: u.tts_input } : {}),
        core_ids: u.core_ids,
        reference: u.reference,
        speed: u.speed,
        temperature: u.temperature,
        pause_after_ms: u.pause_after_ms,
        thinking_ms: u.thinking_ms,
        seed: u.seed,
        locked: u.locked,
        ...(u.question_id ? { question_id: u.question_id } : {}),
        ...(u.card ? { card: u.card } : {}),
      })),
    };
  }

  async function syncDraftToBackend(
    title: string,
    audience: string,
    sourceSha256: string
  ): Promise<boolean> {
    saveState.value = 'saving';
    lastBackendSyncError.value = null;
    const nextSeq = draftSeq.value + 1;
    const res = await saveDraft(
      projectId.value,
      activeRevision.value,
      nextSeq,
      buildDraftCoursePayload(title, audience, sourceSha256)
    );
    if (res.ok) {
      activeRevision.value = res.data;
      draftSeq.value = nextSeq;
      saveState.value = 'saved';
      return true;
    }
    if (res.error.code === 'REVISION_CONFLICT') {
      saveState.value = 'conflict';
      const cur = selectedUnit.value;
      if (cur) {
        conflictLocalDraft.value = { unitId: cur.id, text: cur.narration };
      }
    } else {
      saveState.value = 'error';
    }
    lastBackendSyncError.value = res.error.message;
    return false;
  }

  async function freezeReviewedCourseInBackend(
    title: string,
    audience: string,
    sourceSha256: string,
    reviewer: string
  ): Promise<string | null> {
    lastBackendSyncError.value = null;
    const reviewedPages = Array.from(
      new Set(units.value.filter((u) => u.reviewed).map((u) => u.page))
    );
    const res = await freezeCourse({
      course: buildDraftCoursePayload(title, audience, sourceSha256),
      reviewer,
      reviewed_pages: reviewedPages,
    });
    if (!res.ok) {
      lastBackendSyncError.value = res.error.message;
      return null;
    }
    frozenPlanSha256.value = res.data.course_plan_sha256;
    return res.data.course_plan_sha256;
  }

  async function importMarkdownInBackend(payload: {
    title: string;
    audience: string;
    sourceSha256: string;
    deckPageCount: number;
    markdown: string;
  }): Promise<boolean> {
    lastBackendSyncError.value = null;
    const res = await importMarkdownScript({
      title: payload.title,
      audience: payload.audience,
      source_sha256: payload.sourceSha256,
      deck_page_count: payload.deckPageCount,
      markdown: payload.markdown,
    });
    if (!res.ok) {
      lastBackendSyncError.value = res.error.message;
      return false;
    }
    units.value = res.data.course.units.map((u) => ({
      ...u,
      duration_ms: Math.max(2000, u.narration.length * 160),
      reviewed: false,
      peaks: [0.3, 0.6, 0.8, 0.5, 0.7, 0.4],
    }));
    selectedPage.value = units.value[0]?.page ?? 1;
    selectedUnitId.value = units.value[0]?.id ?? '';
    return true;
  }

  function loadFromSlides(slides: DemoSlideMeta[]) {
    if (slides.length === 0) {
      units.value = [];
      annotations.value = [];
      selectedPage.value = 1;
      selectedUnitId.value = '';
      timeMs.value = 0;
      isPlaying.value = false;
      return;
    }
    units.value = slides.map((slide, idx) => {
      const id = `u-${String(idx + 1).padStart(2, '0')}`;
      const rawText = slide.sourceNotes.trim()
        ? slide.sourceNotes.trim()
        : slide.bodyText.trim() && slide.bodyText.trim() !== slide.title.trim()
          ? `${slide.title}。${slide.bodyText.trim()}`
          : slide.title.trim() || `第 ${slide.page} 页讲解内容`;
      const narration = rawText.replace(/\s+/g, ' ').slice(0, 600);
      const durationMs = Math.max(2400, Math.min(30000, narration.length * 190));
      return {
        id,
        page: slide.page,
        chapter: 1,
        kind: idx === slides.length - 1 ? 'summary' : 'lecture',
        narration,
        core_ids: [`c-p${slide.page}`],
        reference: idx === slides.length - 1 ? 'closing' : 'neutral',
        speed: 1.0,
        temperature: 0.7,
        pause_after_ms: 450,
        thinking_ms: 0,
        seed: 100 + idx,
        locked: false,
        duration_ms: durationMs,
        reviewed: Boolean(slide.sourceNotes.trim()),
        peaks: [0.25, 0.55, 0.78, 0.62, 0.84, 0.48, 0.72, 0.35],
      };
    });
    annotations.value = [];
    selectedPage.value = slides[0]?.page ?? 1;
    selectedUnitId.value = units.value[0]?.id ?? '';
    timeMs.value = 0;
    isPlaying.value = false;
    undoStack.value = [];
    saveState.value = 'saved';
    conflictLocalDraft.value = null;
    impactNotice.value = null;
    pendingRedub.value = null;
    frozenPlanSha256.value = null;
  }

  function loadDefaultDemo() {
    units.value = createDemoUnits();
    selectedPage.value = 1;
    selectedUnitId.value = units.value[0]?.id ?? '';
    timeMs.value = 0;
    isPlaying.value = false;
    undoStack.value = [];
    saveState.value = 'saved';
    conflictLocalDraft.value = null;
    impactNotice.value = null;
    pendingRedub.value = null;
    frozenPlanSha256.value = null;
  }

  function loadStressFixture(count = 155) {
    units.value = createStressUnits(count);
    selectedPage.value = 1;
    selectedUnitId.value = units.value[0]?.id ?? '';
    timeMs.value = 0;
    isPlaying.value = false;
  }

  function selectUnit(unitId: string) {
    const span = timeline.value.find((s) => s.unitId === unitId);
    if (!span) return;
    selectedUnitId.value = span.unitId;
    selectedPage.value = span.page;
    timeMs.value = span.startMs;
  }

  function selectPage(page: number) {
    selectedPage.value = page;
    const firstOnPage = timeline.value.find((s) => s.page === page);
    if (firstOnPage) {
      selectedUnitId.value = firstOnPage.unitId;
      timeMs.value = firstOnPage.startMs;
    }
  }

  /**
   * Seeking the waveform playhead reverse-syncs selectedUnitId and selectedPage (ZK-07).
   */
  function seekToMs(ms: number) {
    const clamped = Math.max(0, Math.min(ms, totalDurationMs.value));
    timeMs.value = clamped;
    const match =
      timeline.value.find((s) => clamped >= s.startMs && clamped < s.endMs) ??
      timeline.value[timeline.value.length - 1];
    if (match) {
      selectedUnitId.value = match.unitId;
      selectedPage.value = match.page;
    }
  }

  function stepSeek(deltaMs: number) {
    seekToMs(timeMs.value + deltaMs);
  }

  function togglePlay() {
    isPlaying.value = !isPlaying.value;
  }

  function updateUnitNarration(unitId: string, narration: string) {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit || unit.locked) return;
    undoStack.value.push({
      unitId: unit.id,
      narration: unit.narration,
      tts_input: unit.tts_input,
    });
    unit.narration = narration;
    const idxOnPage = units.value.filter((u) => u.page === unit.page).findIndex((u) => u.id === unitId) + 1;
    impactNotice.value = `只需重配第 ${unit.page} 页第 ${idxOnPage} 段，之后更新字幕和成片`;
    saveState.value = 'saved';
  }

  function updateUnitTtsInput(unitId: string, ttsInput: string) {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit || unit.locked) return;
    undoStack.value.push({
      unitId: unit.id,
      narration: unit.narration,
      tts_input: unit.tts_input,
    });
    unit.tts_input = ttsInput.trim() ? ttsInput : undefined;
    impactNotice.value = `已分离发音读法，仅影响第 ${unit.page} 页该句合成`;
    saveState.value = 'saved';
  }

  function undoLastEdit(): boolean {
    const snap = undoStack.value.pop();
    if (!snap) return false;
    const unit = units.value.find((u) => u.id === snap.unitId);
    if (!unit) return false;
    unit.narration = snap.narration;
    unit.tts_input = snap.tts_input;
    saveState.value = 'saved';
    return true;
  }

  function toggleUnitLock(unitId: string) {
    const unit = units.value.find((u) => u.id === unitId);
    if (unit) {
      unit.locked = !unit.locked;
    }
  }

  function markUnitReviewed(unitId: string, reviewed: boolean) {
    const unit = units.value.find((u) => u.id === unitId);
    if (unit) {
      unit.reviewed = reviewed;
    }
  }

  function markAllUnitsReviewed() {
    for (const u of units.value) {
      u.reviewed = true;
    }
    impactNotice.value = `已将全部 ${units.value.length} 段讲稿标为已核对，可直接进入预览样片`;
  }

  function addAnnotation(page: number, unitId: string, kind: AnnotationKind) {
    const labels: Record<AnnotationKind, string> = {
      circle: '红圈强调',
      underline: '下划线标注',
      highlight: '重点高亮框',
      arrow: '箭头指向',
    };
    const countOnPage = annotations.value.filter((a) => a.page === page).length;
    const offset = (countOnPage % 4) * 0.06;
    annotations.value.push({
      id: `ann-${Date.now()}-${Math.random().toString(16).slice(2, 6)}`,
      kind,
      page,
      unitId,
      label: `${labels[kind]} #${countOnPage + 1}`,
      triggerWord: '重点',
      x: Math.min(0.65, 0.16 + offset),
      y: Math.min(0.65, 0.24 + offset),
      w: kind === 'underline' ? 0.36 : 0.28,
      h: kind === 'underline' ? 0.06 : 0.16,
    });
    impactNotice.value = `已在第 ${page} 页添加「${labels[kind]}」动作`;
  }

  function addAnnotationAt(
    page: number,
    unitId: string,
    kind: AnnotationKind,
    rect: { x: number; y: number; w: number; h: number }
  ) {
    const labels: Record<AnnotationKind, string> = {
      circle: '红圈强调',
      underline: '下划线',
      highlight: '高亮框',
      arrow: '箭头指向',
    };
    const countOnPage = annotations.value.filter((a) => a.page === page).length;
    annotations.value.push({
      id: `ann-${Date.now()}-${Math.random().toString(16).slice(2, 6)}`,
      kind,
      page,
      unitId,
      label: `${labels[kind]} #${countOnPage + 1}`,
      triggerWord: '',
      x: Number(Math.max(0, Math.min(0.95, rect.x)).toFixed(3)),
      y: Number(Math.max(0, Math.min(0.95, rect.y)).toFixed(3)),
      w: Number(Math.max(0.05, Math.min(1 - rect.x, rect.w)).toFixed(3)),
      h: Number(Math.max(0.04, Math.min(1 - rect.y, rect.h)).toFixed(3)),
    });
    impactNotice.value = `已在第 ${page} 页画出「${labels[kind]}」`;
  }

  function setUnitAudio(unitId: string, audioDataUrl: string, durationMs: number) {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit) return;
    unit.audioDataUrl = audioDataUrl;
    if (durationMs > 0) {
      unit.duration_ms = durationMs;
    }
  }

  function removeAnnotation(id: string) {
    annotations.value = annotations.value.filter((a) => a.id !== id);
  }

  function acceptAiSuggestion(unitId: string) {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit || !unit.ai_suggestion || unit.locked) return;
    updateUnitNarration(unitId, unit.ai_suggestion.narration);
    unit.ai_suggestion = undefined;
  }

  function dismissAiSuggestion(unitId: string) {
    const unit = units.value.find((u) => u.id === unitId);
    if (unit) {
      unit.ai_suggestion = undefined;
    }
  }

  function simulateRevisionConflict(unitId: string) {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit) return;
    saveState.value = 'conflict';
    conflictLocalDraft.value = { unitId, text: unit.narration };
  }

  function resolveConflictKeepLocal() {
    conflictLocalDraft.value = null;
    saveState.value = 'saved';
  }

  function jumpToNextUnreviewed(): string | null {
    const next = units.value.find((u) => !u.reviewed);
    if (!next) return null;
    selectUnit(next.id);
    return next.id;
  }

  function updateAnnotationCoords(id: string, patch: Partial<Pick<AnnotationBox, 'x' | 'y' | 'w' | 'h' | 'triggerWord'>>) {
    const box = annotations.value.find((a) => a.id === id);
    if (!box) return;
    if (patch.x !== undefined) box.x = Math.max(0, Math.min(1, patch.x));
    if (patch.y !== undefined) box.y = Math.max(0, Math.min(1, patch.y));
    if (patch.w !== undefined) box.w = Math.max(0.05, Math.min(1, patch.w));
    if (patch.h !== undefined) box.h = Math.max(0.05, Math.min(1, patch.h));
    if (patch.triggerWord !== undefined) box.triggerWord = patch.triggerWord;
  }

  function startSegmentRedub(unitId: string, tone: VoiceTone, speed: number, pauseAfterMs: number) {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit) return;
    pendingRedub.value = {
      unitId,
      tone,
      speed,
      pauseAfterMs,
      impactSummary: `局部重做仅影响第 ${unit.page} 页当前语段（语气：${tone}，语速：${speed}x）`,
      activeTrack: 'B',
    };
  }

  function acceptPendingRedub() {
    if (!pendingRedub.value) return;
    const unit = units.value.find((u) => u.id === pendingRedub.value?.unitId);
    if (unit) {
      unit.reference = pendingRedub.value.tone;
      unit.speed = pendingRedub.value.speed;
      unit.pause_after_ms = pendingRedub.value.pauseAfterMs;
      impactNotice.value = `已沿用新版试听参数（第 ${unit.page} 页）`;
    }
    pendingRedub.value = null;
  }

  function discardPendingRedub() {
    pendingRedub.value = null;
  }

  return {
    projectId,
    activeRevision,
    draftSeq,
    frozenPlanSha256,
    lastBackendSyncError,
    units,
    selectedPage,
    selectedUnitId,
    timeMs,
    isPlaying,
    playbackRate,
    autoFollow,
    subtitleMode,
    showSubtitles,
    saveState,
    conflictLocalDraft,
    impactNotice,
    undoStack,
    annotations,
    pendingRedub,
    timeline,
    totalDurationMs,
    selectedUnit,
    unitsOnSelectedPage,
    unreviewedCount,
    buildDraftCoursePayload,
    syncDraftToBackend,
    freezeReviewedCourseInBackend,
    importMarkdownInBackend,
    loadFromSlides,
    loadDefaultDemo,
    loadStressFixture,
    selectUnit,
    selectPage,
    seekToMs,
    stepSeek,
    togglePlay,
    updateUnitNarration,
    updateUnitTtsInput,
    undoLastEdit,
    toggleUnitLock,
    markUnitReviewed,
    markAllUnitsReviewed,
    addAnnotation,
    addAnnotationAt,
    setUnitAudio,
    removeAnnotation,
    acceptAiSuggestion,
    dismissAiSuggestion,
    simulateRevisionConflict,
    resolveConflictKeepLocal,
    jumpToNextUnreviewed,
    updateAnnotationCoords,
    startSegmentRedub,
    acceptPendingRedub,
    discardPendingRedub,
  };
});
