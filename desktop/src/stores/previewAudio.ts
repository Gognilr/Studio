import { questionProblem } from '../ipc/quizDisclosure';
import { defineStore } from 'pinia';
import { computed, ref, watch } from 'vue';
import type { DemoUnitExtended } from '../fixtures/demoCourse';
import { synthesizePreviewAudio } from '../ipc/client';
import { useEditorStore } from './editor';
import { useImportSessionStore } from './session';
import { useStudioStore } from './studio';

export const usePreviewAudioStore = defineStore('previewAudio', () => {
  const session = useImportSessionStore();
  const editor = useEditorStore();
  const studio = useStudioStore();

  const isSynthesizing = ref(false);
  const synthStatus = ref('');
  const synthError = ref('');
  const synthElapsedSec = ref(0);
  const playedSources = ref<Record<string, string>>({});
  let synthTimer: ReturnType<typeof setInterval> | undefined;

  function startSynthTimer() {
    clearInterval(synthTimer);
    synthElapsedSec.value = 0;
    const began = Date.now();
    synthTimer = setInterval(() => {
      synthElapsedSec.value = Math.max(0, Math.floor((Date.now() - began) / 1000));
    }, 1000);
  }

  function stopSynthTimer() {
    clearInterval(synthTimer);
    synthTimer = undefined;
    synthElapsedSec.value = 0;
  }
  const batchResult = ref<{ completed: number[]; failed: number[]; pending: number[] } | null>(null);
  const generatedPages = computed(() => session.slides.filter(slide => {
    const units = editor.units.filter(u => u.page === slide.page);
    return slide.sampleGenerated && units.length > 0 && units.every(u => !!u.audioDataUrl);
  }).map(slide => slide.page));
  const auditionedPages = computed(() => generatedPages.value.filter(page =>
    editor.units.filter(u => u.page === page).every(u => playedSources.value[u.id] === u.audioDataUrl),
  ));
  function recordPlayedUnit(id: string) {
    const unit = editor.units.find(u => u.id === id);
    if (unit?.audioDataUrl && generatedPages.value.includes(unit.page) &&
        session.canSynthesizeVoice && editor.isPlaying && editor.selectedUnitId === id) {
      playedSources.value[id] = unit.audioDataUrl;
    }
  }

  let epoch = 0;
  let activeRunId = 0;
  const waitingFor = ref('');
  let cancelQueued: (()=>void)|null=null;
  function cancelWaiting(){cancelQueued?.();}
  function stopAfterCurrent(){if(isSynthesizing.value){epoch++;synthStatus.value='停止后续试听，当前在途进程退出后交接。';}}
  function waitForRelease(label:string):Promise<boolean>{
    if(!isSynthesizing.value)return Promise.resolve(true);
    if(cancelQueued)return Promise.resolve(false);
    waitingFor.value=label;
    return new Promise(resolve=>{
      const settle=(ok:boolean)=>{unwatch();cancelQueued=null;waitingFor.value='';resolve(ok);};
      const unwatch=watch(isSynthesizing,busy=>{if(!busy)settle(true);},{flush:'sync'});
      cancelQueued=()=>settle(false);
    });
  }

  // 当项目、版本、讲稿内容、讲师授权或只读状态变化时，递增 epoch 以丢弃过期响应。
  // 切换页面/步骤不会触发失效，从而允许试听合成在后台继续并在返回时自动接续状态。
  watch(
    () => [
      editor.projectId,
      editor.activeRevision,
      editor.contentVersion,
      session.selectedSpeakerId,
      session.selectedSpeaker?.speakerRev,
      session.selectedSpeaker?.authorized,
      editor.readOnly,
      session.sourceMissing,
    ],
    () => {
      cancelWaiting();epoch++;
      playedSources.value = {};
      batchResult.value = null;
      synthError.value = '';
      if (isSynthesizing.value) {
        synthStatus.value = '正在等待上一轮试听合成结束…';
      } else {
        synthStatus.value = '';
      }
    },
    { flush: 'sync' },
  );

  const canGenerate = computed(
    () =>
      session.canSynthesizeVoice &&
      !editor.readOnly &&
      !session.sourceMissing &&
      !isSynthesizing.value,
  );

  async function renderUnit(
    u: DemoUnitExtended,
    speed: number,
    ticket: number,
    version: number,
  ) {
    const speaker = session.selectedSpeaker;
    if (
      !speaker ||
      !session.canSynthesizeVoice ||
      editor.readOnly ||
      session.sourceMissing ||
      ticket !== epoch
    ) {
      return null;
    }
    const leak=questionProblem(u,editor.units);if(leak){synthError.value=leak;return null;}
    const text = u.tts_input?.trim() ? u.tts_input : u.narration;
    if (!text.trim()) {
      synthError.value = '当前语段为空，请先补写讲稿。';
      return null;
    }
    const res = await synthesizePreviewAudio({
      speaker_id: speaker.id,
      speaker_rev: speaker.speakerRev,
      unit_id: u.id,
      page: u.page,
      text,
      source_text: u.narration,
      speed,
    });
    if (
      ticket !== epoch ||
      version !== editor.contentVersion ||
      speaker !== session.selectedSpeaker ||
      !session.canSynthesizeVoice ||
      editor.readOnly ||
      session.sourceMissing
    ) {
      return null;
    }
    if (!res.ok) {
      editor.selectUnit(u.id);
      synthError.value = '第 ' + u.page + ' 页语音合成失败：' + res.error.message;
      return null;
    }
    const d = res.data;
    if (
      d.unit_id !== u.id ||
      d.page !== u.page ||
      d.speaker_id !== speaker.id ||
      d.speaker_rev !== speaker.speakerRev ||
      !Number.isSafeInteger(d.duration_ms) ||
      d.duration_ms <= 0 ||
      typeof d.needs_review !== 'boolean' ||
      !d.audio_data_url?.startsWith('data:audio/wav;base64,UklGR') ||
      d.audio_data_url.length < 100
    ) {
      synthError.value = '收到无效或过期的试听结果，请重新生成。';
      return null;
    }
    return d;
  }

  async function synthesizePageAudio(
    page: number,
    ticket: number,
    version: number,
  ): Promise<{ ok: boolean; engine?: string; durationMs?: number }> {
    const slide = session.slides.find((s) => s.page === page);
    if (!slide || ticket !== epoch || editor.readOnly || session.sourceMissing) {
      return { ok: false };
    }
    const pageUnits = editor.units.filter((u) => u.page === page);
    if (pageUnits.length === 0) {
      synthError.value = '该页没有可合成的讲稿。';
      return { ok: false };
    }
    const received = [];
    for (const [index, u] of pageUnits.entries()) {
      if (index > 0) synthStatus.value = `正在合成第 ${page} 页试听语音（${index + 1}/${pageUnits.length} 段）…`;
      const audio = await renderUnit(u, u.speed, ticket, version);
      if (
        !audio ||
        ticket !== epoch ||
        version !== editor.contentVersion ||
        slide !== session.slides.find((s) => s.page === page)
      ) {
        return { ok: false };
      }
      received.push(audio);
    }
    for (const audio of received) {
      delete playedSources.value[audio.unit_id];
      editor.setUnitAudio(audio.unit_id, audio.audio_data_url, audio.duration_ms);
    }
    slide.sampleGenerated = true;
    if (received.some((a) => a.needs_review)) {
      synthError.value = '本次仅生成试听，未做字幕对齐；正式制作时会核对读音。';
    }
    return {
      ok: true,
      engine: received[0]?.engine,
      durationMs: received.reduce((ms, a) => ms + a.duration_ms, 0),
    };
  }

  async function redubUnit(id: string, speed: number, pause: number): Promise<boolean> {
    const unit = editor.selectedUnit;
    if (!canGenerate.value || !unit || unit.id !== id || unit.locked) return false;
    if (
      !(speed >= 0.7 && speed <= 1.4) ||
      !Number.isInteger(pause) ||
      pause < 0 ||
      pause > 5000
    ) {
      synthError.value = '语速需在 0.7 至 1.4 之间，停顿需在 0 至 5000 毫秒之间。';
      return false;
    }
    const ticket = epoch;
    const version = editor.contentVersion;
    const runId = ++activeRunId;
    isSynthesizing.value = true;
    startSynthTimer();
    editor.isPlaying = false;
    editor.discardPendingRedub();
    synthStatus.value = '正在生成当前语段的新试听…';
    synthError.value = '';
    try {
      const audio = await renderUnit(unit, speed, ticket, version);
      if (
        audio &&
        ticket === epoch &&
        version === editor.contentVersion &&
        editor.units.includes(unit)
      ) {
        editor.startSegmentRedub(
          id,
          'neutral',
          speed,
          pause,
          audio.audio_data_url,
          audio.duration_ms,
          audio.needs_review,
        );
        return true;
      }
      return false;
    } catch (err) {
      if (ticket === epoch) {
        synthError.value =
          '当前语段试听生成失败：' + (err instanceof Error ? err.message : String(err));
      }
      return false;
    } finally {
      if (activeRunId === runId) {
        stopSynthTimer();
        isSynthesizing.value = false;
        synthStatus.value = '';
      }
    }
  }

  async function generateSampleUnit(unitId: string): Promise<boolean> {
    if (!canGenerate.value) return false;
    const unit = editor.units.find((u) => u.id === unitId);
    if (!unit) return false;
    editor.isPlaying = false;
    editor.discardPendingRedub();
    const ticket = epoch;
    const version = editor.contentVersion;
    const runId = ++activeRunId;
    isSynthesizing.value = true;
    startSynthTimer();
    synthError.value = '';
    synthStatus.value = `正在快听合成第 ${unit.page} 页 · ${unit.id}…`;
    try {
      const audio = await renderUnit(unit, unit.speed, ticket, version);
      if (
        !audio ||
        ticket !== epoch ||
        version !== editor.contentVersion ||
        !editor.units.includes(unit)
      ) {
        return false;
      }
      delete playedSources.value[audio.unit_id];
      editor.setUnitAudio(audio.unit_id, audio.audio_data_url, audio.duration_ms);
      const slide = session.slides.find((s) => s.page === unit.page);
      if (slide) {
        const pageUnits = editor.units.filter((u) => u.page === unit.page);
        if (pageUnits.length > 0 && pageUnits.every((u) => !!u.audioDataUrl)) {
          slide.sampleGenerated = true;
        }
      }
      const sec = (audio.duration_ms / 1000).toFixed(1);
      editor.impactNotice = `语段 ${unit.id} 快听已就绪（约 ${sec} 秒），可直接点击播放试听`;
      if (audio.needs_review) {
        synthError.value = '本次仅生成试听，未做字幕对齐；正式制作时会核对读音。';
      }
      return true;
    } catch (err) {
      if (ticket === epoch) {
        synthError.value = `语段 ${unit.id} 快听失败：${err instanceof Error ? err.message : String(err)}`;
      }
      return false;
    } finally {
      if (activeRunId === runId) {
        stopSynthTimer();
        isSynthesizing.value = false;
        synthStatus.value = '';
      }
    }
  }

  async function generateSamplePage(page: number): Promise<boolean> {
    if (!canGenerate.value) return false;
    editor.isPlaying = false;
    editor.discardPendingRedub();
    const ticket = epoch;
    const version = editor.contentVersion;
    const runId = ++activeRunId;
    isSynthesizing.value = true;
    startSynthTimer();
    synthError.value = '';
    synthStatus.value = `正在合成第 ${page} 页试听语音...`;
    try {
      const res = await synthesizePageAudio(page, ticket, version);
      if (res.ok && ticket === epoch && version === editor.contentVersion) {
        const batch = batchResult.value;
        if (batch && (batch.failed.includes(page) || batch.pending.includes(page))) {
          batchResult.value = {
            completed: [...new Set([...batch.completed, page])].sort((a, b) => a - b),
            failed: batch.failed.filter(p => p !== page),
            pending: batch.pending.filter(p => p !== page),
          };
        }
        const sec = ((res.durationMs ?? 0) / 1000).toFixed(1);
        editor.impactNotice = `第 ${page} 页试听语音已生成（${res.engine || '本地语音'}，约 ${sec} 秒），点击「试听当前页」即可播放`;
        return true;
      }
      return false;
    } catch (err) {
      if (ticket === epoch) {
        synthError.value = `第 ${page} 页语音合成失败：${err instanceof Error ? err.message : String(err)}`;
      }
      return false;
    } finally {
      if (activeRunId === runId) {
        stopSynthTimer();
        isSynthesizing.value = false;
        synthStatus.value = '';
      }
    }
  }

  async function generateRepresentativeSamples(): Promise<boolean> {
    if (!canGenerate.value || session.slides.length === 0) return false;
    editor.isPlaying = false;
    editor.discardPendingRedub();
    const ticket = epoch;
    const version = editor.contentVersion;
    const runId = ++activeRunId;
    isSynthesizing.value = true;
    startSynthTimer();
    synthError.value = '';
    const total = session.slides.length;
    const targetPages = Array.from(new Set([0, Math.floor((total - 1) / 2), total - 1]))
      .map(i => session.slides[i]!.page);
    const completed: number[] = [];
    const failed: number[] = [];
    const reasons: string[] = [];
    batchResult.value = { completed: [], failed: [], pending: [...targetPages] };
    const current = () => ticket === epoch && version === editor.contentVersion;
    try {
      for (const [idx, page] of targetPages.entries()) {
        if (!current()) return false;
        synthStatus.value = `正在合成抽查页：第 ${page} 页 (${idx + 1}/${targetPages.length})...`;
        synthError.value = '';
        try {
          const result = await synthesizePageAudio(page, ticket, version);
          if (!current()) return false;
          if (result.ok) completed.push(page);
          else {
            failed.push(page);
            reasons.push(`第 ${page} 页：${synthError.value || '未获得有效试听'}`);
          }
        } catch (err) {
          if (!current()) return false;
          failed.push(page);
          reasons.push(`第 ${page} 页：${err instanceof Error ? err.message : String(err)}`);
        }
        batchResult.value = { completed: [...completed], failed: [...failed], pending: targetPages.slice(idx + 1) };
      }
      if (!current()) return false;
      const firstDone = completed[0];
      if (firstDone !== undefined && studio.activeStep === 'sample') editor.selectPage(firstDone);
      editor.impactNotice = `抽查语音已生成 ${completed.length}/${targetPages.length} 页；请点击试听，尚未进行人工验收。`;
      if (failed.length) {
        synthError.value = `抽查未全部生成：成功 ${completed.length}/${targetPages.length}，失败页 ${failed.join('、')}。请重试失败页。 ${reasons.join('；')}`;
        return false;
      }
      synthError.value = '抽查语音已生成，未做正式字幕对齐；请试听核对，正式制作仍会核验。';
      return true;
    } finally {
      if (activeRunId === runId) {
        stopSynthTimer();
        isSynthesizing.value = false;
        synthStatus.value = '';
      }
    }
  }

  return {
    isSynthesizing, waitingFor, waitForRelease, cancelWaiting, stopAfterCurrent,
    synthStatus,
    synthError,
    synthElapsedSec,
    canGenerate,
    generatedPages,
    auditionedPages,
    batchResult,
    recordPlayedUnit,
    redubUnit,
    generateSampleUnit,
    generateSamplePage,
    generateRepresentativeSamples,
  };
});
