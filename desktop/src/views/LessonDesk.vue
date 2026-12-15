<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { synthesizePreviewAudio } from '../ipc/client';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import SlideRail from '../components/SlideRail/SlideRail.vue';
import PreviewPlayer from '../components/PreviewPlayer/PreviewPlayer.vue';
import WaveRail from '../components/WaveRail/WaveRail.vue';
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
  Boolean(currentSlide.value?.sampleGenerated && editor.selectedUnit?.audioDataUrl)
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
    if (props.mode === 'sample' && !canAuditionCurrentPage.value) return;
    editor.togglePlay();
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

async function synthesizePageAudio(page: number): Promise<{ ok: boolean; engine?: string; durationMs?: number }> {
  const slide = session.slides.find((s) => s.page === page);
  if (!slide || disposed || editor.readOnly || session.sourceMissing) return { ok: false };
  const version = editor.contentVersion;
  const currentSpeaker = session.selectedSpeakerId;
  const received: Array<{ id: string; url: string; duration: number }> = [];
  const pageUnits = editor.units.filter((u) => u.page === page);
  if (pageUnits.length === 0) return { ok: false };

  let lastEngine = '';
  let totalMs = 0;
  for (const u of pageUnits) {
    const speakText = (u.tts_input || u.narration || slide.title).trim();
    const res = await synthesizePreviewAudio({
      unit_id: u.id,
      page,
      text: speakText,
      speed: u.speed || 1.0,
    });
    if (disposed || version !== editor.contentVersion || currentSpeaker !== session.selectedSpeakerId ||
        slide !== session.slides.find((s) => s.page === page)) return { ok: false };
    if (!res.ok) {
      synthError.value = `第 ${page} 页语音合成失败：${res.error.message}`;
      return { ok: false };
    }
    lastEngine = res.data.engine;
    totalMs += res.data.duration_ms;
    received.push({ id: u.id, url: res.data.audio_data_url, duration: res.data.duration_ms });
  }
  for (const audio of received) editor.setUnitAudio(audio.id, audio.url, audio.duration);
  slide.sampleGenerated = true;
  return { ok: true, engine: lastEngine, durationMs: totalMs };
}

async function handleGenerateSamplePage(page: number) {
  if (isSynthesizing.value) return;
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
  if (isSynthesizing.value || session.slides.length === 0) return;
  isSynthesizing.value = true;
  synthError.value = '';
  try {
    const version = editor.contentVersion;
    const total = session.slides.length;
    const targetPages = Array.from(new Set<number>([1, Math.ceil(total / 2), total])).sort(
      (a, b) => a - b
    );
    const donePages: number[] = [];
    for (let idx = 0; idx < targetPages.length; idx += 1) {
      const p = targetPages[idx];
      if (p === undefined) continue;
      synthStatus.value = `正在合成抽查页：第 ${p} 页 (${idx + 1}/${targetPages.length})...`;
      const res = await synthesizePageAudio(p);
      if (disposed || version !== editor.contentVersion) return;
      if (res.ok) donePages.push(p);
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

function handleAuditionCurrentPage() {
  if (!canAuditionCurrentPage.value || isSynthesizing.value) return;
  editor.togglePlay();
}

onMounted(() => {
  window.addEventListener('keydown', handleKeydown);
});

onBeforeUnmount(() => {
  disposed = true;
  window.removeEventListener('keydown', handleKeydown);
});
</script>

<template>
  <section class="lesson-desk" :aria-label="props.mode === 'script' ? '编排讲稿工作台' : '预览样片工作台'">
    <SlideRail
      v-if="!session.voiceOnlyMode"
      :slides="session.slides"
      :selected-page="editor.selectedPage"
      :mode="props.mode"
      :unit-count-by-page="unitCountByPage"
      @select-page="editor.selectPage"
      @generate-sample-for-page="handleGenerateSamplePage"
    />

    <div class="center-stage">
      <div v-if="props.mode === 'sample'" class="sample-guide-bar" role="region" aria-label="样片生成与试听操作栏">
        <div class="sample-guide-info">
          <strong>样片试听与确认（已生成 {{ generatedSampleCount }} / {{ session.slides.length }} 页）</strong>
          <span class="sample-guide-sub">
            不用等整套课件全部渲染：先抽查合成 3 页（首/中/尾）或单页语音，试听语速满意后即可点右下角直接制作全课。
          </span>
          <span v-if="synthStatus" class="sample-status-live" role="status">{{ synthStatus }}</span>
          <span v-if="synthError" class="sample-status-err" role="alert">{{ synthError }}</span>
        </div>
        <div class="sample-guide-actions">
          <button
            type="button"
            class="btn-primary"
            :disabled="isSynthesizing || session.slides.length === 0"
            @click="handleGenerateRepresentativeSamples"
          >
            {{ isSynthesizing ? '正在合成语音...' : '抽查生成 3 页试听（首/中/尾）' }}
          </button>
          <button
            type="button"
            class="btn-secondary"
            :disabled="!currentSlide || isSynthesizing"
            @click="currentSlide && handleGenerateSamplePage(currentSlide.page)"
          >
            生成第 {{ editor.selectedPage }} 页试听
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
                ? '试听当前页（未生成）'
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

      <PreviewPlayer
        :slide="currentSlide"
        :unit="editor.selectedUnit"
        :mode="props.mode"
        :is-playing="editor.isPlaying"
        :playback-rate="editor.playbackRate"
        :subtitle-mode="editor.subtitleMode"
        :show-subtitles="editor.showSubtitles"
        :annotations="editor.annotations"
        @toggle-play="editor.togglePlay()"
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
</style>
