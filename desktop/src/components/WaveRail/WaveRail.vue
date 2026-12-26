<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import type { DemoUnitExtended } from '../../fixtures/demoCourse';
import type { TimelineSpan } from '../../stores/editor';

const props = withDefaults(
  defineProps<{
    units: DemoUnitExtended[];
    timeline: TimelineSpan[];
    totalDurationMs: number;
    timeMs: number;
    selectedUnitId: string;
    selectedPage?: number;
    defaultScope?: 'page' | 'course';
    isPlaying?: boolean;
    showTransport?: boolean;
    canPlay?: boolean;
    playbackRate?: 0.75 | 1 | 1.25 | 1.5;
    transportHint?: string | null;
    transportHintTone?: 'muted' | 'live' | 'error';
  }>(),
  {
    selectedPage: 1,
    defaultScope: 'course',
    isPlaying: false,
    showTransport: false,
    canPlay: false,
    playbackRate: 1,
    transportHint: null,
    transportHintTone: 'muted',
  },
);

const emit = defineEmits<{
  seek: [ms: number];
  togglePlay: [];
  setRate: [rate: 0.75 | 1 | 1.25 | 1.5];
}>();

const RATES: Array<0.75 | 1 | 1.25 | 1.5> = [0.75, 1, 1.25, 1.5];

const ZOOM_STEPS = [1, 2, 4, 8] as const;
const scope = ref<'page' | 'course'>(props.defaultScope);
const zoomIdx = ref(0);
const scrollWrapRef = ref<HTMLElement | null>(null);
const railRef = ref<HTMLElement | null>(null);
const dragging = ref(false);
let userScrollingUntil = 0;

watch(
  () => props.defaultScope,
  (val) => {
    scope.value = val;
    zoomIdx.value = 0;
  },
);

const zoom = computed(() => ZOOM_STEPS[zoomIdx.value] ?? 1);

function formatMs(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  const tenths = Math.floor((Math.max(0, ms) % 1000) / 100);
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}.${tenths}`;
}

function formatSec(sec: number): string {
  const total = Math.max(0, Math.floor(sec));
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
}

const activePage = computed(() => {
  const selectedSpan = props.timeline.find((s) => s.unitId === props.selectedUnitId);
  return selectedSpan?.page ?? props.selectedPage;
});

const scopedSpans = computed(() => {
  if (scope.value === 'page') {
    const pageSpans = props.timeline.filter((s) => s.page === activePage.value);
    if (pageSpans.length > 0) return pageSpans;
  }
  return props.timeline;
});

const viewStartMs = computed(() => scopedSpans.value[0]?.startMs ?? 0);
const viewEndMs = computed(() => scopedSpans.value.at(-1)?.endMs ?? props.totalDurationMs);
const viewDurationMs = computed(() => Math.max(0, viewEndMs.value - viewStartMs.value));

const unitById = computed(() => {
  const map = new Map<string, DemoUnitExtended>();
  for (const u of props.units) map.set(u.id, u);
  return map;
});

const barCount = computed(() => {
  const base = scope.value === 'page' ? 128 : 160;
  return Math.min(960, base * zoom.value);
});

const hasAnyRealPeaks = computed(() =>
  scopedSpans.value.some((sp) => (unitById.value.get(sp.unitId)?.peaks.length ?? 0) > 0),
);

interface WaveBar {
  x: number;
  halfH: number;
  ratio: number;
  hasAudio: boolean;
}

const renderedBars = computed<WaveBar[]>(() => {
  const dur = viewDurationMs.value;
  const count = barCount.value;
  if (dur <= 0 || count <= 0) return [];
  const start = viewStartMs.value;
  const spans = scopedSpans.value;
  const map = unitById.value;
  const bars: WaveBar[] = [];
  let spanIdx = 0;

  for (let i = 0; i < count; i += 1) {
    const ratio = i / count;
    const tMs = start + ratio * dur;
    while (spanIdx < spans.length - 1 && tMs >= spans[spanIdx]!.endMs) {
      spanIdx += 1;
    }
    const sp = spans[spanIdx];
    const u = sp ? map.get(sp.unitId) : undefined;
    if (!sp || !u || u.peaks.length === 0) {
      bars.push({ x: i * 8 + 1.5, halfH: 0, ratio, hasAudio: false });
      continue;
    }
    if (tMs >= sp.startMs + sp.durationMs) {
      // Pause gap after unit narration
      bars.push({ x: i * 8 + 1.5, halfH: 2, ratio, hasAudio: true });
      continue;
    }
    const uRatio = Math.max(0, Math.min(1, (tMs - sp.startMs) / Math.max(1, sp.durationMs)));
    const pIdx = Math.min(u.peaks.length - 1, Math.floor(uRatio * u.peaks.length));
    const amp = u.peaks[pIdx] ?? 0.2;
    bars.push({
      x: i * 8 + 1.5,
      halfH: Math.max(3, amp * 34),
      ratio,
      hasAudio: true,
    });
  }
  return bars;
});

const missingZones = computed(() => {
  const dur = viewDurationMs.value;
  if (dur <= 0) return [];
  const start = viewStartMs.value;
  const map = unitById.value;
  const zones: Array<{ key: string; leftPct: number; widthPct: number }> = [];
  let curStart: number | null = null;
  let curEnd = 0;
  let zoneIdx = 0;

  for (const sp of scopedSpans.value) {
    const hasPeaks = (map.get(sp.unitId)?.peaks.length ?? 0) > 0;
    if (!hasPeaks) {
      if (curStart === null) curStart = sp.startMs;
      curEnd = sp.endMs;
    } else if (curStart !== null) {
      zones.push({
        key: `miss-${zoneIdx++}`,
        leftPct: ((curStart - start) / dur) * 100,
        widthPct: ((curEnd - curStart) / dur) * 100,
      });
      curStart = null;
    }
  }
  if (curStart !== null) {
    zones.push({
      key: `miss-${zoneIdx++}`,
      leftPct: ((curStart - start) / dur) * 100,
      widthPct: ((curEnd - curStart) / dur) * 100,
    });
  }
  return zones;
});

const playheadPercent = computed(() => {
  const dur = viewDurationMs.value;
  if (dur <= 0) return 0;
  return Math.max(0, Math.min(100, ((props.timeMs - viewStartMs.value) / dur) * 100));
});

const rulerTicks = computed(() => {
  const dur = viewDurationMs.value;
  if (dur <= 0) return [];
  const n = (scope.value === 'page' ? 5 : 6) * zoom.value;
  const start = viewStartMs.value;
  return Array.from({ length: n + 1 }, (_, i) => ({
    i,
    pct: (i / n) * 100,
    label: formatSec((start + (dur * i) / n) / 1000),
    align: i === 0 ? 'start' : i === n ? 'end' : 'mid',
  }));
});

const bubbleAlignClass = computed(() => {
  if (playheadPercent.value < 6) return 'align-left';
  if (playheadPercent.value > 94) return 'align-right';
  return '';
});

const scopeHint = computed(() => {
  if (scope.value === 'page') {
    return hasAnyRealPeaks.value ? `第 ${activePage.value} 页音频波形` : `第 ${activePage.value} 页待合成`;
  }
  return hasAnyRealPeaks.value ? '全课时间轴（已含真实波形）' : '全课时间轴（示意位置）';
});

function setZoom(nextIdx: number) {
  zoomIdx.value = Math.max(0, Math.min(ZOOM_STEPS.length - 1, nextIdx));
  if (zoomIdx.value === 0 && scrollWrapRef.value) {
    scrollWrapRef.value.scrollLeft = 0;
  }
}

function onWheelZoom(e: WheelEvent) {
  if (!e.ctrlKey) return;
  e.preventDefault();
  setZoom(e.deltaY < 0 ? zoomIdx.value + 1 : zoomIdx.value - 1);
}

function onManualScroll() {
  if (props.isPlaying) {
    userScrollingUntil = Date.now() + 2500;
  }
}

watch(
  () => props.timeMs,
  () => {
    if (!props.isPlaying || zoom.value <= 1 || Date.now() < userScrollingUntil) return;
    const wrap = scrollWrapRef.value;
    const inner = railRef.value;
    if (!wrap || !inner || wrap.clientWidth <= 0) return;
    const x = (playheadPercent.value / 100) * inner.scrollWidth;
    if (x < wrap.scrollLeft + 44 || x > wrap.scrollLeft + wrap.clientWidth - 64) {
      wrap.scrollLeft = Math.max(0, x - wrap.clientWidth * 0.35);
    }
  },
);

function seekFromClientX(clientX: number) {
  const el = railRef.value;
  const dur = viewDurationMs.value;
  if (!el || dur <= 0) return;
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0) return;
  const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
  emit('seek', Math.round(viewStartMs.value + ratio * dur));
}

function onPointerDown(e: PointerEvent) {
  dragging.value = true;
  seekFromClientX(e.clientX);
}

function onPointerMove(e: PointerEvent) {
  if (!dragging.value) return;
  seekFromClientX(e.clientX);
}

function onPointerUp() {
  dragging.value = false;
}

function onSliderInput(e: Event) {
  emit('seek', Number((e.target as HTMLInputElement).value));
}
</script>

<template>
  <div class="wave-rail">
    <div class="wave-meta tabular-nums">
      <div class="wave-left-group">
        <template v-if="showTransport">
          <button
            type="button"
            class="wave-play-btn"
            :disabled="!canPlay"
            :aria-label="isPlaying ? '暂停播放' : '开始播放'"
            :title="canPlay ? (isPlaying ? '暂停播放' : '开始播放') : '请先生成本页试听语音后再播放'"
            @click="canPlay && emit('togglePlay')"
          >
            {{ isPlaying ? '暂停' : '播放' }}
          </button>
          <div class="wave-rate-group" role="group" aria-label="播放倍速（仅改变播放，不改变配音语速）">
            <button
              v-for="r in RATES"
              :key="r"
              type="button"
              class="wave-rate-btn tabular-nums"
              :class="{ active: playbackRate === r }"
              :aria-pressed="playbackRate === r"
              @click="emit('setRate', r)"
            >
              {{ r }}x
            </button>
          </div>
        </template>

        <div class="wave-clock">
          <strong class="clock-now">{{ formatMs(timeMs) }}</strong>
          <span class="clock-sep">/</span>
          <span>{{ formatMs(viewEndMs) }}</span>
          <span v-if="selectedUnitId" class="seg-chip">{{ selectedUnitId }}</span>
        </div>
      </div>

      <div class="wave-center-controls">
        <div class="scope-switch" role="group" aria-label="波形显示范围">
          <button
            type="button"
            class="scope-btn"
            :class="{ active: scope === 'page' }"
            :aria-pressed="scope === 'page'"
            @click="scope = 'page'"
          >
            当前页
          </button>
          <button
            type="button"
            class="scope-btn"
            :class="{ active: scope === 'course' }"
            :aria-pressed="scope === 'course'"
            @click="scope = 'course'"
          >
            整课
          </button>
        </div>
        <span class="wave-hint">{{ scopeHint }}</span>
      </div>

      <div class="zoom-controls" role="group" aria-label="波形缩放">
        <button type="button" class="zoom-btn" :disabled="zoomIdx === 0" title="缩小波形" @click="setZoom(zoomIdx - 1)">−</button>
        <span class="zoom-readout">{{ zoom }}x</span>
        <button type="button" class="zoom-btn" :disabled="zoomIdx >= ZOOM_STEPS.length - 1" title="放大波形" @click="setZoom(zoomIdx + 1)">+</button>
        <button type="button" class="zoom-fit" title="重置适配宽度" @click="setZoom(0)">适配</button>
      </div>
    </div>

    <div
      v-if="showTransport && transportHint"
      class="wave-transport-hint"
      :class="`tone-${transportHintTone}`"
      :role="transportHintTone === 'error' ? 'alert' : 'status'"
    >
      {{ transportHint }}
    </div>

    <div
      ref="scrollWrapRef"
      class="wave-scroll"
      @wheel="onWheelZoom"
      @scroll="onManualScroll"
    >
      <div
        ref="railRef"
        class="wave-inner"
        :style="{ width: `${zoom * 100}%` }"
        @pointerdown="onPointerDown"
        @pointermove="onPointerMove"
        @pointerup="onPointerUp"
        @pointerleave="onPointerUp"
      >
        <div class="wave-ruler tabular-nums" aria-hidden="true">
          <span
            v-for="tick in rulerTicks"
            :key="tick.i"
            class="ruler-tick"
            :class="`is-${tick.align}`"
            :style="{ left: `${tick.pct}%` }"
          >
            {{ tick.label }}
          </span>
        </div>

        <div class="wave-track">
          <div class="center-baseline" aria-hidden="true" />

          <!-- Light hatched zones for unsynthesized audio -->
          <div
            v-for="z in missingZones"
            :key="z.key"
            class="missing-zone"
            :style="{ left: `${z.leftPct}%`, width: `${z.widthPct}%` }"
            aria-hidden="true"
          >
            <span v-if="z.widthPct > 18" class="missing-label">待合成语音</span>
          </div>

          <svg class="wave-svg" :viewBox="`0 0 ${barCount * 8} 88`" preserveAspectRatio="none" aria-hidden="true">
            <defs>
              <linearGradient id="studioWavePlayed" x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stop-color="#06b6d4" />
                <stop offset="50%" stop-color="#0284c7" />
                <stop offset="100%" stop-color="#2563eb" />
              </linearGradient>
            </defs>
            <template v-for="(bar, i) in renderedBars" :key="i">
              <rect
                v-if="bar.hasAudio"
                :x="bar.x"
                :y="44 - bar.halfH"
                width="4.8"
                :height="bar.halfH * 2"
                rx="2.4"
                :fill="bar.ratio * 100 <= playheadPercent ? 'url(#studioWavePlayed)' : '#b4cce4'"
              />
            </template>
          </svg>

          <!-- Unit boundary ticks -->
          <span
            v-for="(span, idx) in scopedSpans"
            :key="span.unitId"
            class="unit-tick"
            :class="{ active: span.unitId === selectedUnitId, first: idx === 0 }"
            :style="{ left: `${viewDurationMs > 0 ? ((span.startMs - viewStartMs) / viewDurationMs) * 100 : 0}%` }"
          >
            <span v-if="scope === 'page' && scopedSpans.length <= 12" class="tick-label tabular-nums">{{ span.unitId }}</span>
          </span>

          <div v-if="viewDurationMs > 0" class="playhead" aria-hidden="true" :style="{ left: `${playheadPercent}%` }">
            <span class="playhead-bubble tabular-nums" :class="bubbleAlignClass">{{ formatMs(timeMs) }}</span>
          </div>
        </div>
      </div>
    </div>

    <!-- Accessible range input synced with waveform -->
    <input
      type="range"
      class="wave-slider"
      :min="viewStartMs"
      :max="viewEndMs"
      :value="Math.max(viewStartMs, Math.min(viewEndMs, timeMs))"
      :disabled="viewDurationMs <= 0"
      :aria-valuetext="formatMs(timeMs)"
      aria-label="播放时间轴定位"
      @input="onSliderInput"
    />
  </div>
</template>

<style scoped>
.wave-rail {
  flex-shrink: 0;
  padding: 10px 12px;
  background: rgba(255, 255, 255, 0.94);
  border: 1px solid rgba(14, 165, 233, 0.22);
  border-radius: var(--radius-stage);
  box-shadow: 0 6px 18px rgba(14, 74, 134, 0.06);
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.wave-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 6px 12px;
  font-size: 12px;
  color: var(--text-secondary);
}

.wave-left-group {
  display: inline-flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 10px;
}

.wave-play-btn {
  height: 34px;
  padding: 0 14px;
  border-radius: 999px;
  border: none;
  background: var(--accent-primary);
  color: var(--accent-primary-ink);
  font-size: 12px;
  font-weight: 700;
  flex-shrink: 0;
  font-family: var(--font-ui);
}

.wave-play-btn:disabled {
  background: var(--surface-track);
  color: var(--text-muted, var(--text-secondary));
  border: 1px solid var(--border-subtle);
  cursor: not-allowed;
}

.wave-rate-group {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  padding: 2px;
  border-radius: 9px;
  background: #f1f7fe;
  border: 1px solid #d4e3f4;
}

.wave-rate-btn {
  border: none;
  background: transparent;
  border-radius: 7px;
  height: 26px;
  padding: 0 8px;
  font-size: 12px;
  font-weight: 600;
  color: var(--text-secondary);
}

.wave-rate-btn.active {
  background: var(--accent-primary);
  color: var(--accent-primary-ink);
}

.wave-transport-hint {
  font-size: 12px;
  line-height: 1.35;
  padding: 1px 2px;
}

.wave-transport-hint.tone-muted {
  color: var(--text-secondary);
}

.wave-transport-hint.tone-live {
  color: var(--status-ok);
  font-weight: 600;
}

.wave-transport-hint.tone-error {
  color: var(--status-block);
  font-weight: 600;
}

.wave-clock {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.clock-now {
  font-size: 13px;
  color: var(--text-primary);
}

.clock-sep {
  color: #90a9c4;
}

.seg-chip {
  padding: 1px 7px;
  border-radius: 6px;
  background: #e0f2fe;
  border: 1px solid #7dd3fc;
  color: #0369a1;
  font-size: 11px;
  font-weight: 700;
}

.wave-center-controls {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.scope-switch {
  display: inline-flex;
  padding: 2px;
  border-radius: 8px;
  background: #f1f7fe;
  border: 1px solid #d4e3f4;
}

.scope-btn {
  border: 1px solid transparent;
  background: transparent;
  border-radius: 6px;
  padding: 2px 9px;
  font-size: 12px;
  font-weight: 600;
  color: var(--text-secondary);
}

.scope-btn.active {
  background: #ffffff;
  border-color: #bae6fd;
  color: #0284c7;
  box-shadow: 0 1px 3px rgba(14, 74, 134, 0.08);
}

.wave-hint {
  font-family: var(--font-ui);
  font-size: 12px;
}

.zoom-controls {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  padding: 2px;
  border-radius: 8px;
  background: #f1f7fe;
  border: 1px solid #d4e3f4;
}

.zoom-btn,
.zoom-fit {
  border: none;
  background: transparent;
  border-radius: 6px;
  height: 24px;
  color: var(--text-primary);
  font-size: 12px;
  font-weight: 600;
}

.zoom-btn {
  width: 24px;
}

.zoom-fit {
  padding: 0 7px;
  color: var(--text-secondary);
}

.zoom-btn:hover:not(:disabled),
.zoom-fit:hover:not(:disabled) {
  background: #ffffff;
  color: #0284c7;
}

.zoom-readout {
  min-width: 30px;
  text-align: center;
  font-weight: 700;
  color: var(--text-primary);
}

.wave-scroll {
  overflow-x: auto;
  overflow-y: hidden;
  border-radius: 10px;
  border: 1px solid #c6dff7;
  background-color: #f4f9ff;
  background-image:
    linear-gradient(to right, rgba(14, 165, 233, 0.07) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(14, 165, 233, 0.07) 1px, transparent 1px);
  background-size: 28px 28px;
}

.wave-inner {
  min-width: 100%;
  cursor: pointer;
  user-select: none;
}

.wave-ruler {
  position: relative;
  height: 20px;
  border-bottom: 1px solid #d4e7fa;
  background: #eaf3fe;
  font-size: 11px;
  color: var(--text-secondary);
}

.ruler-tick {
  position: absolute;
  top: 2px;
  white-space: nowrap;
}

.ruler-tick.is-start { transform: translateX(4px); }
.ruler-tick.is-mid { transform: translateX(-50%); }
.ruler-tick.is-end { transform: translateX(calc(-100% - 4px)); }

.wave-track {
  position: relative;
  height: 64px;
  overflow: hidden;
}

.center-baseline {
  position: absolute;
  left: 0;
  right: 0;
  top: 50%;
  height: 1px;
  background: rgba(147, 197, 253, 0.72);
  pointer-events: none;
}

.missing-zone {
  position: absolute;
  top: 0;
  bottom: 0;
  background-image: repeating-linear-gradient(
    -45deg,
    #eef5fc,
    #eef5fc 7px,
    #e1ecf8 7px,
    #e1ecf8 14px
  );
  display: flex;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}

.missing-label {
  padding: 2px 8px;
  border-radius: 999px;
  background: rgba(255, 255, 255, 0.92);
  border: 1px solid #c6dff7;
  font-size: 11px;
  color: var(--text-secondary);
  white-space: nowrap;
}

.wave-svg {
  position: relative;
  width: 100%;
  height: 100%;
  display: block;
}

.unit-tick {
  position: absolute;
  top: 0;
  bottom: 0;
  border-left: 1px dashed rgba(2, 132, 199, 0.35);
  pointer-events: none;
}

.unit-tick.first {
  border-left-color: transparent;
}

.unit-tick.active {
  border-left: 2px solid var(--status-ok);
}

.tick-label {
  position: absolute;
  bottom: 4px;
  left: 4px;
  padding: 1px 5px;
  border-radius: 4px;
  background: rgba(255, 255, 255, 0.9);
  border: 1px solid #cce0f5;
  color: #476382;
  font-size: 11px;
  font-weight: 600;
  white-space: nowrap;
}

.unit-tick.active .tick-label {
  background: #e0f2fe;
  border-color: #38bdf8;
  color: #0369a1;
}

.playhead {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 2px;
  background: #0284c7;
  box-shadow: 0 0 8px rgba(14, 165, 233, 0.55);
  pointer-events: none;
  z-index: 3;
}

.playhead-bubble {
  position: absolute;
  top: 4px;
  left: 50%;
  transform: translateX(-50%);
  padding: 1px 6px;
  border-radius: 4px;
  background: #0284c7;
  color: #ffffff;
  font-size: 11px;
  font-weight: 700;
  white-space: nowrap;
  box-shadow: 0 2px 6px rgba(2, 132, 199, 0.35);
}

.playhead-bubble.align-left {
  transform: translateX(0);
}

.playhead-bubble.align-right {
  transform: translateX(-100%);
}

.wave-slider {
  width: 100%;
  margin: 0;
  height: 14px;
  accent-color: #0284c7;
}

.wave-slider:focus-visible {
  outline: 2px solid var(--focus-ring, #0ea5e9);
  outline-offset: 2px;
}

@media (max-width: 720px) {
  .wave-hint { display: none; }
}
</style>
