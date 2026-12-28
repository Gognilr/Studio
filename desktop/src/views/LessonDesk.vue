<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { useNativeSampleStore } from '../stores/sample';
import { usePreviewAudioStore } from '../stores/previewAudio';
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
  editScript: [];
}>();

const session = useImportSessionStore();
const editor = useEditorStore();
const nativeSample = useNativeSampleStore();
const previewAudio = usePreviewAudioStore();

const compactQuery = window.matchMedia?.('(min-width: 991px) and (max-width: 1199px)');
const compact = ref(compactQuery?.matches ?? false);
const pane = ref<'script'|'picture'>('script'), pinned = ref(false);
const propertyDialog = ref<HTMLDialogElement|null>(null);
const propertyHost = ref<HTMLElement|null>(null);
function syncCompact(){compact.value=compactQuery?.matches ?? false;if(!compact.value)propertyDialog.value?.close();}
onMounted(()=>compactQuery?.addEventListener('change',syncCompact));
onBeforeUnmount(()=>compactQuery?.removeEventListener('change',syncCompact));
watch(()=>props.mode,()=>{propertyDialog.value?.close();});
const sampleTab = ref<'audio' | 'video'>(session.demoMode?'audio':'video');
const previewAudioError = ref<string | null>(null);
watch(sampleTab, (tab) => {
  if (tab === 'video') {
    editor.isPlaying = false;
  }
});
watch(() => session.demoMode, (demo) => {
  if (demo) sampleTab.value = 'audio';
});

let disposed = false;

const currentSlide = computed(
  () => session.slides.find((s) => s.page === editor.selectedPage) ?? null
);

const canPlaySelectedUnit = computed(() =>
  Boolean(editor.selectedUnit?.audioDataUrl?.startsWith('data:audio/wav;base64,')),
);

const hasAnySynthesizedAudio = computed(() =>
  editor.units.some((u) => Boolean(u.audioDataUrl?.startsWith('data:audio/wav;base64,'))),
);

const waveTransportHint = computed<{ text: string; tone: 'muted' | 'live' | 'error' } | null>(() => {
  if (previewAudioError.value) {
    return { text: previewAudioError.value, tone: 'error' };
  }
  if (props.mode === 'sample' && !canPlaySelectedUnit.value) {
    return {
      text: `请先点击上方「生成第 ${currentSlide.value?.page ?? editor.selectedPage} 页试听」后再播放`,
      tone: 'muted',
    };
  }
  if (props.mode === 'sample' && editor.isPlaying) {
    return { text: '正在播放本页试听语音...', tone: 'live' };
  }
  return null;
});

const canAuditionCurrentPage = computed(() =>
  Boolean(session.canSynthesizeVoice && editor.selectedUnit?.audioDataUrl)
);

function formatSynthElapsed(sec: number): string {
  const m = Math.floor(Math.max(0, sec) / 60);
  const s = Math.max(0, sec) % 60;
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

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

  if (isTextEditingTarget(e.target) || (e.target instanceof HTMLElement && e.target.closest('button, summary, dialog, .native-video'))) return;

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

const generatedSampleCount = computed(() => previewAudio.generatedPages.length);
const playedSampleCount = computed(() => previewAudio.auditionedPages.length);

async function handleRedub(id: string, speed: number, pause: number) {
  await previewAudio.redubUnit(id, speed, pause);
}

async function handleGenerateSamplePage(page: number) {
  if (!previewAudio.canGenerate) {
    if (!session.canSynthesizeVoice) emit('openSpeaker', null);
    return;
  }
  await previewAudio.generateSamplePage(page);
}

async function handleGenerateRepresentativeSamples() {
  await previewAudio.generateRepresentativeSamples();
}

async function handleGenerateSampleUnit() {
  if (!editor.selectedUnit) return;
  if (!previewAudio.canGenerate) {
    if (!session.canSynthesizeVoice) emit('openSpeaker', null);
    return;
  }
  await previewAudio.generateSampleUnit(editor.selectedUnit.id);
}

let advanceTimer: ReturnType<typeof setTimeout> | undefined;
let playingPage: number | null = null;
let pausedUnit: string | null = null;
let pageMode = false;
let heardFromStart = false;
watch(()=>editor.seekNonce,()=>{heardFromStart=false;},{flush:'sync'});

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

function handleAuditionCurrentPage() { toggleAudition(false); }
function handlePagePlayback() { toggleAudition(true); }
function toggleAudition(wholePage:boolean) {
  if (editor.isPlaying) {
    pausedUnit = editor.selectedUnitId;
    editor.isPlaying = false;
    stopSequence();
    return;
  }
  if (previewAudio.isSynthesizing) return;
  if(wholePage) {
    const missing=editor.units.find(u=>u.page===editor.selectedPage && !u.audioDataUrl);
    if(missing){previewAudioError.value='本页缺少语段 '+missing.id+' 的试听，请先生成本页。';return;}
  }else if (!canAuditionCurrentPage.value) return;
  previewAudioError.value=null;
  if(!pausedUnit) {
    const span=editor.timeline.find(s=>s.unitId===editor.selectedUnitId);
    heardFromStart=!!span && editor.timeMs<=span.startMs+50;
  }
  const resume=pausedUnit===editor.selectedUnitId && pageMode===wholePage;
  pageMode=wholePage;
  playingPage = editor.selectedPage;
  if (wholePage && !resume) {
    const firstOnPage = editor.units.find((u) => u.page === playingPage);
    if (firstOnPage) {
      editor.selectUnit(firstOnPage.id);heardFromStart=true;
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
  if (page !== editor.selectedPage) return;
  if(heardFromStart)previewAudio.recordPlayedUnit(id);
  heardFromStart=false;
  if(!pageMode){editor.isPlaying=false;stopSequence();return;}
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
      editor.selectUnit(next.id);heardFromStart=true;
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
  <section class="lesson-desk" :class="['lesson-desk--'+props.mode, 'pane-'+pane, { pinned }]" :aria-label="props.mode === 'script' ? '编排讲稿工作台' : '预览样片工作台'">
    <nav v-if="compact && props.mode==='script'" class="compact-tools" aria-label="讲稿工作区布局">
      <button type="button" :aria-pressed="pane==='picture'" :disabled="pinned" @click="pane='picture'">画面</button>
      <button type="button" :aria-pressed="pane==='script'" :disabled="pinned" @click="pane='script'">原句</button>
      <button type="button" :aria-pressed="pinned" @click="pinned=!pinned">{{pinned?'取消固定':'固定对照'}}</button>
      <button type="button" aria-haspopup="dialog" :disabled="!editor.selectedUnit" @click="propertyDialog?.showModal()">语段属性</button>
    </nav>
    <dialog ref="propertyDialog" class="property-drawer" :aria-label="`语段属性 · ${editor.selectedUnitId}`">
      <header><strong>语段属性 · {{editor.selectedUnitId}}</strong><button type="button" autofocus @click="propertyDialog?.close()">关闭</button></header>
      <div ref="propertyHost" />
    </dialog>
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
      <ModelAssistant area="review" v-if="props.mode === 'script' && !session.demoMode && session.scriptSource !== 'local_notes' && !session.offlineMode" />
      <div v-if="props.mode === 'sample'" class="sample-mode-tabs" role="tablist" aria-label="样片验收方式">
        <button
          type="button"
          role="tab"
          class="sample-tab"
          :class="{ active: sampleTab === 'audio' }"
          :aria-selected="sampleTab === 'audio'"
          @click="sampleTab = 'audio'"
        >
          <span>分页语音试听</span>
          <span class="sample-tab-badge tabular-nums" :class="{ ok: generatedSampleCount > 0 }">
            {{ generatedSampleCount > 0 ? `已生成 ${generatedSampleCount} · 已播放 ${playedSampleCount} 页` : '快速抽查' }}
          </span>
        </button>
        <button
          v-if="!session.demoMode"
          type="button"
          role="tab"
          class="sample-tab"
          :class="{ active: sampleTab === 'video' }"
          :aria-selected="sampleTab === 'video'"
          @click="sampleTab = 'video'"
        >
          <span>本机代表片</span>
          <span class="sample-tab-badge" :class="{ ok: nativeSample.playable }">
            {{ nativeSample.playable ? '可播放' : '音画验证·可选' }}
          </span>
        </button>
      </div>

      <div v-if="props.mode === 'sample' && sampleTab === 'audio'" class="sample-guide-bar" role="region" aria-label="样片生成与试听操作栏">
        <div class="sample-guide-info">
          <strong>分页语音试听（已合成 {{ generatedSampleCount }}/{{ session.slides.length }} 页，已播放完整 {{ playedSampleCount }} 页）</strong>
          <span class="sample-guide-sub">
            建议先抽查首、中、尾 3 页或当前页语音；听出问题可在右侧直接改发音、语速和停顿。
          </span>
          <div v-if="previewAudio.synthStatus" class="sample-status-pill" role="status">
            <span class="synth-dot" aria-hidden="true" />
            <span>{{ previewAudio.synthStatus }}</span>
            <span class="tabular-nums synth-timer">已用时 {{ formatSynthElapsed(previewAudio.synthElapsedSec) }}</span>
          </div>
          <span v-if="previewAudio.synthError" class="sample-status-err" role="alert">{{ previewAudio.synthError }}</span>
        </div>
        <div class="sample-guide-actions">
          <button
            type="button"
            class="btn-primary"
            :disabled="!previewAudio.canGenerate || session.slides.length === 0"
            @click="handleGenerateRepresentativeSamples"
          >
            {{ previewAudio.isSynthesizing ? '正在合成语音...' : '生成首中尾 3 页' }}
          </button>
          <button
            type="button"
            class="btn-secondary"
            :disabled="!currentSlide || !previewAudio.canGenerate"
            @click="currentSlide && handleGenerateSamplePage(currentSlide.page)"
          >
            生成第 {{ editor.selectedPage }} 页
          </button>
          <button
            type="button"
            class="btn-secondary"
            :disabled="!canAuditionCurrentPage || previewAudio.isSynthesizing"
            :title="canAuditionCurrentPage ? '试听本页已合成语音' : '请先生成本页试听语音后再试听'"
            @click="handlePagePlayback"
          >
            {{
              !canAuditionCurrentPage
                ? '本页未生成'
                : editor.isPlaying
                  ? '暂停试听'
                  : '试听当前页'
            }}
          </button>
          <button class="btn-secondary" :disabled="!canAuditionCurrentPage || previewAudio.isSynthesizing" @click="handleAuditionCurrentPage">只听选中句</button>
          <button
            type="button"
            class="btn-secondary"
            :disabled="!editor.selectedUnit || !previewAudio.canGenerate"
            :title="editor.selectedUnit ? `仅合成当前语段 ${editor.selectedUnit.id}，快速试听音色与停顿` : '请先选中语段'"
            @click="handleGenerateSampleUnit"
          >
            仅试听当前语段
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

      <span v-if="props.mode === 'script' && (previewAudio.synthError || previewAudio.synthStatus)" role="status">{{ previewAudio.synthError || previewAudio.synthStatus }}</span>
      <NativeSamplePanel v-if="props.mode === 'sample' && !session.demoMode && sampleTab === 'video'" />
      <PreviewPlayer
        v-if="props.mode === 'script' || sampleTab === 'audio'"
        :slide="currentSlide"
        :unit="editor.selectedUnit"
        :mode="props.mode"
        :is-playing="editor.isPlaying"
        :playback-rate="editor.playbackRate"
        :subtitle-mode="editor.subtitleMode"
        :show-subtitles="editor.showSubtitles"
        :annotations="editor.annotations"
        :hide-transport="true"
        @toggle-play="handleAuditionCurrentPage"
        @segment-ended="onSegmentEnded"
        @set-rate="(r) => (editor.playbackRate = r)"
        @toggle-subtitles="editor.showSubtitles = !editor.showSubtitles"
        @set-subtitle-mode="(m) => (editor.subtitleMode = m)"
        @update-annotation="editor.updateAnnotationCoords"
        @add-annotation="editor.addAnnotation"
        @add-annotation-at="editor.addAnnotationAt"
        @remove-annotation="editor.removeAnnotation"
        @audio-error-change="(err) => (previewAudioError = err)"
      />

      <WaveRail
        v-if="(props.mode === 'script' && hasAnySynthesizedAudio) || (props.mode === 'sample' && sampleTab === 'audio')"
        :units="editor.units"
        :timeline="editor.timeline"
        :total-duration-ms="editor.totalDurationMs"
        :time-ms="editor.timeMs"
        :selected-unit-id="editor.selectedUnitId"
        :selected-page="editor.selectedPage"
        :default-scope="props.mode === 'sample' ? 'page' : 'course'"
        :is-playing="editor.isPlaying"
        :show-transport="true"
        :can-play="canPlaySelectedUnit"
        :playback-rate="editor.playbackRate"
        :transport-hint="waveTransportHint?.text ?? null"
        :transport-hint-tone="waveTransportHint?.tone ?? 'muted'"
        @seek="editor.seekToMs"
        @toggle-play="handleAuditionCurrentPage"
        @set-rate="(r) => (editor.playbackRate = r)"
      />
    </div>

    <CueEditor
      :compact-properties="compact && props.mode==='script'"
      :property-host="propertyHost"
      :slide="currentSlide"
      :mode="props.mode"
      :can-synthesize-voice="session.canSynthesizeVoice"
      :synthesizing="previewAudio.isSynthesizing"
      @redub="handleRedub"
      @open-speaker="(el) => emit('openSpeaker', el)"
      @edit-script="emit('editScript')"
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
.sample-status-pill {
  margin-top: 4px;
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 5px 11px;
  border-radius: 10px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
  font-size: 12px;
  color: var(--text-secondary);
  font-weight: 600;
}
@keyframes synthShimmer {
  from { background-position: 0% 0%; }
  to { background-position: 200% 0%; }
}
.synth-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: var(--status-running);
  flex-shrink: 0;
}
.synth-timer {
  color: var(--text-secondary);
  font-weight: 700;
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
  gap: 6px 12px;
  padding: 8px 12px;
}
@media (min-width: 991px) and (min-height: 700px) {
  .lesson-desk--sample .center-stage {
    gap: 8px;
    padding: 10px 16px;
    overflow-y: auto;
  }
}
.sample-mode-tabs {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 4px;
  border-radius: var(--radius-stage);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  align-self: flex-start;
}
.sample-tab {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  min-height: 34px;
  padding: 4px 12px;
  border: 1px solid transparent;
  border-radius: calc(var(--radius-stage) - 2px);
  background: transparent;
  color: var(--text-secondary);
  font-size: 13px;
  font-weight: 600;
  cursor: pointer;
}
.sample-tab.active {
  background: var(--surface-panel);
  color: var(--text-primary);
  border-color: var(--accent-border);
  box-shadow: var(--shadow-card);
}
.sample-tab-badge {
  font-size: 11px;
  font-weight: 500;
  padding: 1px 7px;
  border-radius: var(--radius-pill);
  background: var(--surface-track);
  color: var(--text-secondary);
}
.sample-tab-badge.ok {
  background: var(--status-ok-bg);
  color: var(--status-ok);
}
.lesson-desk--sample .sample-guide-info { gap: 3px; }
.lesson-desk--sample .sample-guide-actions { gap: 6px; }
.lesson-desk--sample .sample-guide-actions > button { padding-inline: 12px; }
@media (max-height: 730px) {
  .lesson-desk--sample .center-stage { gap: 8px; padding: 10px 12px; }
  .lesson-desk--sample .sample-guide-bar { padding: 8px 10px; }
  .lesson-desk--sample .sample-guide-actions > button { min-height: 36px; }
}

.compact-tools,.property-drawer header {display:flex;align-items:center;gap:8px;}
.compact-tools{grid-area:tools;padding:4px 12px;border-bottom:1px solid var(--border-subtle);background:var(--surface-panel);}
.compact-tools button,.property-drawer header button{min-height:32px;}
.compact-tools [aria-pressed=true]{background:var(--surface-active-cue);border-color:var(--accent-border);}
.property-drawer{position:fixed;inset:0 0 0 auto;margin:0;width:min(320px,100vw);max-height:100dvh;height:100dvh;overflow:auto;box-sizing:border-box;padding:12px;background:var(--surface-panel);color:var(--text-primary);border:1px solid var(--border-subtle);}
.property-drawer::backdrop{background:rgb(30 40 45 / .22);}
.property-drawer header{justify-content:space-between;}
@media(min-width:991px) and (max-width:1199px){
.lesson-desk--script{display:grid;grid-template-columns:136px minmax(0,1fr);grid-template-rows:auto minmax(0,1fr);grid-template-areas:"tools tools" "rail main";--rail-left-width:136px;}
.lesson-desk--script > :deep(.slide-rail){grid-area:rail;}
.lesson-desk--script .center-stage,.lesson-desk--script > :deep(.cue-editor){grid-area:main;min-width:0;width:auto;}
.lesson-desk--script:not(.pinned).pane-script .center-stage,.lesson-desk--script:not(.pinned).pane-picture > :deep(.cue-editor){display:none;}
.lesson-desk--script.pinned{grid-template-columns:136px minmax(0,1fr) minmax(350px,1fr);grid-template-areas:"tools tools tools" "rail picture main";}
.lesson-desk--script.pinned .center-stage{grid-area:picture;}
}
</style>
