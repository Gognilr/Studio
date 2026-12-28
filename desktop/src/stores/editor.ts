import { questionProblem } from "../ipc/quizDisclosure";
import { sameReadingFacts } from './readingPolicy';
import { offlineTeaching } from './offlineTeaching';
import { defineStore } from 'pinia';
import { boundedAnnotation } from '../components/PreviewPlayer/imageGeometry';
import { makeTeachingActions } from './teachingActions';
import { computed, onScopeDispose, ref, watch } from 'vue';
import {
  createDemoAnnotations,
  createDemoUnits,
  createStressUnits,
  type AnnotationBox,
  type AnnotationKind,
  type DemoSlideMeta,
  type DemoUnitExtended,
} from '../fixtures/demoCourse';
import {
  createProject, freezeCourse, importMarkdownScript, isTauriRuntime, saveDraft, saveProjectWorkspace,
  type OpenProjectResult,
} from '../ipc/client';
import type { DraftCourse, DraftUnit, IpcErrorBody, ProjectWorkspace, VoiceTone } from '../ipc/types';
import { useImportSessionStore } from './session';
import { useStudioStore } from './studio';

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
  model_source?: string;
  afterNarration: string;
  afterTtsInput?: string;
}

export interface PendingRedubCandidate {
  unitId: string;
  tone: VoiceTone;
  speed: number;
  pauseAfterMs: number;
  impactSummary: string;
  activeTrack: 'A' | 'B';
  audioDataUrl: string;
  durationMs: number;
  needsReview: boolean;
}

function editableUnit(unit: DraftUnit): DemoUnitExtended {
  return {
    ...unit,
    duration_ms: Math.max(2400, Array.from(unit.tts_input || unit.narration).length * 190),
    reviewed: false,
    peaks: [],
  };
}

// Keep exact text (including paragraph breaks and non-BMP characters) and prefer
// sentence boundaries. Never discard the tail or manufacture a blank-only segment.
export function slideScriptSource(title: string, body: string, notes: string): string {
  if (notes.trim()) return notes;
  if (!body.trim() || body.trim() === title.trim()) return title;
  return title.trim() ? `${title}。${body}` : body;
}

export function splitNotes(text: string): string[] {
  const chars = Array.from(text);
  const result: string[] = [];
  let start = 0;
  while (start < chars.length) {
    let end = Math.min(start + 600, chars.length);
    if (end < chars.length) {
      for (let i = end; i > start + 300; i--) {
        if (/[。！？；.!?\n]/u.test(chars[i - 1]!)) { end = i; break; }
      }
    }
    let part = chars.slice(start, end).join('');
    if (!part.trim()) {
      if (result.length) result[result.length - 1] += part;
      else {
        while (end < chars.length && !chars[end]?.trim()) end++;
        part = chars.slice(start, Math.min(end + 1, chars.length)).join('');
        result.push(part);
        end++;
      }
    } else result.push(part);
    start = end;
  }
  return result;
}

// A note paragraph is an independently locatable authored sentence. Keep its original
// line endings; empty paragraphs are separators, never independently synthesized units.
export function splitSlideNotes(text:string):string[]{
  const lines=text.match(/[^\r\n]*(?:\r\n|\r|\n)|[^\r\n]+$/gu)??[];
  const parts:string[]=[];let leading='';
  for(const line of lines){
    if(!line.trim()){if(parts.length)parts[parts.length-1]+=line;else leading+=line;continue;}
    parts.push(...splitNotes(leading+line));leading='';
  }
  return parts;
}
// Immediate editing feedback only. Native plan_course_text remains authoritative.
export function courseTextProblem(source: string, reading = source, terms: readonly string[] = []): string | null {
  const len = (s: string) => Array.from(s).length;
  if (!source.trim() || !reading.trim() || len(source) > 1800 || len(reading) > 1800 ||
      source.includes('\0') || reading.includes('\0')) return '原文和读音均须为 1 至 1800 字的有效文本';
  const left = source.split(/\r\n|\n|\r/u);
  if (source === reading) return left.some(s => s.length > 0 && !s.trim()) ? '请核对只含空格的行' : null;
  const right = reading.split(/\r\n|\n|\r/u);
  if (left.length !== right.length || left.some((s,i) => {
    const r = right[i] ?? '';
    return !(s === '' && r === '') && (!s.trim() || !r.trim() || len(s) > 120 || len(r) > 120);
  })) return '请将原句和替读在对应位置换行，每行最多 120 字';
  if (left.some((s,i)=>!sameReadingFacts(s,right[i]!,terms))) return '无法确认读法与原稿的关键条件、动作、对象、数字、单位及术语一致；请核对，若需改变含义请修改原稿后重新核对';
  return null;
}

/**
 * Decode 16-bit PCM WAV data URL into normalized amplitude peaks (0.06..1.0)
 * in pure memory without extra IPC round-trips. Handles optional metadata chunks.
 */
export function extractWavPeaks(audioDataUrl: string, durationMs?: number): number[] {
  if (!audioDataUrl?.startsWith('data:audio/wav;base64,')) return [];
  const commaIdx = audioDataUrl.indexOf(',');
  if (commaIdx < 0 || typeof atob !== 'function') return [];
  try {
    const binary = atob(audioDataUrl.slice(commaIdx + 1));
    const len = binary.length;
    if (len < 44) return [];
    const bytes = new Uint8Array(len);
    for (let i = 0; i < len; i += 1) bytes[i] = binary.charCodeAt(i);
    const view = new DataView(bytes.buffer);
    if (
      view.getUint32(0, false) !== 0x52494646 || // "RIFF"
      view.getUint32(8, false) !== 0x57415645    // "WAVE"
    ) {
      return [];
    }
    let offset = 12;
    let channels = 1;
    let bitsPerSample = 16;
    let dataOffset = -1;
    let dataSize = 0;
    while (offset + 8 <= len) {
      const chunkId = view.getUint32(offset, false);
      const chunkSize = view.getUint32(offset + 4, true);
      const payload = offset + 8;
      if (chunkId === 0x666d7420 && chunkSize >= 16 && payload + 16 <= len) {
        channels = Math.max(1, view.getUint16(payload + 2, true));
        bitsPerSample = view.getUint16(payload + 14, true);
      } else if (chunkId === 0x64617461) {
        dataOffset = payload;
        dataSize = Math.min(chunkSize, len - payload);
        break;
      }
      offset = payload + chunkSize + (chunkSize & 1);
    }
    if (dataOffset < 0 || dataSize <= 0 || bitsPerSample !== 16) return [];
    const frameBytes = channels * 2;
    const totalFrames = Math.floor(dataSize / frameBytes);
    if (totalFrames <= 0) return [];
    const targetCount = Math.max(
      48,
      Math.min(320, durationMs && durationMs > 0 ? Math.round(durationMs / 120) : 96),
    );
    const bucketFrames = Math.max(1, Math.floor(totalFrames / targetCount));
    const rawPeaks: number[] = [];
    let maxVal = 0.001;
    for (let i = 0; i < targetCount; i += 1) {
      const startFrame = i * bucketFrames;
      if (startFrame >= totalFrames) break;
      const endFrame = i === targetCount - 1 ? totalFrames : Math.min(totalFrames, startFrame + bucketFrames);
      let sumSq = 0;
      let peak = 0;
      let count = 0;
      // Sample stride keeps extraction < 5ms even on 100s+ 32kHz WAV buffers
      const stride = Math.max(1, Math.floor((endFrame - startFrame) / 160));
      for (let f = startFrame; f < endFrame; f += stride) {
        const sample = Math.abs(view.getInt16(dataOffset + f * frameBytes, true)) / 32768;
        sumSq += sample * sample;
        if (sample > peak) peak = sample;
        count += 1;
      }
      const rms = count > 0 ? Math.sqrt(sumSq / count) : 0;
      const blended = Math.min(1, rms * 1.15 + peak * 0.35);
      if (blended > maxVal) maxVal = blended;
      rawPeaks.push(blended);
    }
    return rawPeaks.map((v) => Number(Math.max(0.06, Math.min(1, v / maxVal)).toFixed(3)));
  } catch {
    return [];
  }
}

export const useEditorStore = defineStore('editor', () => {
  const session = useImportSessionStore();
  const studio = useStudioStore();
  const projectId = ref('');
  const activeRevision = ref(0);
  const draftSeq = ref<number>(0);
  const frozenPlanSha256 = ref<string | null>(null);
  const lastBackendSyncError = ref<string | null>(null);

  const units = ref<DemoUnitExtended[]>([]);
  const selectedPage = ref(1);
  const selectedUnitId = ref('');
  const timeMs = ref(0);
  const seekNonce = ref(0);
  const isPlaying = ref(false);
  const playbackRate = ref<0.75 | 1 | 1.25 | 1.5>(1);
  const autoFollow = ref(true);
  const subtitleMode = ref<'soft_track' | 'burned'>('soft_track');
  const showSubtitles = ref(true);

  const saveState = ref<'idle' | 'dirty' | 'saving' | 'saved' | 'error' | 'conflict'>('idle');
  const readOnly = computed(() => !session.demoMode && (session.readOnly || Boolean(studio.probe?.read_only_store)));
  const saveMessage = computed(() => {
    if (saveState.value === 'conflict') return '版本冲突，当前改动未保存';
    if (saveState.value === 'error') return '保存失败';
    if (readOnly.value) return '只读，未写入';
    if (session.demoMode) return '示例课件，不落盘';
    if (!isTauriRuntime()) return '未连接项目库，不落盘';
    return { idle: '已载入', dirty: '有未保存修改', saving: '正在保存…', saved: '已保存' }[saveState.value];
  });
  const hasUnsavedChanges = computed(() =>
    !session.demoMode && ['dirty', 'saving', 'error', 'conflict'].includes(saveState.value)
  );
  const contentVersion = ref(0);
  let draftTemplate: DraftCourse | null = null;
  let generation = 0;
  let changeSeq = 0;
  let lastConfirmedWorkspace: ProjectWorkspace | null = null;
  let pendingWorkspace: { at: number; workspace: ProjectWorkspace; key: string; seq: number; attempted: boolean } | null = null;
  let acknowledgedDraft: string | null = null;
  let acknowledgedWorkspace: string | null = null;
  // Navigation is not a new edition. Save the last location alongside the next real edit.
  const contentKey = (input: unknown): string => JSON.stringify(input, (_k,v) =>
    v && typeof v === 'object' && !Array.isArray(v)
      ? Object.fromEntries(Object.entries(v).filter(([,x])=>x!==undefined).sort(([a],[b])=>a<b?-1:a>b?1:0))
      : v);
  const workKey = ({last_unit: _u, last_step: _s, review_bindings: _r, ...rest}: ProjectWorkspace) => contentKey(rest);
  let autoSave: ReturnType<typeof setTimeout> | undefined;
  let inFlight: Promise<boolean> | null = null;
  onScopeDispose(() => { generation++; clearTimeout(autoSave); });
  const conflictLocalDraft = ref<{ unitId: string; text: string } | null>(null);
  const impactNotice = ref<string | null>(null);

  const undoStack = ref<UndoSnapshot[]>([]);
  const annotations = ref<AnnotationBox[]>([]);
  const selectedAnnotationId = ref<string | null>(null);
  const pendingRedub = ref<PendingRedubCandidate | null>(null);

  // Invalidate even when LessonDesk isn't mounted. Changing A → B → A must
  // reject in-flight A responses, and revocation must stop existing playback.
  watch([() => session.selectedSpeakerId, () => session.selectedSpeaker?.speakerRev,
    () => session.selectedSpeaker?.authorized], () => {
    contentVersion.value++;
    isPlaying.value = false;
    pendingRedub.value = null;
    for (const slide of session.slides) slide.sampleGenerated = false;
    for (const unit of units.value) {
      if (!unit.audioDataUrl) continue;
      delete unit.audioDataUrl;
      unit.peaks = [];
      unit.duration_ms = Math.max(2400, Array.from(unit.tts_input || unit.narration).length * 190);
    }
    impactNotice.value = null;
    if (!session.demoMode && projectId.value && units.value.length) markDirty();
  }, { flush: 'sync' });

  // Real unit-duration timeline (never fixed 8s per unit)
  const timeline = computed<TimelineSpan[]>(() => {
    const spans: TimelineSpan[] = [];
    let cursor = 0;
    for (const u of units.value) {
      const startMs = cursor;
      // Keep the question selected throughout its silent thinking interval.
      const endMs = startMs + u.duration_ms + u.pause_after_ms + (u.kind==='question'?u.thinking_ms:0);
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
  const annotationTriggerProblems = computed(() => annotations.value.flatMap(a => {
    const trigger = a.triggerWord.trim();
    if (!trigger) return [];
    const text = units.value.find(u => u.id === a.unitId && u.page === a.page)?.narration ?? '';
    let hits = 0, at = -1;
    while ((at = text.indexOf(trigger, at + 1)) >= 0) hits++;
    return hits === 1 ? [] : [{ id: a.id, unitId: a.unitId, page: a.page,
      reason: hits ? '触发词出现多次' : '当前语段没有该触发词' }];
  }));

  const reviewedCountByPage = computed(() => {
    const counts: Record<number, number> = {};
    for (const u of units.value) {
      if (u.reviewed) {
        counts[u.page] = (counts[u.page] ?? 0) + 1;
      }
    }
    return counts;
  });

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
      ...(draftTemplate ? {
        page_count: draftTemplate.page_count,
        chapters: draftTemplate.chapters,
        core_items: draftTemplate.core_items,
        critical_phrases: draftTemplate.critical_phrases,
        protected_terms: draftTemplate.protected_terms,
      } : {}),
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
        ...(u.visual ? { visual: u.visual } : {}),
      })),
    };
  }

  function workspaceSnapshot(): ProjectWorkspace {
    return {
      source_slug: session.sourceSlug,
      ...(session.canSynthesizeVoice && session.selectedSpeaker ? { speaker_id: session.selectedSpeaker.id, speaker_rev: session.selectedSpeaker.speakerRev } : {}),
      ...(Object.keys(session.slideImages).length ? { slide_images: { ...session.slideImages } } : {}),
      last_unit: selectedUnitId.value || null,
      last_step: studio.activeStep === 'intake' ? 'intake' : 'script',
      teaching_style: session.teachingStyle,
      model_sources: Object.fromEntries(units.value.filter(u=>u.model_source).map(u=>[u.id,u.model_source!])),
      reviewed_ids: units.value.filter((u) => u.reviewed).map((u) => u.id),
      annotations: annotations.value.map((a) => ({ ...a })),
    };
  }

  function markDirty() {
    if (readOnly.value) return;
    changeSeq++;
    frozenPlanSha256.value = null;
    clearTimeout(autoSave);
    if (saveState.value === 'conflict') return;
    saveState.value = 'dirty';
    if (!session.demoMode && isTauriRuntime() && (projectId.value || session.sourceSlug)) {
      autoSave = setTimeout(() => { void saveCurrentDraft(); }, 700);
    }
  }

  function pageImageChanged(page: number) {
    if (readOnly.value) return;
    for (const unit of units.value) {
      if (unit.page !== page) continue;
      unit.reviewed = false;
      delete unit.audioDataUrl;
      unit.peaks = [];
    }
    const slide = session.slides.find(s => s.page === page);
    if (slide) slide.sampleGenerated = false;
    isPlaying.value = false;
    pendingRedub.value = null;
    contentVersion.value++;
    markDirty();
  }

  function failed(message: string, code?: IpcErrorBody['code']): false {
    clearTimeout(autoSave);
    lastBackendSyncError.value = message;
    if (code === 'REVISION_CONFLICT') {
      saveState.value = 'conflict';
      const cur = selectedUnit.value;
      if (cur) conflictLocalDraft.value = { unitId: cur.id, text: cur.narration };
    } else {
      saveState.value = 'error';
      if (code === 'READ_ONLY_STORE' || code === 'FROZEN_REVISION') session.readOnly = true;
    }
    return false;
  }

  async function writeSnapshots(ticket: number, title: string, audience: string, sourceSha: string): Promise<boolean> {
    try {
      let justAcknowledged = false, replaceRejected = false;
      while (ticket === generation) {
        if (pendingWorkspace !== null) {
          const retry = pendingWorkspace;
          // The outcome of a previous attempt may be unknown. Retry identical contents
          // at the same generation, but never replay an obsolete review over a newer edit.
          if (retry.attempted && (retry.key !== workKey(workspaceSnapshot()) ||
              acknowledgedDraft !== contentKey(buildDraftCoursePayload(title, audience, sourceSha)))) {
            pendingWorkspace = null;
            acknowledgedWorkspace = null;
            replaceRejected = true;
            continue;
          }
          retry.attempted = true;
          const ack = await saveProjectWorkspace(projectId.value, activeRevision.value, retry.seq, retry.workspace);
          if (ticket !== generation) return false;
          if (!ack.ok) return failed(`讲稿已写入，编排状态未保存：${ack.error.message}`, ack.error.code);
          if (ack.revision !== activeRevision.value || ack.draft_seq !== retry.seq || ack.data !== retry.seq)
            return failed('编排状态的保存回执与讲稿不一致。');
          justAcknowledged = true;
          lastConfirmedWorkspace = retry.workspace;
          acknowledgedWorkspace = retry.key;
          session.workspaceMissing = false;
          pendingWorkspace = null;
          title = session.deckTitle;
          audience = session.audience;
          continue;
        }
        const savedChange = changeSeq;
        const draft: DraftCourse = JSON.parse(JSON.stringify(buildDraftCoursePayload(title, audience, sourceSha)));
        const workspace: ProjectWorkspace = JSON.parse(JSON.stringify(workspaceSnapshot()));
        const draftKey = contentKey(draft), workspaceKey = workKey(workspace);
        if (projectId.value && pendingWorkspace === null && acknowledgedDraft === draftKey &&
            acknowledgedWorkspace === workspaceKey && !session.workspaceMissing) {
          if (!justAcknowledged) {
            const priorSeq = draftSeq.value, rev = activeRevision.value;
            const checked = {...(lastConfirmedWorkspace ?? workspace), last_unit:workspace.last_unit, last_step:workspace.last_step};
            const ack = await saveProjectWorkspace(projectId.value,rev,priorSeq,checked,true);
            if (ticket !== generation) return false;
            if (!ack.ok) return failed(ack.error.message,ack.error.code);
            if (ack.data !== priorSeq || ack.draft_seq !== priorSeq || ack.revision !== rev) return failed('双回执与当前版本不符。');
            if (savedChange !== changeSeq) {title=session.deckTitle;audience=session.audience;continue;}
          }
          saveState.value = 'saved';
          return true;
        }
        saveState.value = 'saving';
        lastBackendSyncError.value = null;
        if (!projectId.value) {
          const result = await createProject({ title, source_sha256: sourceSha, draft });
          if (ticket !== generation) return false;
          if (!result.ok) return failed(result.error.message, result.error.code);
          const { data, revision, draft_seq } = result;
          if (!data.id || data.source_sha !== sourceSha || revision !== data.active_rev ||
              !revision || !draft_seq || !Number.isSafeInteger(draft_seq)) {
            return failed('建项回执不完整，未确认写入。请先核对项目库。');
          }
          projectId.value = data.id;
          activeRevision.value = revision;
          draftSeq.value = draft_seq;
          studio.rememberProject(data);
        } else if (acknowledgedDraft !== draftKey || (pendingWorkspace === null && (!session.workspaceMissing || replaceRejected))) {
          const rev = activeRevision.value;
          const seq = draftSeq.value;
          const result = await saveDraft(projectId.value, rev, seq, draft, acknowledgedDraft === draftKey, workspace);
          if (ticket !== generation) return false;
          if (!result.ok) return failed(result.error.message, result.error.code);
          if (result.revision !== rev || result.data !== result.draft_seq || result.data !== seq + 1) {
            return failed('保存回执的版本或序号不一致，未确认写入。');
          }
          replaceRejected = false;
          draftSeq.value = result.data; // revision changes only on an explicit fork.
        }
        // A failed sidecar write must not roll the already committed seq back.
        acknowledgedDraft = draftKey;

        // Bind the deliberate editor selections to this exact committed input; never
        // send a newer live unit while this save is in flight.
        workspace.review_bindings = Object.fromEntries(workspace.reviewed_ids.map(id => {
          const u = draft.units.find(item => item.id === id)!;
          return [id, JSON.stringify([projectId.value,activeRevision.value,draftSeq.value,draft.source_sha256,
            workspace.source_slug,u.id,u.page,u.narration,u.tts_input ?? null,
            ...(workspace.slide_images?.[u.page] ? [workspace.slide_images[u.page]] : []),
            ...(u.question_id?[draft.units.filter(v=>v.question_id===u.question_id).map(v=>[v.id,v.kind,v.chapter,v.thinking_ms,v.card?[v.card.question,v.card.options,v.card.answer??null,v.card.takeaway??null]:null])]:[])])];
        }));
        pendingWorkspace = { at: savedChange, workspace, key: workspaceKey, seq: draftSeq.value, attempted: false };
        // Replay these exact bytes before considering a newer edit or navigation.

      }
    } catch (err) {
      if (ticket === generation) return failed(`${pendingWorkspace !== null ? '编排状态未保存' : '未确认讲稿写入'}：${String(err)}`);
    }
    return false;
  }

  function syncDraftToBackend(title: string, audience: string, sourceSha: string): Promise<boolean> {
    clearTimeout(autoSave);
    if (inFlight) return inFlight;
    if (session.demoMode || readOnly.value || saveState.value === 'conflict') return Promise.resolve(false);
    if (!isTauriRuntime() || !units.value.length || (!projectId.value && !session.sourceSlug) ||
        !sourceSha || sourceSha !== session.deckSha256) {
      return Promise.resolve(failed('未连接有效的项目或课件快照，无法保存。'));
    }
    const ticket = generation;
    inFlight = writeSnapshots(ticket, title, audience, sourceSha).finally(() => {
      if (generation === ticket) inFlight = null;
    });
    return inFlight;
  }

  function saveCurrentDraft(): Promise<boolean> {
    return syncDraftToBackend(session.deckTitle, session.audience, session.deckSha256);
  }

  async function freezeReviewedCourseInBackend(
    title: string,
    audience: string,
    sourceSha256: string,
    reviewer: string
  ): Promise<string | null> {
    lastBackendSyncError.value = null;
    const ticket = generation;
    const stamp = changeSeq;
    if(units.value.some(u=>locateTextProblem(u)))return null;
    if (readOnly.value || unreviewedCount.value !== 0 || !units.value.length || sourceSha256 !== session.deckSha256) {
      lastBackendSyncError.value = '请先核对当前课程全部语段。';
      return null;
    }
    const reviewedPages = Array.from(
      new Set(units.value.filter((u) => u.reviewed).map((u) => u.page))
    );
    const res = await freezeCourse({
      course: buildDraftCoursePayload(title, audience, sourceSha256),
      reviewer,
      reviewed_pages: reviewedPages,
    });
    if (ticket !== generation || stamp !== changeSeq) return null;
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
    const ticket = generation;
    const stamp = changeSeq;
    if (readOnly.value || payload.sourceSha256 !== session.deckSha256) return false;
    const res = await importMarkdownScript({
      title: payload.title,
      audience: payload.audience,
      source_sha256: payload.sourceSha256,
      deck_page_count: payload.deckPageCount,
      markdown: payload.markdown,
    });
    if (ticket !== generation || stamp !== changeSeq) return false;
    if (!res.ok) {
      lastBackendSyncError.value = res.error.message;
      return false;
    }
    if (res.data.course.source_sha256 !== session.deckSha256) return failed('新讲稿与当前课件来源不符。');
    draftTemplate = res.data.course;
    units.value = res.data.course.units.map(editableUnit);
    annotations.value = [];
    undoStack.value = [];
    pendingRedub.value = null;
    isPlaying.value = false;
    for (const slide of session.slides) slide.sampleGenerated = false;
    selectUnit(units.value[0]?.id ?? '');
    contentVersion.value++;
    markDirty();
    return true;
  }

  function clearProject() {
    teachingActions.clearTeachingReceipts();
    offline.clear();
    generation++;
    clearTimeout(autoSave);
    changeSeq = 0;
    acknowledgedDraft = acknowledgedWorkspace = null;
    lastConfirmedWorkspace = null;
    pendingWorkspace = null;
    inFlight = null;
    projectId.value = '';
    activeRevision.value = 0;
    draftSeq.value = 0;
    draftTemplate = null;
    units.value = [];
    annotations.value = [];
    selectedPage.value = 1;
    selectedUnitId.value = '';
    timeMs.value = 0;
    isPlaying.value = false;
    playbackRate.value = 1;
    autoFollow.value = true;
    subtitleMode.value = 'soft_track';
    showSubtitles.value = true;
    undoStack.value = [];
    saveState.value = 'idle';
    lastBackendSyncError.value = null;
    conflictLocalDraft.value = null;
    impactNotice.value = null;
    pendingRedub.value = null;
    frozenPlanSha256.value = null;
    contentVersion.value++;
  }

  function restoreProject(data: OpenProjectResult, seq: number) {
    clearProject();
    projectId.value = data.project.id;
    activeRevision.value = data.project.active_rev;
    draftSeq.value = seq;
    draftTemplate = data.draft;
    const reviewed = new Set(data.workspace?.reviewed_ids ?? []);
    units.value = data.draft.units.map((u) => ({ ...editableUnit(u), model_source:data.workspace?.model_sources?.[u.id], reviewed: reviewed.has(u.id) && !(data.workspace?.slide_images?.[u.page] && session.slides.find(s => s.page === u.page)?.missingImage) }));
    const legacyLeak=units.value.find(u=>questionProblem(u,units.value));
    if(legacyLeak)for(const q of units.value)if(questionProblem(q,units.value))q.reviewed=false;
    // Old persisted review flags predate the current fact policy. Revalidate
    // only previously reviewed units in memory; never rewrite the source or
    // grant review to an unreviewed unit during project opening.
    const terms=[...(data.draft.critical_phrases??[]),...(data.draft.protected_terms??[])];
    const staleReview=units.value.filter(u=>u.reviewed&&courseTextProblem(u.narration,u.tts_input,terms));
    for(const u of staleReview)u.reviewed=false;
    annotations.value = data.workspace?.annotations.map((a) => ({ ...a })) ?? [];
    const lastUnit = data.workspace?.last_unit ?? data.project.last_unit;
    selectUnit(units.value.find((u) => u.id === lastUnit)?.id ?? units.value[0]?.id ?? '');
    if(legacyLeak)locateTextProblem(legacyLeak);
    else if(staleReview[0])locateTextProblem(staleReview[0]);
    acknowledgedDraft = contentKey(buildDraftCoursePayload(session.deckTitle, session.audience, session.deckSha256));
    lastConfirmedWorkspace = data.workspace ? JSON.parse(JSON.stringify(data.workspace)) : null;
    acknowledgedWorkspace = data.workspace ? workKey(workspaceSnapshot()) : null;
  }

  function loadFromSlides(slides: DemoSlideMeta[]) {
    clearProject();
    const all: DemoUnitExtended[] = [];
    for (const slide of slides) {
      const raw = slideScriptSource(slide.title, slide.bodyText, slide.sourceNotes);
      for (const narration of splitSlideNotes(raw)) {
        const index = all.length;
        all.push(editableUnit({
          id: `u-${String(index + 1).padStart(2, '0')}`,
          page: slide.page,
          chapter: 1,
          kind: 'lecture',
          narration,
          core_ids: [`c-p${slide.page}`],
          reference: 'neutral',
          speed: 1.0,
          temperature: 0.7,
          pause_after_ms: 450,
          thinking_ms: 0,
          seed: 100 + index,
          locked: false,
        }));
      }
    }
    if (all.length) {
      const last = all[all.length - 1]!;
      last.kind = 'summary';
      // Neutral is the one consented import default; an inferred summary is not a different voice grant.
      if (session.demoMode) last.reference = 'closing';
      units.value = all;
      selectUnit(all[0]!.id);
      const template = buildDraftCoursePayload(session.deckTitle, session.audience, session.deckSha256);
      template.core_items = slides.map((sl) => ({
        id: `c-p${sl.page}`, page: sl.page, text: sl.title || sl.bodyText || sl.sourceNotes,
      }));
      draftTemplate = template;
      saveState.value = 'dirty';
    }
  }

  function loadDefaultDemo() {
    clearProject();
    units.value = createDemoUnits();
    annotations.value = createDemoAnnotations();
    selectUnit(units.value[0]?.id ?? '');
  }

  function loadStressFixture(count = 155) {
    clearProject();
    units.value = createStressUnits(count);
    selectUnit(units.value[0]?.id ?? '');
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
    const firstUnreviewedOnPage = units.value.find((u) => u.page === page && !u.reviewed);
    const targetSpan =
      (firstUnreviewedOnPage
        ? timeline.value.find((s) => s.unitId === firstUnreviewedOnPage.id)
        : undefined) ?? timeline.value.find((s) => s.page === page);
    if (targetSpan) {
      selectedUnitId.value = targetSpan.unitId;
      timeMs.value = targetSpan.startMs;
    }
  }

  function setPlaybackTimeMs(ms: number) {
    const clamped = Math.max(0, Math.min(ms, totalDurationMs.value));
    timeMs.value = clamped;
  }

  /**
   * Seeking the waveform playhead reverse-syncs selectedUnitId and selectedPage (ZK-07).
   */
  function seekToMs(ms: number) {
    const clamped = Math.max(0, Math.min(ms, totalDurationMs.value));
    timeMs.value = clamped;
    seekNonce.value += 1;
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

  function invalidateUnit(unit: DemoUnitExtended, options?: { keepReviewed?: boolean }) {
    if (!options?.keepReviewed) {
      unit.reviewed = false;
    }
    delete unit.audioDataUrl;
    unit.duration_ms = Math.max(2400, Array.from(unit.tts_input || unit.narration).length * 190);
    unit.peaks = [];
    isPlaying.value = false;
    const slide = session.slides.find((s) => s.page === unit.page);
    if (slide) slide.sampleGenerated = false;
    pendingRedub.value = null;
    contentVersion.value++;
    markDirty();
  }

  function useAuthorizedNeutralReference(unitId: string) {
    const unit = units.value.find(u => u.id === unitId);
    if (session.demoMode || !session.canSynthesizeVoice || !unit || unit.locked || readOnly.value || unit.reference === 'neutral') return false;
    unit.reference = 'neutral';
    invalidateUnit(unit);
    impactNotice.value = '已选用当前授权录音原声，仅修改本段。请重新核对并保存，再制作样片或全课。';
    return true;
  }

  function updateUnitNarration(unitId: string, narration: string) {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit || readOnly.value || unit.locked || unit.narration === narration) return;
    undoStack.value.push({
      unitId: unit.id,
      narration: unit.narration,
      tts_input: unit.tts_input,
      model_source: unit.model_source,
      afterNarration: narration,
    });
    unit.narration = narration;
    delete unit.model_source;
    // An explicit pronunciation is a complete alternate script, not a dictionary.
    // Keeping it would cause the old text to be spoken after the script changed.
    unit.tts_input = undefined;
    invalidateUnit(unit);
    const idxOnPage = units.value.filter((u) => u.page === unit.page).findIndex((u) => u.id === unitId) + 1;
    if (locateTextProblem(unit)) return;
    impactNotice.value = `只需重配第 ${unit.page} 页第 ${idxOnPage} 段，之后更新字幕和成片`;
  }

  function updateUnitTtsInput(unitId: string, ttsInput: string) {
    const unit = units.value.find((u) => u.id === unitId);
    const next = ttsInput.trim() ? ttsInput : undefined;
    if (!unit || readOnly.value || unit.locked || unit.tts_input === next) return;
    undoStack.value.push({
      unitId: unit.id,
      narration: unit.narration,
      tts_input: unit.tts_input,
      model_source: unit.model_source,
      afterNarration: unit.narration,
      afterTtsInput: next,
    });
    unit.tts_input = next;
    invalidateUnit(unit);
    if (locateTextProblem(unit)) { unit.reviewed = false; return; }
    impactNotice.value = `第 ${unit.page} 页实际读法已改变，请对照原句重新核对本段；其他段保留。`;
  }

  function undoLastEdit(): boolean {
    const snap = undoStack.value.at(-1);
    if (!snap || readOnly.value) return false;
    const unit = units.value.find((u) => u.id === snap.unitId);
    if (!unit || unit.locked) return false;
    if (unit.narration !== snap.afterNarration || unit.tts_input !== snap.afterTtsInput) {
      impactNotice.value = '此语段已经有新编排，不能用旧撤销记录覆盖。';
      return false;
    }
    undoStack.value.pop();
    unit.narration = snap.narration;
    if (snap.model_source === undefined) delete unit.model_source;
    else unit.model_source = snap.model_source;
    unit.tts_input = snap.tts_input;
    invalidateUnit(unit);
    return true;
  }

  function toggleUnitLock(unitId: string) {
    const unit = units.value.find((u) => u.id === unitId);
    if (unit && !readOnly.value) {
      unit.locked = !unit.locked;
      markDirty();
    }
  }

  function findNextUnreviewedUnit(afterUnitId?: string): DemoUnitExtended | null {
    const list = units.value;
    if (!list.length) return null;
    const currentIdx = afterUnitId ? list.findIndex((u) => u.id === afterUnitId) : -1;
    if (currentIdx >= 0) {
      for (let i = currentIdx + 1; i < list.length; i += 1) {
        if (!list[i]!.reviewed) return list[i]!;
      }
      for (let i = 0; i < currentIdx; i += 1) {
        if (!list[i]!.reviewed) return list[i]!;
      }
      return null;
    }
    return list.find((u) => !u.reviewed) ?? null;
  }

  function locateTextProblem(unit: DemoUnitExtended): boolean {
    const quiz = questionProblem(unit,units.value);
    if(quiz){unit.reviewed=false;selectUnit(unit.id);impactNotice.value=`第 ${unit.page} 页语段 ${unit.id}：${quiz}原文未更改，请修正后保存。`;return true;}
    const problem = courseTextProblem(unit.narration, unit.tts_input,[...(draftTemplate?.critical_phrases??[]),...(draftTemplate?.protected_terms??[])]);
    if (!problem) return false;
    unit.reviewed=false;
    selectUnit(unit.id);
    impactNotice.value = `第 ${unit.page} 页语段 ${unit.id}：${problem}。草稿仍可保存。`;
    return true;
  }

  function markUnitReviewed(unitId: string, reviewed: boolean) {
    const unit = units.value.find((u) => u.id === unitId);
    if (unit && reviewed && locateTextProblem(unit)) return;
    if (unit && !readOnly.value && unit.reviewed !== reviewed) {
      unit.reviewed = reviewed;
      markDirty();
    }
  }

  function reviewAndAdvance(unitId: string): string | null {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit || readOnly.value || locateTextProblem(unit)) return null;
    if (!unit.reviewed) {
      unit.reviewed = true;
      markDirty();
    }
    const next = findNextUnreviewedUnit(unitId);
    if (next) {
      autoFollow.value = true;
      selectUnit(next.id);
      return next.id;
    }
    return null;
  }

  function markAllUnitsReviewed() {
    if (!session.demoMode) return;
    for (const u of units.value) {
      if(locateTextProblem(u))return;
      u.reviewed = true;
    }
    impactNotice.value = `已将全部 ${units.value.length} 段讲稿标为已核对，可直接进入预览样片`;
  }

  function addAnnotation(page: number, unitId: string, kind: AnnotationKind) {
    if (readOnly.value) return;
    const labels: Record<AnnotationKind, string> = {
      circle: '红圈强调',
      underline: '下划线标注',
      highlight: '重点高亮框',
      arrow: '箭头指向',
    };
    const countOnPage = annotations.value.filter((a) => a.page === page).length;
    const offset = (countOnPage % 4) * 0.06;
    markDirty();
    annotations.value.push({
      id: `ann-${Date.now()}-${Math.random().toString(16).slice(2, 6)}`,
      kind,
      page,
      unitId,
      label: `${labels[kind]} #${countOnPage + 1}`,
      triggerWord: '',
      coordinateSpace: 'image-v1',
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
    if (readOnly.value) return;
    const labels: Record<AnnotationKind, string> = {
      circle: '红圈强调',
      underline: '下划线',
      highlight: '高亮框',
      arrow: '箭头指向',
    };
    const countOnPage = annotations.value.filter((a) => a.page === page).length;
    markDirty();
    const newId = `ann-${Date.now()}-${Math.random().toString(16).slice(2, 6)}`;
    annotations.value.push({
      id: newId,
      kind,
      page,
      unitId,
      label: `${labels[kind]} #${countOnPage + 1}`,
      triggerWord: '',
      coordinateSpace: 'image-v1',
      ...boundedAnnotation(rect),
    });
    selectedAnnotationId.value = newId;
    impactNotice.value = `已在第 ${page} 页画出「${labels[kind]}」：可拖动调整位置，或在右侧讲稿中划选词语设为触发词`;
  }

  function setUnitAudio(unitId: string, audioDataUrl: string, durationMs: number) {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit) return;
    unit.audioDataUrl = audioDataUrl;
    if (durationMs > 0) {
      unit.duration_ms = durationMs;
    }
    const peaks = extractWavPeaks(audioDataUrl, unit.duration_ms);
    if (peaks.length > 0) {
      unit.peaks = peaks;
    }
  }

  function removeAnnotation(id: string) {
    if (readOnly.value) return;
    annotations.value = annotations.value.filter((a) => a.id !== id);
    if (selectedAnnotationId.value === id) {
      selectedAnnotationId.value = null;
    }
    markDirty();
  }

  function acceptAiSuggestion(unitId: string) {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit || !unit.ai_suggestion || unit.locked || readOnly.value) return;
    if (unit.ai_suggestion.base_text !== undefined && unit.ai_suggestion.base_text !== unit.narration) {
      impactNotice.value = '原稿已经修改，旧建议不能覆盖。请重新生成并核对。';
      unit.ai_suggestion = undefined;
      return;
    }
    const ref = unit.ai_suggestion.source_ref;
    updateUnitNarration(unitId, unit.ai_suggestion.narration);
    if(ref) {unit.model_source=ref; markDirty();}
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
    // Acknowledging a conflict does not advance our lock or overwrite the remote draft.
    saveState.value = 'dirty';
    lastBackendSyncError.value = '当前版本仍在窗口中，未覆盖磁盘上的新版。请复制保留后重新打开。';
  }

  function jumpToNextUnreviewed(): string | null {
    const next = findNextUnreviewedUnit(selectedUnitId.value);
    if (!next) return null;
    autoFollow.value = true;
    selectUnit(next.id);
    return next.id;
  }

  function updateAnnotationCoords(id: string, patch: Partial<Pick<AnnotationBox, 'x' | 'y' | 'w' | 'h' | 'triggerWord'>>) {
    const box = annotations.value.find((a) => a.id === id);
    if (!box || readOnly.value) return;
    markDirty();
    if ([patch.x, patch.y, patch.w, patch.h].some(v => v !== undefined)) {
      Object.assign(box, boundedAnnotation({
        x: patch.x ?? box.x, y: patch.y ?? box.y,
        w: patch.w ?? box.w, h: patch.h ?? box.h,
      }), { coordinateSpace: 'image-v1' });
    }
    if (patch.triggerWord !== undefined) box.triggerWord = patch.triggerWord;
  }

  function startSegmentRedub(unitId: string, tone: VoiceTone, speed: number, pauseAfterMs: number,
    audioDataUrl: string, durationMs: number, needsReview: boolean) {
    const unit = units.value.find((u) => u.id === unitId);
    if (!unit || unit.locked || readOnly.value) return;
    pendingRedub.value = {
      unitId,
      tone,
      speed,
      pauseAfterMs,
      impactSummary: `局部重做仅影响第 ${unit.page} 页当前语段（语气：${tone}，语速：${speed}x）`,
      activeTrack: 'B',
      audioDataUrl, durationMs, needsReview,
    };
  }

  function acceptPendingRedub() {
    const candidate = pendingRedub.value;
    if (!candidate) return;
    const unit = units.value.find((u) => u.id === candidate.unitId);
    if (unit && !unit.locked && !readOnly.value) {
      unit.reference = candidate.tone;
      unit.speed = candidate.speed;
      unit.pause_after_ms = candidate.pauseAfterMs;
      invalidateUnit(unit, { keepReviewed: true });
      setUnitAudio(unit.id, candidate.audioDataUrl, candidate.durationMs);
      const slide = session.slides.find((s) => s.page === unit.page);
      if (slide) slide.sampleGenerated = units.value.filter((u) => u.page === unit.page).every((u) => !!u.audioDataUrl);
      impactNotice.value = `已沿用新版试听参数（第 ${unit.page} 页）`;
    }
    pendingRedub.value = null;
  }

  function discardPendingRedub() {
    pendingRedub.value = null;
  }

  const teachingActions = makeTeachingActions({
    context: () => ({project: projectId.value, revision: activeRevision.value, source: session.deckSha256,
      readonly: readOnly.value || saveState.value === 'conflict'}),
    units: () => units.value,
    draft: () => buildDraftCoursePayload(session.deckTitle, session.audience, session.deckSha256),
    setTemplate: next => { draftTemplate = next; }, image: page => session.slideImages[page],
    hasAnnotations: id => annotations.value.some(a => a.unitId === id),
    invalidate: pages => {
      isPlaying.value = false; pendingRedub.value = null; contentVersion.value++;
      for (const slide of session.slides) if (pages.includes(slide.page)) slide.sampleGenerated = false;
      markDirty();
    },
    selected: () => selectedUnitId.value, select: selectUnit,
  });
  const offline=offlineTeaching({units:()=>units.value,draft:()=>buildDraftCoursePayload(session.deckTitle,session.audience,session.deckSha256),
    template:d=>{draftTemplate=d;},scope:()=>JSON.stringify([projectId.value,activeRevision.value,session.deckSha256]),
    readonly:()=>readOnly.value||saveState.value==='conflict',hasMarks:id=>annotations.value.some(a=>a.unitId===id),select:selectUnit,
    changed:pages=>{contentVersion.value++;isPlaying.value=false;pendingRedub.value=null;for(const slide of session.slides)if(pages.includes(slide.page))slide.sampleGenerated=false;markDirty();}});
  return {
    saveManualQuiz:offline.saveManualQuiz,editChapter:offline.editChapter,saveManualBoard:offline.saveManualBoard,undoTeachingEdit:offline.undoTeachingEdit,
    adoptTeachingGroup: teachingActions.adoptTeachingGroup, canUndoTeachingGroup: teachingActions.canUndoTeachingGroup,
    undoTeachingGroup: teachingActions.undoTeachingGroup,
    projectId,
    activeRevision,
    draftSeq,
    frozenPlanSha256,
    lastBackendSyncError,
    units,
    selectedPage,
    selectedUnitId,
    timeMs,
    seekNonce,
    isPlaying,
    playbackRate,
    autoFollow,
    subtitleMode,
    showSubtitles,
    saveState,
    saveMessage,
    readOnly,
    hasUnsavedChanges,
    contentVersion,
    conflictLocalDraft,
    impactNotice,
    undoStack,
    annotations,
    selectedAnnotationId,
    pendingRedub,
    timeline,
    totalDurationMs,
    selectedUnit,
    unitsOnSelectedPage,
    unreviewedCount,
    annotationTriggerProblems,
    reviewedCountByPage,
    buildDraftCoursePayload,
    syncDraftToBackend,
    saveCurrentDraft,
    markDirty,
    pageImageChanged,
    clearProject,
    restoreProject,
    freezeReviewedCourseInBackend,
    importMarkdownInBackend,
    loadFromSlides,
    loadDefaultDemo,
    loadStressFixture,
    selectUnit,
    selectPage,
    setPlaybackTimeMs,
    seekToMs,
    stepSeek,
    togglePlay,
    updateUnitNarration,
    useAuthorizedNeutralReference,
    updateUnitTtsInput,
    undoLastEdit,
    toggleUnitLock,
    markUnitReviewed,
    reviewAndAdvance,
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
