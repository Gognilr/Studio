<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { containRect, imagePoint, annotationStyle, type Rect } from './imageGeometry';
import { computeKaraokeSplit } from './karaokeSync';
import type { AnnotationBox, AnnotationKind, DemoSlideMeta, DemoUnitExtended } from '../../fixtures/demoCourse';
import { useEditorStore } from '../../stores/editor';
import { useImportSessionStore } from '../../stores/session';

const props = defineProps<{
  slide: DemoSlideMeta | null;
  unit: DemoUnitExtended | null;
  mode: 'script' | 'sample';
  isPlaying: boolean;
  playbackRate: 0.75 | 1 | 1.25 | 1.5;
  subtitleMode: 'soft_track' | 'burned';
  showSubtitles: boolean;
  annotations: AnnotationBox[];
  hideTransport?: boolean;
}>();

const emit = defineEmits<{
  togglePlay: [];
  segmentEnded: [id: string];
  setRate: [rate: 0.75 | 1 | 1.25 | 1.5];
  toggleSubtitles: [];
  setSubtitleMode: [mode: 'soft_track' | 'burned'];
  updateAnnotation: [id: string, patch: Partial<Pick<AnnotationBox, 'x' | 'y' | 'w' | 'h' | 'triggerWord'>>];
  addAnnotation: [page: number, unitId: string, kind: AnnotationKind];
  addAnnotationAt: [page: number, unitId: string, kind: AnnotationKind, rect: { x: number; y: number; w: number; h: number }];
  removeAnnotation: [id: string];
  audioErrorChange: [error: string | null];
}>();

const editor = useEditorStore();
const session = useImportSessionStore();
const showVisualTools = ref(false);
const showCoordInputs = ref(false);
const activeBrush = ref<AnnotationKind | null>(null);
watch(() => props.mode, (m) => {
  if (m === 'sample') {
    activeBrush.value = null;
    showVisualTools.value = false;
  }
}, { immediate: true });
const canvasInnerRef = ref<HTMLElement | null>(null);
const imageRef = ref<HTMLImageElement | null>(null);
const stageSize = ref({ w: 0, h: 0 });
const imageSize = ref<{ w: number; h: number } | null>(null);
let resizeObserver: ResizeObserver | undefined;
function measureStage() {
  const box = canvasInnerRef.value?.getBoundingClientRect();
  if (box) stageSize.value = { w: box.width, h: box.height };
}
function measureImage() {
  const img = imageRef.value;
  imageSize.value = img?.naturalWidth && img.naturalHeight
    ? { w: img.naturalWidth, h: img.naturalHeight } : null;
  measureStage();
}
const imageFrame = computed(() => {
  const { w, h } = stageSize.value;
  if (!props.slide?.imageDataUrl) return session.demoMode ? containRect(w, h, w, h) : null;
  const img = imageSize.value;
  return img ? containRect(w, h, img.w, img.h) : null;
});
function overlayStyle(rect: Rect) {
  const frame = imageFrame.value;
  return frame ? annotationStyle(rect, frame, stageSize.value.w, stageSize.value.h)
    : { visibility: 'hidden' as const };
}
onMounted(() => {
  measureStage();
  measureImage();
  if (canvasInnerRef.value && typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(measureStage);
    resizeObserver.observe(canvasInnerRef.value);
  }
});
watch(() => props.slide?.imageDataUrl, () => { imageSize.value = null; }, { flush: 'sync' });
watch(() => [props.slide?.page, props.unit?.id], () => {
  dragState.value = null;
  annEdit.value = null;
}, { flush: 'sync' });
const audioRef = ref<HTMLAudioElement | null>(null);
const audioError = ref<string | null>(null);
watch(audioError, (err) => {
  emit('audioErrorChange', err);
});
const captionRef = ref<HTMLElement | null>(null);
const karaokeCursorRef = ref<HTMLElement | null>(null);
let activeBlobUrl: string | null = null;

interface DragState {
  startX: number;
  startY: number;
  currX: number;
  currY: number;
}
const dragState = ref<DragState | null>(null);

interface AnnEditState {
  id: string;
  mode: 'move' | 'resize';
  startPt: { x: number; y: number };
  orig: { x: number; y: number; w: number; h: number };
}
const annEdit = ref<AnnEditState | null>(null);

function startAnnEdit(ann: AnnotationBox, mode: 'move' | 'resize', e: PointerEvent) {
  if (props.mode === 'sample' || activeBrush.value) return;
  const pt = getNormalizedPoint(e);
  if (!pt) return;
  e.preventDefault();
  e.stopPropagation();
  editor.selectedAnnotationId = ann.id;
  annEdit.value = {
    id: ann.id,
    mode,
    startPt: pt,
    orig: { x: ann.x, y: ann.y, w: ann.w, h: ann.h },
  };
}

function triggerMatchCount(ann: AnnotationBox): number {
  const w = ann.triggerWord.trim();
  const narration = editor.units.find(u => u.id === ann.unitId)?.narration ?? '';
  if (!w || !narration) return 0;
  let count = 0;
  let pos = 0;
  while ((pos = narration.indexOf(w, pos)) !== -1) {
    count += 1;
    pos += 1;
  }
  return count;
}

const pageAnnotations = computed(() =>
  props.slide ? props.annotations.filter((a) => a.page === props.slide?.page) : []
);

const canPlay = computed(() => {
  return Boolean(props.unit?.audioDataUrl?.startsWith('data:audio/wav;base64,'));
});

function formatTimecode(ms: number): string {
  const totalSec = Math.max(0, ms / 1000);
  const m = Math.floor(totalSec / 60);
  const s = Math.floor(totalSec % 60);
  const tenths = Math.floor((totalSec * 10) % 10);
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}.${tenths}`;
}

const currentSpan = computed(() =>
  props.unit ? editor.timeline.find((s) => s.unitId === props.unit!.id) ?? null : null,
);

const karaokeParts = computed(() => {
  if (props.mode !== 'sample' || !props.unit) {
    return computeKaraokeSplit('', 0, 0);
  }
  const span = currentSpan.value;
  const localMs = span ? editor.timeMs - span.startMs : 0;
  const durationMs = span?.durationMs ?? props.unit.duration_ms;
  return computeKaraokeSplit(props.unit.narration, localMs, durationMs, props.unit.peaks);
});

const isKaraokeActive = computed(
  () => props.mode === 'sample' && (props.isPlaying || karaokeParts.value.spokenCount > 0),
);

const isLongCaption = computed(() => Array.from(props.unit?.narration ?? '').length > 65);

watch(
  () => karaokeParts.value.spokenCount,
  () => {
    if (!props.isPlaying) return;
    const container = captionRef.value;
    const cursor = karaokeCursorRef.value;
    if (!container || !cursor || container.scrollHeight <= container.clientHeight) return;
    const containerRect = container.getBoundingClientRect();
    const cursorRect = cursor.getBoundingClientRect();
    if (cursorRect.top === 0 && cursorRect.bottom === 0) return;
    const relTop = cursorRect.top - containerRect.top + container.scrollTop;
    const relBottom = relTop + cursorRect.height;
    const visibleTop = container.scrollTop + 6;
    const visibleBottom = container.scrollTop + container.clientHeight - 6;
    if (relTop < visibleTop || relBottom > visibleBottom) {
      container.scrollTop = Math.max(0, relTop - container.clientHeight * 0.4);
    }
  },
  { flush: 'post' },
);

const eqBars = computed(() => {
  const count = 12;
  const span = currentSpan.value;
  const peaks = props.unit?.peaks ?? [];
  if (!props.isPlaying || !span || peaks.length === 0) {
    return Array.from({ length: count }, (_, i) => 18 + (i % 3) * 8);
  }
  const ratio = Math.max(0, Math.min(1, (editor.timeMs - span.startMs) / Math.max(1, span.durationMs)));
  const idx = Math.min(peaks.length - 1, Math.floor(ratio * peaks.length));
  const amp = peaks[idx] ?? 0.3;
  return Array.from({ length: count }, (_, i) => {
    const mod = 0.55 + 0.45 * Math.abs(Math.sin(editor.timeMs * 0.012 + i * 0.65));
    return Math.max(18, Math.min(100, Math.round(amp * mod * 115)));
  });
});

const brushTools: Array<{ kind: AnnotationKind; label: string }> = [
  { kind: 'circle', label: '红圈' },
  { kind: 'underline', label: '下划线' },
  { kind: 'highlight', label: '高亮框' },
  { kind: 'arrow', label: '箭头' },
];

const rates: Array<0.75 | 1 | 1.25 | 1.5> = [0.75, 1, 1.25, 1.5];

const draftBox = computed(() => {
  if (!dragState.value) return null;
  const x = Math.min(dragState.value.startX, dragState.value.currX);
  const y = Math.min(dragState.value.startY, dragState.value.currY);
  const w = Math.abs(dragState.value.currX - dragState.value.startX);
  const h = Math.abs(dragState.value.currY - dragState.value.startY);
  return { x, y, w, h };
});

function toggleBrush(kind: AnnotationKind) {
  activeBrush.value = activeBrush.value === kind ? null : kind;
}

function getNormalizedPoint(e: PointerEvent, allowClamp = false): { x: number; y: number } | null {
  const el = canvasInnerRef.value;
  const frame = imageFrame.value;
  if (!el || !frame) return null;
  const rect = el.getBoundingClientRect();
  return imagePoint(e.clientX - rect.left, e.clientY - rect.top, frame, allowClamp);
}

function onCanvasPointerDown(e: PointerEvent) {
  if (!activeBrush.value || !props.slide || !props.unit || props.unit.page !== props.slide.page) return;
  if ((e.target as HTMLElement | null)?.closest('.ann-remove-btn') || (!session.demoMode && !props.slide.imageDataUrl)) return;
  const pt = getNormalizedPoint(e);
  if (!pt) return;
  e.preventDefault();
  dragState.value = { startX: pt.x, startY: pt.y, currX: pt.x, currY: pt.y };
}

function onCanvasPointerMove(e: PointerEvent) {
  if (annEdit.value) {
    const pt = getNormalizedPoint(e, true);
    if (!pt) return;
    const { id, mode, startPt, orig } = annEdit.value;
    const dx = pt.x - startPt.x;
    const dy = pt.y - startPt.y;
    if (mode === 'move') {
      const nx = Math.max(0, Math.min(1 - orig.w, orig.x + dx));
      const ny = Math.max(0, Math.min(1 - orig.h, orig.y + dy));
      emit('updateAnnotation', id, { x: nx, y: ny });
    } else {
      const nw = Math.max(0.05, Math.min(1 - orig.x, orig.w + dx));
      const nh = Math.max(0.03, Math.min(1 - orig.y, orig.h + dy));
      emit('updateAnnotation', id, { w: nw, h: nh });
    }
    return;
  }
  if (!dragState.value) return;
  const pt = getNormalizedPoint(e, true);
  if (!pt) return;
  dragState.value = { ...dragState.value, currX: pt.x, currY: pt.y };
}

function onCanvasPointerUp() {
  if (annEdit.value) {
    annEdit.value = null;
    return;
  }
  if (!dragState.value || !activeBrush.value || !props.slide) {
    dragState.value = null;
    return;
  }
  const box = draftBox.value;
  const kind = activeBrush.value;
  const page = props.slide.page;
  const unitId = props.unit?.id;
  if (!unitId) { dragState.value = null; return; }
  dragState.value = null;

  if (!box) return;
  if (box.w < 0.025 && box.h < 0.025) {
    // Quick click: drop a sensibly sized mark centered at cursor
    const defaultW = kind === 'underline' ? 0.28 : 0.22;
    const defaultH = kind === 'underline' ? 0.04 : 0.14;
    const cx = Math.max(0.02, Math.min(1 - defaultW - 0.02, box.x - defaultW / 2));
    const cy = Math.max(0.02, Math.min(1 - defaultH - 0.02, box.y - defaultH / 2));
    emit('addAnnotationAt', page, unitId, kind, { x: cx, y: cy, w: defaultW, h: defaultH });
  } else {
    emit('addAnnotationAt', page, unitId, kind, {
      x: box.x,
      y: box.y,
      w: Math.max(0.04, box.w),
      h: Math.max(kind === 'underline' ? 0.025 : 0.04, box.h),
    });
  }
}

function revokeActiveBlobUrl() {
  if (activeBlobUrl && typeof URL !== 'undefined' && typeof URL.revokeObjectURL === 'function') {
    URL.revokeObjectURL(activeBlobUrl);
    activeBlobUrl = null;
  }
}

function toPlayableAudioUrl(dataUrl: string): string {
  if (!dataUrl.startsWith('data:')) return dataUrl;
  const commaIdx = dataUrl.indexOf(',');
  if (commaIdx < 0) return dataUrl;
  const header = dataUrl.slice(5, commaIdx);
  const mime = header.split(';')[0] || 'audio/wav';
  const b64 = dataUrl.slice(commaIdx + 1);
  if (typeof atob !== 'function' || typeof Blob === 'undefined' || typeof URL?.createObjectURL !== 'function') {
    return dataUrl;
  }
  const binary = atob(b64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i += 1) {
    bytes[i] = binary.charCodeAt(i);
  }
  revokeActiveBlobUrl();
  activeBlobUrl = URL.createObjectURL(new Blob([bytes], { type: mime }));
  return activeBlobUrl;
}

let playAttempt = 0;
let playingUnit = '';
let playingSource = '';
let rafId: number | null = null;
let pendingSeekOffsetSec: number | null = null;

function stopProgressLoop() {
  if (rafId !== null && typeof cancelAnimationFrame === 'function') {
    cancelAnimationFrame(rafId);
  }
  rafId = null;
}

function syncAudioTime() {
  const audio = audioRef.value;
  const span = currentSpan.value;
  if (!audio || !span || !props.unit || playingUnit !== props.unit.id) return;
  const offsetMs = Math.max(0, audio.currentTime * 1000);
  editor.setPlaybackTimeMs(Math.min(span.endMs, span.startMs + offsetMs));
}

function startProgressLoop() {
  stopProgressLoop();
  if (typeof requestAnimationFrame !== 'function') return;
  const step = () => {
    if (!props.isPlaying) {
      stopProgressLoop();
      return;
    }
    syncAudioTime();
    rafId = requestAnimationFrame(step);
  };
  rafId = requestAnimationFrame(step);
}

function applySeekToAudio() {
  const audio = audioRef.value;
  const span = currentSpan.value;
  if (!audio || !span || !canPlay.value) return;
  const offsetSec = Math.max(0, (editor.timeMs - span.startMs) / 1000);
  const clampedSec = Number.isFinite(audio.duration) && audio.duration > 0
    ? Math.min(audio.duration, offsetSec)
    : offsetSec;
  if (audio.readyState >= 1) {
    try {
      audio.currentTime = clampedSec;
      pendingSeekOffsetSec = null;
    } catch {
      pendingSeekOffsetSec = clampedSec;
    }
  } else {
    pendingSeekOffsetSec = clampedSec;
  }
}

function handleAudioLoadedMetadata() {
  if (pendingSeekOffsetSec !== null && audioRef.value) {
    try {
      audioRef.value.currentTime = Number.isFinite(audioRef.value.duration) && audioRef.value.duration > 0
        ? Math.min(audioRef.value.duration, pendingSeekOffsetSec)
        : pendingSeekOffsetSec;
    } catch {
      // ignore if media element rejects pre-play seek
    }
    pendingSeekOffsetSec = null;
  }
}

function stopAudioPlayback() {
  stopProgressLoop();
  playAttempt++;
  playingUnit = '';
  playingSource = '';
  pendingSeekOffsetSec = null;
  if (audioRef.value) {
    audioRef.value.pause();
    audioRef.value.currentTime = 0;
    audioRef.value.removeAttribute('src');
  }
  revokeActiveBlobUrl();
}

function handleAudioEnded() {
  stopProgressLoop();
  if (props.isPlaying && playingUnit && playingUnit === props.unit?.id) {
    emit('segmentEnded', playingUnit);
  }
}

function handleAudioError() {
  stopProgressLoop();
  if (!props.isPlaying || !playingUnit || playingUnit !== props.unit?.id) return;
  const code = audioRef.value?.error?.code;
  audioError.value = `音频解码或播放失败（错误码 ${code ?? 'unknown'}），请重新生成本页试听。`;
  emit('togglePlay');
}

watch(
  () => editor.seekNonce,
  () => {
    const span = currentSpan.value;
    if (!span || !props.unit) return;
    if (editor.timeMs >= span.startMs && editor.timeMs <= span.endMs) {
      applySeekToAudio();
    }
  },
);

watch(
  [() => props.isPlaying, () => props.unit?.id, () => props.unit?.audioDataUrl, canPlay],
  ([playing, id, audioUrl, ready]) => {
    const audio = audioRef.value;
    if (!id || !audioUrl || !ready || !audio) {
      stopAudioPlayback();
      return;
    }
    if (id !== playingUnit || audioUrl !== playingSource) stopAudioPlayback();
    if (!playing) {
      stopProgressLoop();
      playAttempt++;
      audio.pause();
      return;
    }
    audioError.value = null;
    const attempt = ++playAttempt;
    try {
      if (playingSource !== audioUrl || audio.ended) {
        playingUnit = id;
        playingSource = audioUrl;
        audio.src = toPlayableAudioUrl(audioUrl);
        audio.load();
      }
      const span = currentSpan.value;
      if (span && editor.timeMs > span.startMs && editor.timeMs < span.endMs) {
        applySeekToAudio();
      }
      audio.muted = false;
      audio.volume = 1.0;
      audio.playbackRate = props.playbackRate;
      startProgressLoop();
      audio.play()?.catch(() => {
        if (attempt !== playAttempt || !props.isPlaying) return;
        stopProgressLoop();
        audioError.value = '音频未能播放，请检查本机输出或重新生成。';
        emit('togglePlay');
      });
    } catch {
      stopProgressLoop();
      audioError.value = '音频装载失败，请重新生成。';
      emit('togglePlay');
    }
  }
);
watch(() => props.playbackRate, rate => {
  if (audioRef.value) audioRef.value.playbackRate = rate;
});

onBeforeUnmount(() => {
  stopAudioPlayback();
  resizeObserver?.disconnect();
});
</script>

<template>
  <div class="preview-player" :class="{ 'sample-preview': mode === 'sample' }">
    <audio
      ref="audioRef"
      class="hidden-audio"
      preload="auto"
      @loadedmetadata="handleAudioLoadedMetadata"
      @timeupdate="syncAudioTime"
      @ended="handleAudioEnded"
      @error="handleAudioError"
    />

    <div class="stage-toolbar">
      <div class="stage-meta">
        <span v-if="mode === 'sample'" class="tc-chip tabular-nums">TC {{ formatTimecode(editor.timeMs) }}</span>
        <span v-if="slide" class="tabular-nums stage-page">第 {{ slide.page }} 页</span>
        <span class="stage-title">{{ slide?.title ?? '纯配音工作区' }}</span>
      </div>
      <div class="stage-controls">
        <div v-if="mode === 'sample'" class="eq-hud" :aria-label="isPlaying ? '正在监测输出声谱' : '声谱待机'">
          <span class="eq-text">{{ isPlaying ? `声谱 · ${playbackRate}x` : '声谱待机' }}</span>
          <div class="eq-bars" aria-hidden="true">
            <span
              v-for="(h, i) in eqBars"
              :key="i"
              class="eq-bar"
              :class="{ live: isPlaying }"
              :style="{ height: `${h}%` }"
            />
          </div>
        </div>
        <div v-if="mode === 'script'" class="quick-brush-group" role="group" aria-label="画笔工具">
          <button
            v-for="tool in brushTools"
            :key="tool.kind"
            type="button"
            class="btn-ghost brush-pill"
            :class="{ active: activeBrush === tool.kind }"
            :aria-pressed="activeBrush === tool.kind"
            :disabled="!slide"
            @click="toggleBrush(tool.kind)"
          >
            {{ activeBrush === tool.kind ? `画笔:${tool.label}` : `+ ${tool.label}` }}
          </button>
          <button
            v-if="activeBrush"
            type="button"
            class="btn-ghost brush-exit"
            @click="activeBrush = null"
          >
            完成绘制
          </button>
        </div>

        <button
          v-if="mode === 'script'"
          type="button"
          class="btn-secondary"
          :aria-expanded="showVisualTools"
          @click="showVisualTools = !showVisualTools"
        >
          {{ showVisualTools ? '收起微调' : `标注列表 (${pageAnnotations.length})` }}
        </button>
        <button
          type="button"
          class="btn-ghost"
          :disabled="subtitleMode === 'burned'"
          :aria-pressed="subtitleMode === 'burned' || showSubtitles"
          :title="subtitleMode === 'burned' ? '当前样片为硬烧录字幕，不可单独关闭' : '切换字幕轨道显示'"
          @click="emit('toggleSubtitles')"
        >
          {{ subtitleMode === 'burned' ? '硬字幕' : showSubtitles ? '字幕：开' : '字幕：关' }}
        </button>
      </div>
    </div>

    <div v-if="mode === 'script' && activeBrush" class="brush-hint-bar" role="status">
      画笔已开启：直接在下方 PPT 画面上<strong>按住鼠标拖拽框选</strong>（或单击放置），画错可直接点标注右上角 <strong>×</strong> 删除。
    </div>

    <!-- 16:9 contain stage: never crops slide content (UI.md) -->
    <div class="stage-frame">
      <div class="slide-canvas" role="img" :aria-label="slide ? `第 ${slide.page} 页画面：${slide.title}` : '纯配音预览区'">
        <div
          ref="canvasInnerRef"
          class="slide-inner"
          :class="{ 'brush-drawing': activeBrush !== null }"
          @pointerdown="onCanvasPointerDown"
          @pointermove="onCanvasPointerMove"
          @pointerup="onCanvasPointerUp"
          @pointerleave="onCanvasPointerUp"
        >
          <div class="slide-kicker">
            <span v-if="mode === 'sample' && slide?.sampleGenerated && unit?.audioDataUrl" class="status-pill ok">
              本页试听语音已就绪
            </span>
            <span v-else-if="mode === 'script' && slide?.hasStaticizedAnimation" class="status-pill">
              原动画已静态化
            </span>
          </div>
          <img
            v-if="slide?.imageDataUrl"
            ref="imageRef"
            :key="slide.imageDataUrl"
            @load="measureImage"
            @error="imageSize = null"
            :src="slide.imageDataUrl"
            :alt="`第 ${slide.page} 页：${slide.title}`"
            class="stage-slide-img"
            draggable="false"
          />
          <div v-else class="slide-fallback-text">
            <h2 class="slide-heading">{{ slide?.title ?? '纯配音模式（无幻灯片画面）' }}</h2>
            <p class="slide-body">{{ slide?.bodyText ?? unit?.narration ?? '' }}</p>
          </div>

          <!-- Normalized annotation boxes (0..1 coordinates, invariant to resize) -->
          <div
            v-for="ann in pageAnnotations"
            :key="ann.id"
            class="ann-overlay"
            :class="[`ann-${ann.kind || 'circle'}`, { 'ann-selected': mode === 'script' && editor.selectedAnnotationId === ann.id, 'ann-draggable': mode === 'script' && !activeBrush }]"
            :style="overlayStyle(ann)"
            @pointerdown="startAnnEdit(ann, 'move', $event)"
          >
            <span class="ann-badge">
              {{ ann.label }}
              <span v-if="!ann.coordinateSpace && imageFrame && (imageFrame.x > .5 || imageFrame.y > .5)" title="按成片实际原图坐标显示；旧标注可能曾受留白影响，请核对位置。">（旧版，核对位置）</span>
              <span class="ann-trigger-chip">{{ ann.triggerWord.trim() ? `「${ann.triggerWord}」` : '段首出现' }}</span>
              <span v-if="ann.triggerWord.trim() && triggerMatchCount(ann) !== 1" class="trigger-hint warn" title="编辑触发词或留空从段首出现">触发词无效</span>
              <button
                v-if="mode === 'script'"
                type="button"
                class="ann-remove-btn"
                title="删除此标注"
                aria-label="删除此标注"
                @pointerdown.stop
                @click.stop="emit('removeAnnotation', ann.id)"
              >
                ×
              </button>
            </span>
            <span
              v-if="mode === 'script' && !activeBrush"
              class="ann-resize-handle"
              title="拖拽缩放标注框"
              @pointerdown="startAnnEdit(ann, 'resize', $event)"
            />
          </div>

          <!-- Live drag preview -->
          <div
            v-if="draftBox && activeBrush"
            class="ann-overlay ann-draft"
            :class="`ann-${activeBrush}`"
            :style="overlayStyle(draftBox)"
          />
        </div>

        <div v-if="mode === 'script' && (showSubtitles || subtitleMode === 'burned') && unit" class="subtitle-bar" :title="unit.narration">
          {{ unit.narration }}
        </div>
      </div>
    </div>

    <div
      v-if="mode === 'sample' && (showSubtitles || subtitleMode === 'burned') && unit"
      ref="captionRef"
      class="subtitle-bar sample-caption"
      :class="{ 'is-long': isLongCaption }"
      :title="isKaraokeActive ? undefined : unit.narration"
    >
      <template v-if="isKaraokeActive">
        <span class="karaoke-spoken">{{ karaokeParts.spoken }}</span><span v-if="karaokeParts.current" ref="karaokeCursorRef" class="karaoke-current">{{ karaokeParts.current }}</span><span class="karaoke-remaining">{{ karaokeParts.remaining }}</span>
      </template>
      <template v-else>{{ unit.narration }}</template>
    </div>

    <!-- Keyboard-accessible coordinate editor for annotations (UI.md accessibility requirement) -->
    <div v-if="mode === 'script' && showVisualTools" class="visual-drawer" aria-label="画面标注坐标编辑">
      <div class="visual-head">
        <strong>标注触发与微调（画布上可直接拖拽移动/拉角缩放，右侧讲稿划词可一键绑定）</strong>
        <div class="visual-head-right">
          <button type="button" class="btn-ghost coord-toggle-btn" @click="showCoordInputs = !showCoordInputs">
            {{ showCoordInputs ? '隐藏坐标' : '坐标微调' }}
          </button>
          <label class="mode-switch">
            <span>字幕轨道：</span>
            <select
              :value="subtitleMode"
              class="mini-select"
              @change="emit('setSubtitleMode', ($event.target as HTMLSelectElement).value as 'soft_track' | 'burned')"
            >
              <option value="soft_track">可切换软字幕</option>
              <option value="burned">硬烧录字幕</option>
            </select>
          </label>
        </div>
      </div>
      <div v-if="pageAnnotations.length === 0" class="muted">
        当前页暂无标注。点击上方「+ 红圈 / + 下划线 / + 高亮框 / + 箭头」后直接在 PPT 画面拖拽即可。
      </div>
      <div
        v-for="ann in pageAnnotations"
        :key="ann.id"
        class="coord-row"
        :class="{ active: editor.selectedAnnotationId === ann.id }"
        @click="editor.selectedAnnotationId = ann.id"
      >
        <span class="coord-name">{{ ann.label }}</span>
        <label class="coord-field trigger-field">
          <span>触发词</span>
          <input
            type="text"
            :value="ann.triggerWord"
            placeholder="留空则从本段开始，或在右侧讲稿划词"
            class="mini-input trigger-input"
            @input="emit('updateAnnotation', ann.id, { triggerWord: ($event.target as HTMLInputElement).value })"
          />
        </label>
        <span v-if="!ann.triggerWord.trim()" class="trigger-hint muted">段首出现</span>
        <span v-else-if="triggerMatchCount(ann) === 1" class="trigger-hint ok">✓ 唯一命中（讲到该词时起笔）</span>
        <span v-else-if="triggerMatchCount(ann) > 1" class="trigger-hint warn">重复出现，建议加长词组</span>
        <span v-else class="trigger-hint warn">当前语段未找到该词</span>
        <template v-if="showCoordInputs">
          <label class="coord-field">
            <span>X</span>
            <input
              type="number"
              step="0.02"
              min="0"
              max="1"
              :value="ann.x"
              class="mini-input tabular-nums"
              @input="emit('updateAnnotation', ann.id, { x: Number(($event.target as HTMLInputElement).value) })"
            />
          </label>
          <label class="coord-field">
            <span>Y</span>
            <input
              type="number"
              step="0.02"
              min="0"
              max="1"
              :value="ann.y"
              class="mini-input tabular-nums"
              @input="emit('updateAnnotation', ann.id, { y: Number(($event.target as HTMLInputElement).value) })"
            />
          </label>
        </template>
        <button type="button" class="btn-ghost" @click.stop="emit('removeAnnotation', ann.id)">删除</button>
      </div>
    </div>

    <!-- Transport bar -->
    <div v-if="!hideTransport" class="transport-bar">
      <button
        type="button"
        class="play-circle"
        :disabled="!canPlay"
        :aria-label="isPlaying ? '暂停播放' : '开始播放'"
        :title="canPlay ? (isPlaying ? '暂停播放' : '开始播放') : '请先生成本页试听语音后再播放'"
        @click="canPlay && emit('togglePlay')"
      >
        {{ isPlaying ? '暂停' : '播放' }}
      </button>

      <div class="rate-group" role="group" aria-label="播放倍速（仅改变播放，不改变配音语速）">
        <button
          v-for="r in rates"
          :key="r"
          type="button"
          class="btn-ghost rate-btn tabular-nums"
          :class="{ active: playbackRate === r }"
          :aria-pressed="playbackRate === r"
          @click="emit('setRate', r)"
        >
          {{ r }}x
        </button>
      </div>

      <span v-if="mode === 'sample' && !canPlay" class="play-lock-hint" role="status">
        请先点击上方「生成第 {{ slide?.page ?? 1 }} 页试听」后再播放
      </span>
      <span v-else-if="mode === 'sample' && isPlaying" class="play-live-hint" role="status">
        正在播放本页试听语音...
      </span>
      <span v-if="audioError" class="play-error-hint" role="alert">
        {{ audioError }}
      </span>
    </div>
  </div>
</template>

<style scoped>
.hidden-audio {
  display: none;
}

.preview-player {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  min-height: 0;
  flex: 1;
}

.stage-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}

.stage-meta {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
}

.stage-page {
  font-size: 12px;
  padding: 2px 8px;
  border-radius: var(--radius-pill);
  background: var(--surface-active-cue);
  color: var(--accent-primary);
  font-weight: 600;
  flex-shrink: 0;
}

.stage-title {
  font-size: 14px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.stage-controls {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
  flex-shrink: 0;
}

.quick-brush-group {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  padding: 2px;
  border-radius: var(--radius-pill);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
}

.brush-pill {
  min-height: 28px;
  padding: 0 9px;
  font-size: 12px;
  border-radius: var(--radius-pill);
}

.brush-pill.active {
  background: var(--accent-primary);
  color: var(--accent-primary-ink);
  font-weight: 600;
}

.brush-exit {
  min-height: 28px;
  padding: 0 9px;
  font-size: 12px;
  color: var(--accent-primary);
  font-weight: 600;
}

.brush-hint-bar {
  padding: 6px 12px;
  border-radius: var(--radius-input);
  background: var(--surface-active-cue);
  border: 1px solid var(--accent-border);
  font-size: 12px;
  color: var(--text-primary);
}

.stage-frame {
  flex: 1;
  min-height: 260px;
  display: flex;
  align-items: center;
  justify-content: center;
  background: var(--surface-shell);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-stage);
  padding: var(--space-3);
  overflow: hidden;
}

.slide-canvas {
  position: relative;
  width: 100%;
  max-width: 820px;
  aspect-ratio: 16 / 9;
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
  border-radius: 8px;
  overflow: hidden;
  box-shadow: var(--shadow-card);
}

.slide-inner {
  position: relative;
  width: 100%;
  height: 100%;
  display: flex;
  flex-direction: column;
  justify-content: center;
}

.slide-inner.brush-drawing {
  cursor: crosshair;
  user-select: none;
  touch-action: none;
}

.slide-kicker {
  position: absolute;
  top: 10px;
  left: 12px;
  z-index: 3;
  pointer-events: none;
}

.slide-fallback-text {
  padding: var(--space-5);
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}

.slide-heading {
  margin: 0;
  font-size: clamp(16px, 1.8vw, 22px);
  line-height: 1.35;
}

.slide-body {
  margin: 0;
  font-size: 14px;
  color: var(--text-secondary);
}

.stage-slide-img {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: contain;
  background: #ffffff;
  pointer-events: none;
}

.ann-overlay {
  position: absolute;
  z-index: 2;
  border: 2px solid var(--status-ok);
  border-radius: 6px;
  background: var(--status-ok-bg);
  pointer-events: none;
}

.ann-overlay.ann-draggable {
  pointer-events: auto;
  cursor: move;
  touch-action: none;
}

.ann-overlay.ann-selected {
  box-shadow: 0 0 0 2px #ffffff, 0 0 0 4px var(--accent-primary);
  z-index: 3;
}

.ann-trigger-chip {
  padding: 0 5px;
  border-radius: 3px;
  background: rgba(56, 189, 248, 0.25);
  color: #e0f2fe;
  font-size: 10px;
}

.ann-resize-handle {
  position: absolute;
  right: -5px;
  bottom: -5px;
  width: 11px;
  height: 11px;
  border-radius: 3px;
  background: #ffffff;
  border: 2px solid var(--accent-primary);
  cursor: nwse-resize;
  pointer-events: auto;
}

.ann-draft {
  opacity: 0.7;
  border-style: dashed !important;
}

.ann-badge {
  position: absolute;
  top: -24px;
  left: 0;
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 11px;
  padding: 2px 7px;
  border-radius: 4px;
  background: rgba(24, 24, 27, 0.86);
  color: #ffffff;
  white-space: nowrap;
  pointer-events: auto;
}

.ann-remove-btn {
  border: none;
  background: transparent;
  color: #fca5a5;
  font-size: 14px;
  line-height: 1;
  padding: 0 2px;
  cursor: pointer;
}

.ann-remove-btn:hover {
  color: #ffffff;
}

/* Keep the script-mode caption as an overlay; sample mode reserves a separate band. */
.subtitle-bar {
  position: absolute;
  left: 5%;
  right: 5%;
  bottom: 10px;
  z-index: 4;
  padding: 6px 12px;
  border-radius: 6px;
  background: rgba(24, 24, 27, 0.8);
  color: #ffffff;
  text-align: center;
  font-size: 13px;
  line-height: 1.45;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  pointer-events: none;
}

.visual-drawer {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  font-size: 12px;
}

.visual-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  flex-wrap: wrap;
  gap: var(--space-2);
}

.visual-head-right {
  display: flex;
  align-items: center;
  gap: 8px;
}

.coord-toggle-btn {
  min-height: 26px;
  padding: 0 8px;
  font-size: 12px;
}

.coord-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding: 6px 8px;
  border-radius: 6px;
  border: 1px solid transparent;
}

.coord-row.active {
  background: var(--surface-active-cue);
  border-color: var(--accent-border);
}

.trigger-input {
  width: 220px;
}

.trigger-hint {
  font-size: 11px;
  font-weight: 600;
}

.trigger-hint.ok {
  color: var(--status-ok);
}

.trigger-hint.warn {
  color: var(--status-warn);
}

.coord-field {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.mini-input,
.mini-select {
  padding: 4px 8px;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
  width: 84px;
}

.mini-select {
  width: auto;
}

.muted {
  color: var(--text-secondary);
}

.transport-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: center;
  gap: var(--space-4);
}

.play-circle {
  width: 48px;
  height: 48px;
  border-radius: 50%;
  border: none;
  background: var(--accent-primary);
  color: var(--accent-primary-ink);
  font-weight: 600;
  font-size: 13px;
}

.play-circle:disabled {
  background: var(--surface-track);
  color: var(--text-muted);
  border: 1px solid var(--border-subtle);
  cursor: not-allowed;
}

.play-lock-hint {
  font-size: 12px;
  color: var(--text-secondary);
}

.play-live-hint {
  font-size: 12px;
  color: var(--status-ok);
  font-weight: 600;
}

.play-error-hint {
  font-size: 12px;
  color: var(--status-err);
  font-weight: 600;
}

.rate-group {
  display: inline-flex;
  gap: 4px;
  padding: 4px;
  border-radius: var(--radius-pill);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
}

.rate-btn {
  min-height: 28px;
  padding: 0 10px;
  font-size: 12px;
  border-radius: var(--radius-pill);
}

.rate-btn.active {
  background: var(--surface-active-cue);
  color: var(--accent-primary);
}

.ann-overlay.ann-circle {
  border: 2.5px solid #c96442;
  border-radius: 999px;
  background: rgba(201, 100, 66, 0.08);
}
.ann-overlay.ann-underline {
  border: none;
  border-bottom: 4px solid #c96442;
  background: transparent;
}
.ann-overlay.ann-highlight {
  border: 1.5px solid #d97706;
  background: rgba(251, 191, 36, 0.24);
  border-radius: 6px;
}
.ann-overlay.ann-arrow {
  border: 2px dashed #16794b;
  background: rgba(22, 121, 75, 0.08);
  border-radius: 8px;
}

.preview-player { flex: 1 1 0; min-height: 0; gap: 10px; }
.stage-toolbar, .stage-controls { gap: 10px; }
.stage-controls { min-width: 0; }
.quick-brush-group { gap: 5px; flex-wrap: wrap; }
.brush-pill, .brush-exit { min-height: 32px; }
.stage-frame { min-height: clamp(168px, 26vh, 320px); }
@media (max-height: 730px) {
  .stage-frame { padding: 8px; }
  .slide-canvas { max-width: min(820px, calc(37vh * 16 / 9)); }
}

.preview-player :is(button, input, select):focus-visible {
  outline: 2px solid var(--focus-ring, #4f5bd5);
  outline-offset: 2px;
}

.sample-preview {
  gap: 10px;
}

.tc-chip {
  font-size: 12px;
  font-weight: 700;
  padding: 2px 9px;
  border-radius: 6px;
  background: #e0f2fe;
  border: 1px solid #7dd3fc;
  color: #0369a1;
  flex-shrink: 0;
}

.eq-hud {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 3px 9px;
  border-radius: 8px;
  background: #f4f9ff;
  border: 1px solid #d4e7fa;
}

.eq-text {
  font-size: 11px;
  font-weight: 600;
  color: var(--text-secondary);
  white-space: nowrap;
}

.eq-bars {
  display: flex;
  align-items: flex-end;
  gap: 2px;
  height: 18px;
  width: 68px;
}

.eq-bar {
  flex: 1;
  border-radius: 2px 2px 0 0;
  background: linear-gradient(180deg, #06b6d4, #0284c7);
  opacity: 0.35;
  transition: height 80ms linear, opacity 150ms ease;
}

.eq-bar.live {
  opacity: 1;
}

.sample-preview .stage-frame {
  flex: 1 1 0;
  min-height: 150px;
  padding: 8px;
  container-type: size;
  background-color: #f1f7fe;
  background-image: radial-gradient(rgba(14, 116, 184, 0.16) 1px, transparent 1px);
  background-size: 18px 18px;
  border-color: #d4e3f4;
  box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.85);
}

.sample-preview .slide-canvas {
  width: min(100cqw, calc(100cqh * 16 / 9), 820px);
  max-width: 100%;
  max-height: 100%;
  aspect-ratio: 16 / 9;
  border: 1px solid #cce0f5;
  box-shadow: 0 8px 24px rgba(14, 74, 134, 0.1);
}

.sample-preview .stage-toolbar {
  padding: 0 2px;
}

.sample-preview .stage-title {
  font-size: 15px;
  line-height: 1.5;
}

.sample-preview .stage-controls > button[aria-pressed="true"] {
  color: var(--accent-primary);
  background: var(--surface-active-cue);
}

.sample-preview .sample-caption {
  position: relative;
  inset: auto;
  display: block;
  flex-shrink: 0;
  width: 100%;
  max-width: min(100%, 860px);
  margin: 0 auto;
  min-height: 46px;
  max-height: 240px;
  height: auto;
  overflow-y: auto;
  resize: vertical;
  pointer-events: auto;
  color: #0c4a6e;
  background: #f0f7ff;
  border: 1px solid #bae6fd;
  padding: 8px 14px;
  border-radius: 10px;
  text-align: left;
  font-size: 14px;
  line-height: 1.65;
  text-wrap: pretty;
  overflow-wrap: anywhere;
  font-weight: 500;
  -webkit-line-clamp: unset;
  -webkit-box-orient: initial;
}

.sample-preview .sample-caption.is-long {
  height: 76px;
}

.karaoke-spoken {
  color: #0284c7;
  font-weight: 600;
  background: linear-gradient(transparent 62%, rgba(56, 189, 248, 0.28) 62%);
  border-radius: 2px;
}

.karaoke-current {
  color: #0369a1;
  font-weight: 700;
  background: rgba(14, 165, 233, 0.24);
  border-radius: 3px;
  padding: 0 1px;
}

.karaoke-remaining {
  color: #5b7490;
}

.sample-preview .transport-bar {
  padding: 8px 12px;
  gap: 8px 14px;
  border: 1px solid rgba(14, 165, 233, 0.22);
  border-radius: var(--radius-stage);
  background: rgba(255, 255, 255, 0.94);
  box-shadow: 0 6px 18px rgba(14, 74, 134, 0.06);
}

.sample-preview .rate-group {
  gap: 2px;
  padding: 3px;
  border-radius: 10px;
}

.sample-preview .rate-btn {
  border-radius: 7px;
  min-height: 32px;
}

.sample-preview .rate-btn.active {
  background: var(--accent-primary);
  color: var(--accent-primary-ink);
}

.sample-preview .play-lock-hint,
.sample-preview .play-error-hint {
  flex-basis: 100%;
  text-align: center;
  line-height: 1.4;
}

@media (max-height: 730px) {
  .sample-preview { gap: 8px; }
  .sample-preview .play-circle { width: 44px; height: 44px; }
}

@media (prefers-reduced-motion: reduce) {
  .preview-player *, .preview-player *::before, .preview-player *::after {
    transition: none !important;
    animation: none !important;
  }
}
</style>
