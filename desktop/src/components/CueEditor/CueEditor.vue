<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { DemoSlideMeta } from '../../fixtures/demoCourse';
import { useEditorStore } from '../../stores/editor';
import { useImportSessionStore } from '../../stores/session';

const props = defineProps<{
  slide: DemoSlideMeta | null;
  mode: 'script' | 'sample';
  canSynthesizeVoice: boolean;
  synthesizing?: boolean;
}>();

const emit = defineEmits<{
  openSpeaker: [trigger: HTMLElement | null];
  redub: [id: string, speed: number, pause: number];
}>();

const editor = useEditorStore();
const session = useImportSessionStore();
const listScrollRef = ref<HTMLElement | null>(null);
const scrollTop = ref(0);
const isComposing = ref(false);
const showSourceNotes = ref(false);

// Simple windowing for long lessons (155+ units) while keeping selected unit always reachable
const rowEstimate = ref(128);
const VIEWPORT_ROWS = 14;

const activeUnitIndex = computed(() =>
  editor.units.findIndex((u) => u.id === editor.selectedUnitId)
);

const visibleRange = computed(() => {
  const total = editor.units.length;
  if (total <= 30) {
    return { start: 0, end: total };
  }
  const first = Math.floor(scrollTop.value / rowEstimate.value) - 3;
  const start = Math.min(total - VIEWPORT_ROWS - 6, Math.max(0, first));
  const end = Math.min(total, start + VIEWPORT_ROWS + 6);
  return { start, end };
});

const visibleUnits = computed(() =>
  editor.units.slice(visibleRange.value.start, visibleRange.value.end)
);

const topSpacerHeight = computed(() => visibleRange.value.start * rowEstimate.value);
const bottomSpacerHeight = computed(
  () => Math.max(0, editor.units.length - visibleRange.value.end) * rowEstimate.value
);

// Sample-mode segment tuning controls
const adjustSpeed = ref(1.0);
const adjustPauseMs = ref(500);
watch(() => editor.selectedUnit, unit => {
  editor.discardPendingRedub();
  adjustSpeed.value = unit?.speed ?? 1;
  adjustPauseMs.value = unit?.pause_after_ms ?? 500;
}, { immediate: true });
const comparisonAudio = ref<HTMLAudioElement | null>(null);
watch(() => editor.isPlaying, playing => { if (playing) comparisonAudio.value?.pause(); });
const comparisonSrc = computed(() => editor.pendingRedub?.activeTrack === 'A'
  ? editor.selectedUnit?.audioDataUrl : editor.pendingRedub?.audioDataUrl);

// Scroll only this list, never the page or its preview. A programmatic jump
// emits a scroll event too, but must not turn off following or remount the row.
let jumpTop: number | null = null;

function handleListScroll(e: Event) {
  const el = e.target as HTMLElement;
  const isJump = jumpTop !== null && Math.abs(el.scrollTop - jumpTop) < 1;
  jumpTop = null;
  if (isJump) return;
  scrollTop.value = el.scrollTop;
  editor.autoFollow = false;
}

async function revealSelected() {
  const list = listScrollRef.value;
  const index = activeUnitIndex.value;
  if (!list || index < 0 || editor.units[index]?.page !== editor.selectedPage) return;
  const editing = () => isComposing.value || list.querySelector('textarea:focus, input:focus');
  if (editing()) return;

  // Virtualization needs a coarse window before the active card exists.
  // Its true height depends on wrapping, pronunciation, and suggestions.
  if (index < visibleRange.value.start || index >= visibleRange.value.end) {
    scrollTop.value = index * rowEstimate.value;
    await nextTick();
  }
  if (list !== listScrollRef.value || index !== activeUnitIndex.value || editing()) return;
  const card = list.querySelector<HTMLElement>('.cue-card.active');
  if (!card) return;
  const delta = card.getBoundingClientRect().top - list.getBoundingClientRect().top - list.clientTop;
  list.scrollTop += delta;
  jumpTop = list.scrollTop;
}

// Explicit page navigation also works while automatic playback-follow is
// paused, even if the same thumbnail is clicked after scrolling away.
const pageRequest = ref(0);
editor.$onAction(({ name, after }) => {
  if (name === 'selectPage') after(() => { pageRequest.value++; });
});
let resize: ResizeObserver | undefined;
onMounted(() => {
  const list = listScrollRef.value;
  if (!list) return;
  const first = list.querySelector<HTMLElement>('.cue-card');
  if (first?.offsetHeight) {
    rowEstimate.value = first.offsetHeight + (parseFloat(getComputedStyle(list).rowGap) || 0);
  }
  void revealSelected();
  if (typeof ResizeObserver !== 'undefined') {
    resize = new ResizeObserver(() => {
      if (editor.autoFollow) void revealSelected();
    });
    resize.observe(list);
  }
});
onBeforeUnmount(() => resize?.disconnect());
watch([() => editor.selectedUnitId, pageRequest], ([, request], [, prior]) => {
  if (editor.autoFollow || request !== prior) void revealSelected();
}, { flush: 'post' });

function scrollBackToSelected() {
  editor.autoFollow = true;
  void revealSelected();
}

function selectFocusedUnit(id: string, e: FocusEvent) {
  const target = e.target;
  if (target instanceof HTMLElement && target.matches('textarea, input') && id !== editor.selectedUnitId) {
    editor.selectUnit(id);
  }
}

function onNarrationInput(unitId: string, event: Event) {
  if (isComposing.value) return;
  const val = (event.target as HTMLTextAreaElement).value;
  editor.updateUnitNarration(unitId, val);
}

function onCompositionEnd(unitId: string, event: CompositionEvent) {
  isComposing.value = false;
  const val = (event.target as HTMLTextAreaElement).value;
  editor.updateUnitNarration(unitId, val);
}

function onTtsInput(unitId: string, event: Event) {
  if (isComposing.value) return;
  const val = (event.target as HTMLInputElement).value;
  editor.updateUnitTtsInput(unitId, val);
}

function triggerSegmentRedub() {
  if (!editor.selectedUnit || !props.canSynthesizeVoice) return;
  emit('redub', editor.selectedUnit.id, adjustSpeed.value, adjustPauseMs.value);
}
</script>

<template>
  <aside class="cue-editor" :class="{ 'cue-editor--script': mode === 'script' }" aria-label="讲稿与语段编辑工作区">
    <!-- Read-only source notes for active page -->
    <div class="source-note-box">
      <div class="box-head">
        <button
          type="button"
          class="btn-ghost note-toggle-btn"
          @click="showSourceNotes = !showSourceNotes"
        >
          {{ showSourceNotes ? '收起原页备注' : '展开原页备注（只读）' }}
        </button>
        <span class="save-badge" :class="editor.saveState" role="status" :title="editor.lastBackendSyncError ?? ''">
          {{ editor.saveMessage }}
        </span>
      </div>
      <template v-if="showSourceNotes">
        <p v-if="slide?.sourceNotes" class="source-note-text">{{ slide.sourceNotes }}</p>
        <p v-else class="source-note-empty">
          第 {{ editor.selectedPage }} 页无可用的原始备注。
        </p>
      </template>
    </div>

    <!-- Conflict banner preserving local draft -->
    <div v-if="editor.conflictLocalDraft" class="conflict-box" role="alert">
      <strong>讲稿已有新版，本次修改未保存</strong>
      <p class="muted">修改仅保留在当前窗口，离开前请复制讲稿。</p>
      <button type="button" class="btn-secondary" @click="editor.resolveConflictKeepLocal()">
        继续查看当前稿
      </button>
    </div>

    <!-- Impact notice after edit -->
    <div v-if="editor.impactNotice" class="impact-banner" role="status">
      {{ editor.impactNotice }}
    </div>

    <!-- Toolbar: Jump back to active cue & undo -->
    <div class="cue-toolbar">
      <div v-if="mode === 'script'" class="editor-heading">
        <h2>讲稿</h2>
        <span class="tabular-nums">第 {{ editor.selectedPage }} 页</span>
      </div>
      <span class="tabular-nums cue-stats">
        共 {{ editor.units.length }} 句 · 待核 {{ editor.unreviewedCount }}
      </span>
      <div class="toolbar-actions">
        <button
          v-if="editor.unreviewedCount > 0 && session.demoMode"
          type="button"
          class="btn-secondary"
          @click="editor.markAllUnitsReviewed()"
        >
          全部标为已核
        </button>
        <button
          v-if="!editor.autoFollow"
          type="button"
          class="btn-secondary"
          @click="scrollBackToSelected"
        >
          回到当前句
        </button>
        <button
          type="button"
          class="btn-ghost"
          :disabled="editor.readOnly || editor.undoStack.length === 0"
          @click="editor.undoLastEdit()"
        >
          撤销
        </button>
      </div>
    </div>

    <!-- Virtualized Cue List -->
    <div
      ref="listScrollRef"
      class="cue-list-scroll"
      role="list"
      aria-label="课程讲稿语段列表"
      @scroll="handleListScroll"
    >
      <div :style="{ height: `${topSpacerHeight}px` }" aria-hidden="true" />
      <article
        v-for="unit in visibleUnits"
        :key="unit.id"
        role="listitem"
        class="cue-card"
        :class="{ active: unit.id === editor.selectedUnitId, locked: unit.locked }"
        @focusin="selectFocusedUnit(unit.id, $event)"
        @click="editor.selectUnit(unit.id)"
      >
        <div class="cue-head">
          <span class="tabular-nums cue-id">P{{ unit.page }} · {{ unit.id }}</span>
          <div class="cue-badges">
            <span class="tabular-nums dur-pill">{{ (unit.duration_ms / 1000).toFixed(1) }}s</span>
            <button
              type="button"
              class="mini-btn"
              :disabled="editor.readOnly"
              :aria-pressed="unit.locked"
              @click.stop="editor.toggleUnitLock(unit.id)"
            >
              {{ unit.locked ? '已锁定' : '锁定' }}
            </button>
            <button
              type="button"
              class="mini-btn"
              :class="{ ok: unit.reviewed }"
              :disabled="editor.readOnly"
              :aria-pressed="unit.reviewed"
              @click.stop="editor.markUnitReviewed(unit.id, !unit.reviewed)"
            >
              {{ unit.reviewed ? '已核对' : '标为已核' }}
            </button>
          </div>
        </div>

        <div v-if="!session.demoMode && unit.id === editor.selectedUnitId && unit.reference !== 'neutral'" class="impact-banner">
          <p>当前语段使用 {{ unit.reference }} 参考音色。仅有一份授权原声时，其他音色不能自动替换。</p>
          <button type="button" class="btn-secondary" :disabled="!session.canSynthesizeVoice || editor.readOnly || unit.locked"
            @click.stop="editor.useAuthorizedNeutralReference(unit.id)">用当前已授权录音（原声）并重新核对</button>
        </div>

        <textarea
          :value="unit.narration"
          rows="5"
          class="cue-textarea"
          :disabled="editor.readOnly || unit.locked"
          :aria-label="`第 ${unit.page} 页 ${unit.id} 讲稿正文`"
          @compositionstart="isComposing = true"
          @compositionend="onCompositionEnd(unit.id, $event)"
          @input="onNarrationInput(unit.id, $event)"
        />

        <!-- Separate pronunciation field (narration vs tts_input) -->
        <div class="tts-row">
          <label class="tts-label" :for="`tts-${unit.id}`">发音</label>
          <input
            :id="`tts-${unit.id}`"
            type="text"
            class="tts-input"
            :value="unit.tts_input ?? ''"
            :disabled="editor.readOnly || unit.locked"
            placeholder="留空则按正文朗读（例如：AI 写作 => A-I 写作）"
            @compositionstart="isComposing = true"
            @compositionend="isComposing = false; onTtsInput(unit.id, $event)"
            @input="onTtsInput(unit.id, $event)"
          />
        </div>

        <!-- AI diff suggestion (never overwrites user text automatically) -->
        <div v-if="unit.ai_suggestion" class="diff-box">
          <div class="diff-reason">AI 改稿建议：{{ unit.ai_suggestion.reason }}</div>
          <div class="diff-preview">{{ unit.ai_suggestion.narration }}</div>
          <div class="diff-actions">
            <button type="button" class="btn-secondary" :disabled="unit.locked || editor.readOnly" @click.stop="editor.acceptAiSuggestion(unit.id)">
              采纳建议
            </button>
            <button type="button" class="btn-ghost" @click.stop="editor.dismissAiSuggestion(unit.id)">
              忽略
            </button>
          </div>
        </div>
      </article>
      <div :style="{ height: `${bottomSpacerHeight}px` }" aria-hidden="true" />
    </div>

    <!-- Sample-mode local segment tuning & A/B compare (ZK-07) -->
    <div v-if="mode === 'sample' && editor.selectedUnit" class="sample-tune-box">
      <div class="box-head">
        <span class="box-title">调整本段（仅影响当前语段）</span>
        <span v-if="!canSynthesizeVoice" class="status-pill warn">需先授权讲师</span>
      </div>

      <div class="tune-grid">
        <label class="tune-field">
          <span>语气</span>
          <select disabled class="mini-select" aria-label="当前授权参考句的语气">
            <option value="neutral">平稳（单参考句）</option>
          </select>
        </label>
        <label class="tune-field">
          <span>语速</span>
          <input v-model.number="adjustSpeed" type="number" step="0.05" min="0.7" max="1.4" class="mini-select tabular-nums" />
        </label>
        <label class="tune-field">
          <span>停顿 ms</span>
          <input v-model.number="adjustPauseMs" type="number" step="100" min="0" max="5000" class="mini-select tabular-nums" />
        </label>
      </div>

      <div class="tune-actions">
        <button
          v-if="canSynthesizeVoice"
          type="button"
          class="btn-secondary"
          :disabled="editor.readOnly || editor.selectedUnit.locked || synthesizing"
          @click="triggerSegmentRedub"
        >
          局部重做本段
        </button>
        <button
          v-else
          type="button"
          class="btn-secondary"
          @click="emit('openSpeaker', $event.currentTarget as HTMLElement)"
        >
          先授权讲师声音
        </button>
      </div>

      <div v-if="editor.pendingRedub" class="ab-box">
        <div class="muted">{{ editor.pendingRedub.impactSummary }}</div>
        <span v-if="editor.pendingRedub.needsReview" class="muted">转写存在差异，请先试听核对。</span>
        <audio v-if="comparisonSrc" ref="comparisonAudio" :key="editor.pendingRedub.activeTrack" :src="comparisonSrc" controls
          style="width: 100%" aria-label="本段试听比较" @play="editor.isPlaying = false" />
        <div class="ab-actions">
          <button
            type="button"
            class="btn-ghost"
            :disabled="!editor.selectedUnit.audioDataUrl"
            @click="editor.pendingRedub.activeTrack = editor.pendingRedub.activeTrack === 'A' ? 'B' : 'A'"
          >
            切换 A/B 试听（当前：{{ editor.pendingRedub.activeTrack }} 版）
          </button>
          <button type="button" class="btn-primary" @click="editor.acceptPendingRedub()">
            沿用新版 B
          </button>
          <button type="button" class="btn-ghost" @click="editor.discardPendingRedub()">
            放弃
          </button>
        </div>
      </div>
    </div>
  </aside>
</template>

<style scoped>
.cue-editor {
  width: var(--rail-right-width);
  flex-shrink: 0;
  background: var(--surface-panel);
  border-left: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  padding: var(--space-4);
  min-height: 0;
}

.source-note-box {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
}

.box-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  margin-bottom: 6px;
}

.box-title {
  font-size: 12px;
  font-weight: 600;
  color: var(--text-secondary);
}

.save-badge {
  font-size: 11px;
  color: var(--status-ok);
}

.save-badge.conflict {
  color: var(--status-block);
}

.source-note-text,
.source-note-empty {
  margin: 0;
  font-size: 13px;
  line-height: 1.5;
}

.source-note-empty {
  color: var(--status-warn);
}

.conflict-box,
.impact-banner {
  padding: var(--space-2) var(--space-3);
  border-radius: var(--radius-input);
  font-size: 12px;
}

.conflict-box {
  border: 1px solid var(--status-block-border);
  background: var(--status-block-bg);
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.impact-banner {
  border: 1px solid var(--accent-border);
  background: var(--accent-soft);
  color: var(--accent-primary);
}

.cue-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  font-size: 12px;
  color: var(--text-secondary);
}

.toolbar-actions {
  display: flex;
  gap: 6px;
}

.cue-list-scroll > * {
  flex-shrink: 0;
}

.cue-list-scroll {
  overflow-anchor: none;
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding-right: 4px;
}

.cue-card {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}

.cue-card.active {
  background: var(--surface-active-cue);
  border-color: var(--accent-primary);
}

.cue-card.locked {
  opacity: 0.78;
}

.cue-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}

.cue-id {
  font-size: 12px;
  color: var(--accent-primary);
  font-weight: 600;
}

.cue-badges {
  display: flex;
  align-items: center;
  gap: 6px;
}

.dur-pill {
  font-size: 11px;
  color: var(--text-secondary);
}

.mini-btn {
  padding: 2px 8px;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--control-bg);
  color: var(--text-primary);
  font-size: 11px;
}

.mini-btn.ok {
  border-color: var(--status-ok-border);
  color: var(--status-ok);
}

.cue-textarea {
  width: 100%;
  padding: 8px 10px;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-shell);
  font-size: var(--text-script);
  line-height: 1.75;
  resize: vertical;
}

.tts-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.tts-label {
  font-size: 12px;
  color: var(--text-secondary);
  flex-shrink: 0;
}

.tts-input {
  flex: 1;
  padding: 4px 8px;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-shell);
  font-size: 12px;
}

.diff-box {
  padding: var(--space-2);
  border-radius: 6px;
  background: var(--status-ok-bg);
  border: 1px solid var(--status-ok-border);
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 12px;
}

.diff-reason {
  color: var(--status-ok);
  font-weight: 600;
}

.diff-actions {
  display: flex;
  gap: 6px;
}

.sample-tune-box {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}

.tune-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: var(--space-2);
}

.tune-field {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 11px;
  color: var(--text-secondary);
}

.mini-select {
  width: 100%;
  padding: 4px 6px;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-shell);
  font-size: 12px;
}

.ab-box {
  margin-top: 4px;
  padding: var(--space-2);
  border-radius: 6px;
  background: var(--surface-shell);
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 12px;
}

.ab-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.muted {
  color: var(--text-secondary);
  margin: 0;
}

@media (max-width: 760px) {
  .cue-editor {
    width: 100%;
    border-left: none;
    border-top: 1px solid var(--border-subtle);
  }
}
.note-toggle-btn {
  padding: 2px 8px;
  min-height: 26px;
  font-size: 12px;
  font-weight: 600;
}
.cue-textarea,
textarea {
  min-height: 112px;
  line-height: 1.65;
}

.cue-editor { padding: clamp(12px, 1.4vw, 20px); }
.toolbar-actions, .cue-badges, .diff-actions, .ab-actions { flex-wrap: wrap; gap: 8px; }
.mini-btn, .note-toggle-btn { min-height: 34px; }
.cue-card { border-radius: 12px; }
@media (max-width: 990px) {
  .cue-editor { width: 100%; flex: none; }
  .cue-list-scroll { height: min(56vh, 460px); }
}

@media (max-width: 1160px) {
  .cue-toolbar { flex-wrap: wrap; gap: 8px; }
  .cue-toolbar > :first-child { flex-basis: 100%; }
  .toolbar-actions { justify-content: flex-start; }
}

.cue-editor--script { gap: 10px; padding: clamp(12px, 1.4vw, 20px); }
.cue-editor--script .source-note-box { padding: 7px 10px; }
.cue-editor--script .box-head { margin-bottom: 0; }
.cue-editor--script .source-note-text { margin-top: 6px; max-height: min(12vh, 96px); overflow-y: auto; overflow-wrap: anywhere; }
.cue-editor--script .source-note-empty { margin-top: 6px; }
.cue-editor--script .cue-toolbar { flex-wrap: wrap; column-gap: 12px; row-gap: 4px; }
.editor-heading { display: flex; align-items: baseline; gap: 8px; min-width: 0; }
.editor-heading h2 { color: var(--text-primary); font-size: 16px; font-weight: 650; margin: 0; }
.editor-heading span { color: var(--text-secondary); font-size: 12px; white-space: nowrap; }
.cue-editor--script .cue-stats { margin-inline-start: auto; }
.cue-editor--script .toolbar-actions { flex-basis: 100%; justify-content: flex-end; }
.cue-editor--script .cue-list-scroll { padding: 1px 5px 1px 1px; }
.cue-editor--script .cue-card {
  padding: 12px;
  border-radius: 10px;
  border-inline-start: 3px solid var(--border-subtle);
  background: var(--surface-panel);
}
.cue-editor--script .cue-card.active {
  background: var(--surface-active-cue);
  border-color: var(--accent-border);
  border-inline-start-color: var(--accent-primary);
}
.cue-editor--script .cue-head { min-width: 0; }
.cue-editor--script .cue-id { overflow-wrap: anywhere; }
.cue-editor--script .cue-badges { justify-content: flex-end; flex: 0 1 auto; }
.cue-editor--script .cue-textarea,
.cue-editor--script .tts-input {
  min-width: 0;
  background: var(--surface-panel);
  color: var(--text-primary);
}
.cue-editor--script .cue-textarea { font-size: 15px; line-height: 1.6; display: block; }
.cue-editor--script .tts-input { min-height: 30px; }
.cue-editor--script :is(button, textarea, input):focus-visible {
  outline: 2px solid var(--accent-primary);
  outline-offset: 2px;
}
@media (max-height: 740px) {
  .cue-editor--script .cue-textarea { height: 112px; min-height: 88px; }
  .cue-editor--script .cue-card { padding: 8px 10px; }
}
@media (max-width: 1160px) {
  .cue-editor--script .cue-toolbar > :first-child { flex-basis: auto; }
}
</style>
