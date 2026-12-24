<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { DemoUnitExtended } from '../fixtures/demoCourse';
import { synthesizePreviewAudio } from '../ipc/client';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import SlideRail from '../components/SlideRail/SlideRail.vue';
import PreviewPlayer from '../components/PreviewPlayer/PreviewPlayer.vue';
import NativeSamplePanel from '../components/PreviewPlayer/NativeSamplePanel.vue';
import WaveRail from '../components/WaveRail/WaveRail.vue';
import ModelAssistant from '../components/ModelAssistant.vue';
import CueEditor from '../components/CueEditor/CueEditor.vue';

const props = defineProps<{
  mode: 'script' | 'sample';
}>();

const emit = defineEmits<{
  openSpeaker: [trigger: HTMLElement | null];
}>();

const session = useImportSessionStore();
const editor = useEditorStore();

const isSynthesizing = ref(false);
const synthStatus = ref('');
const synthError = ref('');
let disposed = false;

const currentSlide = computed(
  () => session.slides.find((s) => s.page === editor.selectedPage) ?? null
);

const canAuditionCurrentPage = computed(() =>
  Boolean(session.canSynthesizeVoice && currentSlide.value?.sampleGenerated && editor.selectedUnit?.audioDataUrl)
);

const unitCountByPage = computed(() => {
  const counts: Record<number, number> = {};
  for (const u of editor.units) {
    counts[u.page] = (counts[u.page] ?? 0) + 1;
  }
  return counts;
});

function isTextEditingTarget(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  const tag = target.tagName;
  return (
    tag === 'INPUT' ||
    tag === 'TEXTAREA' ||
    tag === 'SELECT' ||
    target.isContentEditable
  );
}

/**
 * Global keyboard shortcuts for LessonDesk (ZK-07):
 * - Strictly ignores IME composition (`e.isComposing`)
 * - Space & Arrow keys do NOT trigger playback/seek while typing in inputs/textareas
 */
function handleKeydown(e: KeyboardEvent) {
  if (e.isComposing || e.keyCode === 229) return;

  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 's') {
    e.preventDefault();
    void editor.saveCurrentDraft();
    return;
  }

  if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === 'z' && !isTextEditingTarget(e.target)) {
    e.preventDefault();
    editor.undoLastEdit();
    return;
  }

  if (isTextEditingTarget(e.target)) return;

  if (e.code === 'Space') {
    e.preventDefault();
    handleAuditionCurrentPage();
  } else if (e.key === 'ArrowLeft') {
    e.preventDefault();
    editor.stepSeek(-1500);
  } else if (e.key === 'ArrowRight') {
    e.preventDefault();
    editor.stepSeek(1500);
  }
}

const generatedSampleCount = computed(
  () => session.slides.filter((s) => s.sampleGenerated).length
);

const canGenerate = computed(() => session.canSynthesizeVoice && !editor.readOnly && !session.sourceMissing && !isSynthesizing.value);

async function renderUnit(u: DemoUnitExtended, speed: number) {
  const speaker = session.selectedSpeaker;
  const version = editor.contentVersion;
  if (!speaker || !session.canSynthesizeVoice || editor.readOnly || session.sourceMissing || disposed) return null;
  const text = u.tts_input?.trim() ? u.tts_input : u.narration;
  if (!text.trim()) {
    synthError.value = '当前语段为空，请先补写讲稿。';
    return null;
  }
  const res = await synthesizePreviewAudio({
    speaker_id: speaker.id, speaker_rev: speaker.speakerRev, unit_id: u.id, page: u.page, text, speed,
  });
  if (disposed || version !== editor.contentVersion || speaker !== session.selectedSpeaker ||
      !session.canSynthesizeVoice || editor.readOnly || session.sourceMissing) return null;
  if (!res.ok) {
    synthError.value = '第 ' + u.page + ' 页语音合成失败：' + res.error.message;
    return null;
  }
  const d = res.data;
  if (d.unit_id !== u.id || d.page !== u.page || d.speaker_id !== speaker.id || d.speaker_rev !== speaker.speakerRev ||
      !Number.isSafeInteger(d.duration_ms) || d.duration_ms <= 0 || typeof d.needs_review !== 'boolean' ||
      !d.audio_data_url?.startsWith('data:audio/wav;base64,UklGR') || d.audio_data_url.length < 100) {
    synthError.value = '收到无效或过期的试听结果，请重新生成。';
    return null;
  }
  return d;
}

async function handleRedub(id: string, speed: number, pause: number) {
  const unit = editor.selectedUnit;
  if (!canGenerate.value || !unit || unit.id !== id || unit.locked) return;
  if (!(speed >= 0.7 && speed <= 1.4) || !Number.isInteger(pause) || pause < 0 || pause > 5000) {
    synthError.value = '语速需在 0.7 至 1.4 之间，停顿需在 0 至 5000 毫秒之间。';
    return;
  }
  isSynthesizing.value = true;
  editor.isPlaying = false;
  editor.discardPendingRedub();
  synthStatus.value = '正在生成当前语段的新试听…';
  synthError.value = '';
  try {
    const audio = await renderUnit(unit, speed);
    if (audio && !disposed && editor.selectedUnit === unit) {
      editor.startSegmentRedub(id, 'neutral', speed, pause, audio.audio_data_url, audio.duration_ms, audio.needs_review);
    }
  } finally {
    isSynthesizing.value = false;
    synthStatus.value = '';
  }
}

async function synthesizePageAudio(page: number): Promise<{ ok: boolean; engine?: string; durationMs?: number }> {
  const slide = session.slides.find((s) => s.page === page);
  if (!slide || disposed || editor.readOnly || session.sourceMissing) return { ok: false };
  const version = editor.contentVersion;
  const pageUnits = editor.units.filter((u) => u.page === page);
  if (pageUnits.length === 0) {
    synthError.value = '该页没有可合成的讲稿。';
    return { ok: false };
  }
  const received = [];
  for (const u of pageUnits) {
    const audio = await renderUnit(u, u.speed);
    if (!audio || disposed || version !== editor.contentVersion ||
        slide !== session.slides.find((s) => s.page === page)) return { ok: false };
    received.push(audio);
  }
  for (const audio of received) editor.setUnitAudio(audio.unit_id, audio.audio_data_url, audio.duration_ms);
  slide.sampleGenerated = true;
  if (received.some(a => a.needs_review)) synthError.value = '转写与读音有差异，仅供本机试听，请核对后再制作。';
  return { ok: true, engine: received[0]?.engine, durationMs: received.reduce((ms, a) => ms + a.duration_ms, 0) };
}

async function handleGenerateSamplePage(page: number) {
  if (!canGenerate.value) {
    if (!session.canSynthesizeVoice) emit('openSpeaker', null);
    return;
  }
  editor.isPlaying = false;
  editor.discardPendingRedub();
  isSynthesizing.value = true;
  synthError.value = '';
  synthStatus.value = `正在合成第 ${page} 页试听语音...`;
  try {
    const version = editor.contentVersion;
    const res = await synthesizePageAudio(page);
    if (res.ok && !disposed && version === editor.contentVersion) {
      const sec = ((res.durationMs ?? 0) / 1000).toFixed(1);
      editor.impactNotice = `第 ${page} 页试听语音已生成（${res.engine || '本地语音'}，约 ${sec} 秒），点击「试听当前页」即可播放`;
    }
  } finally {
    isSynthesizing.value = false;
    synthStatus.value = '';
  }
}

async function handleGenerateRepresentativeSamples() {
  if (!canGenerate.value || session.slides.length === 0) return;
  editor.isPlaying = false;
  editor.discardPendingRedub();
  isSynthesizing.value = true;
  synthError.value = '';
  try {
    const version = editor.contentVersion;
    const total = session.slides.length;
    const targetPages = Array.from(new Set([0, Math.floor((total - 1) / 2), total - 1]))
      .map(i => session.slides[i]?.page);
    const donePages: number[] = [];
    for (let idx = 0; idx < targetPages.length; idx += 1) {
      const p = targetPages[idx];
      if (p === undefined) continue;
      synthStatus.value = `正在合成抽查页：第 ${p} 页 (${idx + 1}/${targetPages.length})...`;
      const res = await synthesizePageAudio(p);
      if (disposed || version !== editor.contentVersion) return;
      if (!res.ok) break;
      donePages.push(p);
    }
    const firstDone = donePages[0];
    if (firstDone !== undefined) {
      editor.selectPage(firstDone);
      editor.impactNotice = `已合成抽查试听页（第 ${donePages.join('、')} 页），可直接点击「试听当前页」听语音效果`;
    }
  } finally {
    isSynthesizing.value = false;
    synthStatus.value = '';
  }
}

let advanceTimer: ReturnType<typeof setTimeout> | undefined;
let playingPage: number | null = null;
let pausedUnit: string | null = null;

function stopSequence() {
  clearTimeout(advanceTimer);
  advanceTimer = undefined;
  playingPage = null;
}

watch([() => editor.isPlaying, () => editor.selectedPage, () => editor.selectedUnitId],
  ([playing, page, unit]) => {
    clearTimeout(advanceTimer);
    advanceTimer = undefined;
    if (unit !== pausedUnit) pausedUnit = null;
    if (!playing || page !== playingPage) {
      stopSequence();
      if (playing) editor.isPlaying = false;
    }
  }, { flush: 'post' });

function handleAuditionCurrentPage() {
  if (editor.isPlaying) {
    pausedUnit = editor.selectedUnitId;
    editor.isPlaying = false;
    stopSequence();
    return;
  }
  if (!canAuditionCurrentPage.value || isSynthesizing.value) return;
  playingPage = editor.selectedPage;
  if (pausedUnit !== editor.selectedUnitId) {
    const firstOnPage = editor.units.find((u) => u.page === playingPage);
    if (firstOnPage) {
      editor.selectUnit(firstOnPage.id);
    } else {
      editor.selectPage(playingPage);
    }
  }
  pausedUnit = null;
  editor.isPlaying = true;
}

function onSegmentEnded(id: string) {
  if (disposed || !editor.isPlaying || id !== editor.selectedUnitId) return;
  const page = playingPage;
  const units = editor.units.filter((u) => u.page === page);
  const i = units.findIndex(u => u.id === id);
  const next = units[i + 1];
  if (i < 0 || !next?.audioDataUrl || page !== editor.selectedPage) {
    editor.isPlaying = false;
    stopSequence();
    return;
  }
  clearTimeout(advanceTimer);
  advanceTimer = setTimeout(() => {
    if (!disposed && editor.isPlaying && editor.selectedUnitId === id && playingPage === page) {
      editor.selectUnit(next.id);
    }
  }, (units[i]?.pause_after_ms ?? 0) / editor.playbackRate);
}

onMounted(() => {
  window.addEventListener('keydown', handleKeydown);
});

onBeforeUnmount(() => {
  disposed = true;
  stopSequence();
  editor.isPlaying = false;
  window.removeEventListener('keydown', handleKeydown);
});
</script>

<template>
  <section class="lesson-desk" :class="'lesson-desk--' + props.mode" :aria-label="props.mode === 'script' ? '编排讲稿工作台' : '预览样片工作台'">
    <SlideRail
      v-if="!session.voiceOnlyMode"
      :slides="session.slides"
      :selected-page="editor.selectedPage"
      :mode="props.mode"
      :unit-count-by-page="unitCountByPage"
      :reviewed-count-by-page="editor.reviewedCountByPage"
      @select-page="editor.selectPage"
      @generate-sample-for-page="handleGenerateSamplePage"
    />

    <div class="center-stage">
      <ModelAssistant v-if="props.mode === 'script' && !session.demoMode && session.scriptSource !== 'local_notes' && !session.offlineMode" />
      <div v-if="props.mode === 'sample'" class="sample-guide-bar" role="region" aria-label="样片生成与试听操作栏">
        <div class="sample-guide-info">
          <strong>分页语音试听（已合成 {{ generatedSampleCount }} / {{ session.slides.length }} 页）</strong>
          <span class="sample-guide-sub">
            使用已授权的平稳参考句，抽查首、中、尾页或单页语音。与下方本机音画代表片独立。
          </span>
          <span v-if="synthStatus" class="sample-status-live" role="status">{{ synthStatus }}</span>
          <span v-if="synthError" class="sample-status-err" role="alert">{{ synthError }}</span>
        </div>
        <div class="sample-guide-actions">
          <button
            type="button"
            class="btn-primary"
            :disabled="!canGenerate || session.slides.length === 0"
            @click="handleGenerateRepresentativeSamples"
          >
            {{ isSynthesizing ? '正在合成语音...' : '生成首中尾 3 页' }}
          </button>
          <button
            type="button"
            class="btn-secondary"
            :disabled="!currentSlide || !canGenerate"
            @click="currentSlide && handleGenerateSamplePage(currentSlide.page)"
          >
            生成第 {{ editor.selectedPage }} 页
          </button>
          <button
            type="button"
            class="btn-secondary"
            :disabled="!canAuditionCurrentPage || isSynthesizing"
            :title="canAuditionCurrentPage ? '试听本页已合成语音' : '请先生成本页试听语音后再试听'"
            @click="handleAuditionCurrentPage"
          >
            {{
              !canAuditionCurrentPage
                ? '本页未生成'
                : editor.isPlaying
                  ? '暂停试听'
                  : '试听当前页'
            }}
          </button>
          <button
            v-if="!session.canSynthesizeVoice"
            type="button"
            class="btn-ghost"
            @click="emit('openSpeaker', $event.currentTarget as HTMLElement)"
          >
            设置讲师声音
          </button>
        </div>
      </div>

      <span v-if="props.mode === 'script' && (synthError || synthStatus)" role="status">{{ synthError || synthStatus }}</span>
      <NativeSamplePanel v-if="props.mode === 'sample' && !session.demoMode" />
      <PreviewPlayer
        :slide="currentSlide"
        :unit="editor.selectedUnit"
        :mode="props.mode"
        :is-playing="editor.isPlaying"
        :playback-rate="editor.playbackRate"
        :subtitle-mode="editor.subtitleMode"
        :show-subtitles="editor.showSubtitles"
        :annotations="editor.annotations"
        @toggle-play="handleAuditionCurrentPage"
        @segment-ended="onSegmentEnded"
        @set-rate="(r) => (editor.playbackRate = r)"
        @toggle-subtitles="editor.showSubtitles = !editor.showSubtitles"
        @set-subtitle-mode="(m) => (editor.subtitleMode = m)"
        @update-annotation="editor.updateAnnotationCoords"
        @add-annotation="editor.addAnnotation"
        @add-annotation-at="editor.addAnnotationAt"
        @remove-annotation="editor.removeAnnotation"
      />

      <WaveRail
        :units="editor.units"
        :timeline="editor.timeline"
        :total-duration-ms="editor.totalDurationMs"
        :time-ms="editor.timeMs"
        :selected-unit-id="editor.selectedUnitId"
        @seek="editor.seekToMs"
      />
    </div>

    <CueEditor
      :slide="currentSlide"
      :mode="props.mode"
      :can-synthesize-voice="session.canSynthesizeVoice"
      :synthesizing="isSynthesizing"
      @redub="handleRedub"
      @open-speaker="(el) => emit('openSpeaker', el)"
    />
  </section>
</template>

<style scoped>
.lesson-desk {
  display: flex;
  height: 100%;
  min-height: 0;
  overflow: hidden;
}

.center-stage {
  flex: 1;
  min-width: 0;
  min-height: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  padding: var(--space-4);
  overflow-y: auto;
}

@media (max-width: 990px) {
  .lesson-desk {
    flex-direction: column;
    overflow-y: auto;
  }
}
.sample-guide-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-3) var(--space-4);
  border-radius: var(--radius-stage);
  background: var(--surface-panel);
  border: 1px solid var(--accent-border);
  box-shadow: var(--shadow-card);
}
.sample-guide-info {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.sample-guide-sub {
  font-size: 12px;
  color: var(--text-secondary);
}
.sample-status-live {
  font-size: 12px;
  color: var(--accent-primary);
  font-weight: 600;
}
.sample-status-err {
  font-size: 12px;
  color: var(--status-block);
  font-weight: 600;
}
.sample-guide-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}

.lesson-desk { background: var(--surface-shell); }
.center-stage { gap: 16px; padding: clamp(12px, 1.5vw, 22px); }
.sample-guide-bar { align-items: flex-start; gap: 14px; padding: 16px 18px; }
.sample-guide-info { gap: 5px; min-width: 0; }
.sample-guide-sub { font-size: 13px; }
.sample-guide-actions { gap: 10px; }
.sample-guide-actions > button { white-space: normal; }
@media (max-width: 990px) {
  .lesson-desk { flex-direction: column; overflow-y: visible; height: auto; }
  .center-stage { overflow: visible; flex: none; }
}

/* The text is the editing surface; the center remains an independent scroll pane. */
.lesson-desk--script,
.lesson-desk--sample {
  --rail-left-width: clamp(148px, 14.2vw, 208px);
  --rail-right-width: clamp(328px, 28vw, 420px);
}
.lesson-desk--script .center-stage {
  gap: 14px;
  padding: clamp(12px, 1.5vw, 22px);
}
@media (min-width: 991px) and (max-width: 1160px) {
  .lesson-desk--script .center-stage { gap: 10px; padding: 12px; }
}

.lesson-desk--sample .sample-guide-bar {
  box-shadow: none;
  border-color: var(--border-subtle);
  gap: 8px 12px;
  padding: 12px;
}
.lesson-desk--sample .sample-guide-info { gap: 3px; }
.lesson-desk--sample .sample-guide-actions { gap: 6px; }
.lesson-desk--sample .sample-guide-actions > button { padding-inline: 12px; }
@media (max-height: 730px) {
  .lesson-desk--sample .center-stage { gap: 8px; padding: 10px 12px; }
  .lesson-desk--sample .sample-guide-bar { padding: 8px 10px; }
  .lesson-desk--sample .sample-guide-actions > button { min-height: 36px; }
}
</style>
