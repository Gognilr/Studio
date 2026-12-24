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

  let epoch = 0;
  let activeRunId = 0;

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
      epoch++;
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
    synthError.value = '';
    synthStatus.value = `正在合成第 ${page} 页试听语音...`;
    try {
      const res = await synthesizePageAudio(page, ticket, version);
      if (res.ok && ticket === epoch && version === editor.contentVersion) {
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
    synthError.value = '';
    try {
      const total = session.slides.length;
      const targetPages = Array.from(
        new Set([0, Math.floor((total - 1) / 2), total - 1]),
      ).map((i) => session.slides[i]?.page);
      const donePages: number[] = [];
      for (let idx = 0; idx < targetPages.length; idx += 1) {
        const p = targetPages[idx];
        if (p === undefined) continue;
        if (ticket !== epoch || version !== editor.contentVersion) return false;
        synthStatus.value = `正在合成抽查页：第 ${p} 页 (${idx + 1}/${targetPages.length})...`;
        const res = await synthesizePageAudio(p, ticket, version);
        if (ticket !== epoch || version !== editor.contentVersion) return false;
        if (!res.ok) break;
        donePages.push(p);
      }
      const firstDone = donePages[0];
      if (firstDone !== undefined && ticket === epoch && version === editor.contentVersion) {
        if (studio.activeStep === 'sample') {
          editor.selectPage(firstDone);
        }
        editor.impactNotice = `已合成抽查试听页（第 ${donePages.join('、')} 页），可直接点击「试听当前页」听语音效果`;
        return true;
      }
      return false;
    } catch (err) {
      if (ticket === epoch) {
        synthError.value = `抽查页语音合成失败：${err instanceof Error ? err.message : String(err)}`;
      }
      return false;
    } finally {
      if (activeRunId === runId) {
        isSynthesizing.value = false;
        synthStatus.value = '';
      }
    }
  }

  return {
    isSynthesizing,
    synthStatus,
    synthError,
    canGenerate,
    redubUnit,
    generateSamplePage,
    generateRepresentativeSamples,
  };
});
