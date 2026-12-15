<script setup lang="ts">
import { computed, ref } from 'vue';
import type { DemoUnitExtended } from '../../fixtures/demoCourse';
import type { TimelineSpan } from '../../stores/editor';

const props = defineProps<{
  units: DemoUnitExtended[];
  timeline: TimelineSpan[];
  totalDurationMs: number;
  timeMs: number;
  selectedUnitId: string;
}>();

const emit = defineEmits<{
  seek: [ms: number];
}>();

const railRef = ref<HTMLElement | null>(null);
const dragging = ref(false);

function formatMs(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(totalSec / 60);
  const s = totalSec % 60;
  const tenths = Math.floor((ms % 1000) / 100);
  return `${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}.${tenths}`;
}

/** Downsample all unit peaks to 96 bars for clean rendering regardless of lesson length. */
const downsampledBars = computed(() => {
  const all = props.units.flatMap((u) => u.peaks);
  if (all.length === 0) return [];
  const target = 96;
  const step = Math.max(1, all.length / target);
  const bars: number[] = [];
  for (let i = 0; i < target; i += 1) {
    const idx = Math.min(all.length - 1, Math.floor(i * step));
    bars.push(all[idx] ?? 0.3);
  }
  return bars;
});

const playheadPercent = computed(() => {
  if (props.totalDurationMs <= 0) return 0;
  return Math.max(0, Math.min(100, (props.timeMs / props.totalDurationMs) * 100));
});

function seekFromClientX(clientX: number) {
  const el = railRef.value;
  if (!el || props.totalDurationMs <= 0) return;
  const rect = el.getBoundingClientRect();
  if (rect.width <= 0) return;
  const ratio = Math.max(0, Math.min(1, (clientX - rect.left) / rect.width));
  emit('seek', Math.round(ratio * props.totalDurationMs));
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
  const val = Number((e.target as HTMLInputElement).value);
  emit('seek', val);
}
</script>

<template>
  <div class="wave-rail">
    <div class="wave-meta tabular-nums">
      <span>{{ formatMs(timeMs) }}</span>
      <span class="wave-hint">点击或拖动波形定位（非编辑态支持 ← / → 键微调）</span>
      <span>{{ formatMs(totalDurationMs) }}</span>
    </div>

    <div
      ref="railRef"
      class="wave-track"
      @pointerdown="onPointerDown"
      @pointermove="onPointerMove"
      @pointerup="onPointerUp"
      @pointerleave="onPointerUp"
    >
      <svg class="wave-svg" viewBox="0 0 960 64" preserveAspectRatio="none" aria-hidden="true">
        <rect
          v-for="(peak, i) in downsampledBars"
          :key="i"
          :x="i * 10 + 2"
          :y="32 - peak * 26"
          width="6"
          :height="Math.max(4, peak * 52)"
          rx="2"
          :fill="(i / downsampledBars.length) * 100 <= playheadPercent ? 'var(--wave-played)' : 'var(--wave-unplayed)'"
        />
      </svg>

      <!-- Unit boundary ticks -->
      <span
        v-for="span in timeline"
        :key="span.unitId"
        class="unit-tick"
        :class="{ active: span.unitId === selectedUnitId }"
        :style="{ left: `${totalDurationMs > 0 ? (span.startMs / totalDurationMs) * 100 : 0}%` }"
      />

      <div class="playhead" :style="{ left: `${playheadPercent}%` }" />
    </div>

    <!-- Accessible range input synced with waveform -->
    <input
      type="range"
      class="wave-slider"
      :min="0"
      :max="totalDurationMs"
      :value="timeMs"
      aria-label="播放时间轴定位"
      @input="onSliderInput"
    />
  </div>
</template>

<style scoped>
.wave-rail {
  padding: var(--space-3) var(--space-4);
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-stage);
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}

.wave-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  font-size: var(--text-ruler);
  color: var(--text-secondary);
}

.wave-hint {
  font-family: var(--font-ui);
}

.wave-track {
  position: relative;
  height: 56px;
  border-radius: 8px;
  background: var(--surface-track);
  cursor: pointer;
  overflow: hidden;
  user-select: none;
}

.wave-svg {
  width: 100%;
  height: 100%;
  display: block;
}

.unit-tick {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 1px;
  background: var(--wave-tick);
  pointer-events: none;
}

.unit-tick.active {
  background: var(--status-ok);
  width: 2px;
}

.playhead {
  position: absolute;
  top: 0;
  bottom: 0;
  width: 2px;
  background: var(--focus-ring);
  pointer-events: none;
}

.wave-slider {
  width: 100%;
  accent-color: var(--accent-primary);
}
</style>
