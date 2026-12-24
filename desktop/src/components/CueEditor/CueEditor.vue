<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import type { DemoSlideMeta, DemoUnitExtended } from '../../fixtures/demoCourse';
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
const hideReviewed = ref(false);

// Simple windowing for long lessons (155+ units) while keeping selected unit always reachable
const rowEstimate = ref(64);
const VIEWPORT_ROWS = 14;

const displayUnits = computed(() => {
  if (!hideReviewed.value) return editor.units;
  return editor.units.filter((u) => !u.reviewed || u.id === editor.selectedUnitId);
});

const activeUnitIndex = computed(() =>
  displayUnits.value.findIndex((u) => u.id === editor.selectedUnitId)
);

const visibleRange = computed(() => {
  const total = displayUnits.value.length;
  if (total <= 20) {
    return { start: 0, end: total };
  }
  const first = Math.floor(scrollTop.value / rowEstimate.value) - 3;
  const start = Math.min(total - VIEWPORT_ROWS - 6, Math.max(0, first));
  const end = Math.min(total, start + VIEWPORT_ROWS + 6);
  return { start, end };
});

const visibleItems = computed(() => {
  const list = displayUnits.value;
  const { start, end } = visibleRange.value;
  const items: Array<{ unit: DemoUnitExtended; index: number; isFirstOfPage: boolean }> = [];
  for (let idx = start; idx < end; idx += 1) {
    const unit = list[idx]!;
    const prev = idx > 0 ? list[idx - 1] : null;
    items.push({
      unit,
      index: idx,
      isFirstOfPage: !prev || prev.page !== unit.page,
    });
  }
  return items;
});

const pageTotals = computed(() => {
  const totals: Record<number, number> = {};
  for (const u of editor.units) {
    totals[u.page] = (totals[u.page] ?? 0) + 1;
  }
  return totals;
});

function pageProgressLabel(page: number): { text: string; done: boolean } {
  const total = pageTotals.value[page] ?? 0;
  const reviewed = editor.reviewedCountByPage[page] ?? 0;
  if (total > 0 && reviewed >= total) {
    return { text: `✓ 本页已核完 (${total})`, done: true };
  }
  return { text: `已核 ${reviewed}/${total}`, done: false };
}

function hasOtherUnreviewed(unitId: string): boolean {
  return editor.units.some((u) => u.id !== unitId && !u.reviewed);
}

const topSpacerHeight = computed(() => visibleRange.value.start * rowEstimate.value);
const bottomSpacerHeight = computed(
  () => Math.max(0, displayUnits.value.length - visibleRange.value.end) * rowEstimate.value
);

// Sample-mode segment tuning controls
const adjustSpeed = ref(1.0);
const adjustPauseMs = ref(500);
watch(() => editor.selectedUnit, (unit) => {
  editor.discardPendingRedub();
  adjustSpeed.value = unit?.speed ?? 1;
  adjustPauseMs.value = unit?.pause_after_ms ?? 500;
}, { immediate: true });
const comparisonAudio = ref<HTMLAudioElement | null>(null);
watch(() => editor.isPlaying, (playing) => { if (playing) comparisonAudio.value?.pause(); });
const comparisonSrc = computed(() => editor.pendingRedub?.activeTrack === 'A'
  ? editor.selectedUnit?.audioDataUrl : editor.pendingRedub?.audioDataUrl);

function autoResizeTextarea(el: HTMLTextAreaElement | null) {
  if (!el) return;
  el.style.height = 'auto';
  const measured = el.scrollHeight;
  if (measured > 0) {
    const maxHeight = Math.min(320, Math.max(180, Math.round((window.innerHeight || 800) * 0.38)));
    el.style.height = `${Math.min(Math.max(measured + 2, 88), maxHeight)}px`;
  }
}

function syncActiveTextareaHeight() {
  const list = listScrollRef.value;
  if (!list) return;
  const ta = list.querySelector<HTMLTextAreaElement>('.cue-card.active .cue-textarea');
  autoResizeTextarea(ta);
}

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
  if (!list || index < 0 || displayUnits.value[index]?.page !== editor.selectedPage) return;
  const editing = () => isComposing.value || list.querySelector('textarea:focus, input:focus');
  if (editing()) return;

  // Virtualization needs a coarse window before the active card exists.
  if (index < visibleRange.value.start || index >= visibleRange.value.end) {
    scrollTop.value = Math.max(0, (index - 2) * rowEstimate.value);
    await nextTick();
  }
  if (list !== listScrollRef.value || index !== activeUnitIndex.value || editing()) return;
  const card = list.querySelector<HTMLElement>('.cue-card.active');
  if (!card) return;
  syncActiveTextareaHeight();
  const delta = card.getBoundingClientRect().top - list.getBoundingClientRect().top - list.clientTop;
  // In real layout (clientHeight > 0), keep a compact top breathing room so the
  // just-reviewed collapsed strip stays visible above the active card.
  const topAnchorOffset = list.clientHeight > 0 ? Math.min(58, Math.round(list.clientHeight * 0.14)) : 0;
  list.scrollTop = Math.max(0, list.scrollTop + delta - topAnchorOffset);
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
  const collapsed = list.querySelector<HTMLElement>('.cue-card.collapsed');
  if (collapsed?.offsetHeight) {
    rowEstimate.value = collapsed.offsetHeight + (parseFloat(getComputedStyle(list).rowGap) || 0);
  }
  void revealSelected();
  if (typeof ResizeObserver !== 'undefined') {
    resize = new ResizeObserver(() => {
      syncActiveTextareaHeight();
      if (editor.autoFollow) void revealSelected();
    });
    resize.observe(list);
  }
});
onBeforeUnmount(() => resize?.disconnect());
watch([() => editor.selectedUnitId, pageRequest], ([, request], [, prior]) => {
  syncActiveTextareaHeight();
  if (editor.autoFollow || request !== prior) void revealSelected();
}, { flush: 'post' });

function scrollBackToSelected() {
  editor.autoFollow = true;
  void revealSelected();
}

function selectAndRevealUnit(id: string) {
  editor.autoFollow = true;
  editor.selectUnit(id);
}

function selectAdjacentUnit(delta: -1 | 1) {
  const list = displayUnits.value;
  const idx = activeUnitIndex.value;
  if (idx < 0) return;
  const next = list[idx + delta];
  if (!next) return;
  if (document.activeElement instanceof HTMLElement && listScrollRef.value?.contains(document.activeElement)) {
    document.activeElement.blur();
  }
  selectAndRevealUnit(next.id);
}

function selectFocusedUnit(id: string, e: FocusEvent) {
  const target = e.target;
  if (target instanceof HTMLElement && target.matches('textarea, input') && id !== editor.selectedUnitId) {
    editor.selectUnit(id);
  }
}

function handleReviewButton(unit: DemoUnitExtended) {
  if (editor.readOnly) return;
  if (unit.reviewed) {
    editor.markUnitReviewed(unit.id, false);
    return;
  }
  // Blur active input inside the current card so revealSelected can scroll to the next expanded card.
  if (document.activeElement instanceof HTMLElement && listScrollRef.value?.contains(document.activeElement)) {
    document.activeElement.blur();
  }
  editor.reviewAndAdvance(unit.id);
}

function onActiveCardKeydown(unit: DemoUnitExtended, e: KeyboardEvent) {
  if (isComposing.value || e.isComposing || e.keyCode === 229) return;
  if ((e.ctrlKey || e.metaKey) && e.key === 'Enter' && !editor.readOnly) {
    e.preventDefault();
    handleReviewButton(unit);
    return;
  }
  if (e.altKey && e.key === 'ArrowUp') {
    e.preventDefault();
    selectAdjacentUnit(-1);
    return;
  }
  if (e.altKey && e.key === 'ArrowDown') {
    e.preventDefault();
    selectAdjacentUnit(1);
  }
}

function onCollapsedCardKeydown(unit: DemoUnitExtended, e: KeyboardEvent) {
  if (e.key === 'Enter' || e.key === ' ') {
    e.preventDefault();
    selectAndRevealUnit(unit.id);
  }
}

function onNarrationInput(unitId: string, event: Event) {
  if (isComposing.value) return;
  const el = event.target as HTMLTextAreaElement;
  editor.updateUnitNarration(unitId, el.value);
  autoResizeTextarea(el);
}

function onCompositionEnd(unitId: string, event: CompositionEvent) {
  isComposing.value = false;
  const el = event.target as HTMLTextAreaElement;
  editor.updateUnitNarration(unitId, el.value);
  autoResizeTextarea(el);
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

    <!-- Toolbar: Jump back to active cue, filter reviewed & undo -->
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
          v-if="mode === 'script' && editor.units.length > editor.unreviewedCount"
          type="button"
          class="btn-ghost filter-btn"
          :aria-pressed="hideReviewed"
          @click="hideReviewed = !hideReviewed"
        >
          {{ hideReviewed ? '显示全部' : '隐藏已核' }}
        </button>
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

    <!-- Virtualized Focus Accordion Cue List -->
    <div
      ref="listScrollRef"
      class="cue-list-scroll"
      role="list"
      aria-label="课程讲稿语段列表"
      @scroll="handleListScroll"
    >
      <div :style="{ height: `${topSpacerHeight}px` }" aria-hidden="true" />
      <template v-for="item in visibleItems" :key="item.unit.id">
        <div
          v-if="item.isFirstOfPage"
          class="cue-page-divider"
          :class="{ active: item.unit.page === editor.selectedPage, done: pageProgressLabel(item.unit.page).done }"
        >
          <span class="page-divider-title tabular-nums">第 {{ item.unit.page }} 页</span>
          <span class="page-divider-progress tabular-nums">{{ pageProgressLabel(item.unit.page).text }}</span>
        </div>

        <article
          role="listitem"
          class="cue-card"
          :class="{
            active: item.unit.id === editor.selectedUnitId,
            collapsed: item.unit.id !== editor.selectedUnitId,
            reviewed: item.unit.reviewed,
            pending: !item.unit.reviewed,
            locked: item.unit.locked,
          }"
          :tabindex="item.unit.id === editor.selectedUnitId ? undefined : 0"
          :aria-expanded="item.unit.id === editor.selectedUnitId"
          @focusin="selectFocusedUnit(item.unit.id, $event)"
          @click="item.unit.id !== editor.selectedUnitId ? selectAndRevealUnit(item.unit.id) : undefined"
          @keydown="item.unit.id === editor.selectedUnitId
            ? onActiveCardKeydown(item.unit, $event)
            : onCollapsedCardKeydown(item.unit, $event)"
        >
          <!-- Collapsed summary strip (reviewed above / pending below) -->
          <template v-if="item.unit.id !== editor.selectedUnitId">
            <div class="cue-collapsed-head">
              <span
                class="cue-state-dot"
                :class="item.unit.reviewed ? 'is-reviewed' : 'is-pending'"
                :title="item.unit.reviewed ? '已核对' : '待核对'"
                aria-hidden="true"
              >
                {{ item.unit.reviewed ? '✓' : '' }}
              </span>
              <span class="tabular-nums cue-id">P{{ item.unit.page }} · {{ item.unit.id }}</span>
              <div class="cue-collapsed-meta">
                <span v-if="item.unit.locked" class="micro-tag">已锁</span>
                <span v-if="item.unit.ai_suggestion" class="micro-tag ai">AI建议</span>
                <span v-if="item.unit.tts_input" class="micro-tag">发音</span>
                <span class="tabular-nums dur-pill">{{ (item.unit.duration_ms / 1000).toFixed(1) }}s</span>
              </div>
            </div>
            <p class="cue-preview" :class="item.unit.reviewed ? 'is-reviewed' : 'is-pending'">
              {{ item.unit.narration || '（空讲稿）' }}
            </p>
          </template>

          <!-- Expanded active card -->
          <template v-else>
            <div class="cue-head">
              <span class="tabular-nums cue-id">P{{ item.unit.page }} · {{ item.unit.id }}</span>
              <div class="cue-badges">
                <span class="tabular-nums dur-pill">{{ (item.unit.duration_ms / 1000).toFixed(1) }}s</span>
                <button
                  type="button"
                  class="mini-btn"
                  :disabled="editor.readOnly"
                  :aria-pressed="item.unit.locked"
                  @click.stop="editor.toggleUnitLock(item.unit.id)"
                >
                  {{ item.unit.locked ? '已锁定' : '锁定' }}
                </button>
                <button
                  type="button"
                  class="mini-btn review-btn"
                  :class="{ ok: item.unit.reviewed, primary: !item.unit.reviewed }"
                  :disabled="editor.readOnly"
                  :aria-pressed="item.unit.reviewed"
                  @click.stop="handleReviewButton(item.unit)"
                >
                  {{
                    item.unit.reviewed
                      ? '✓ 已核对'
                      : hasOtherUnreviewed(item.unit.id)
                        ? '已核 · 下一句'
                        : '标为已核'
                  }}
                </button>
              </div>
            </div>

            <div
              v-if="!session.demoMode && item.unit.reference !== 'neutral'"
              class="impact-banner"
            >
              <p>当前语段使用 {{ item.unit.reference }} 参考音色。仅有一份授权原声时，其他音色不能自动替换。</p>
              <button
                type="button"
                class="btn-secondary"
                :disabled="!session.canSynthesizeVoice || editor.readOnly || item.unit.locked"
                @click.stop="editor.useAuthorizedNeutralReference(item.unit.id)"
              >
                用当前已授权录音（原声）并重新核对
              </button>
            </div>

            <textarea
              :value="item.unit.narration"
              rows="4"
              class="cue-textarea"
              :disabled="editor.readOnly || item.unit.locked"
              :aria-label="`第 ${item.unit.page} 页 ${item.unit.id} 讲稿正文`"
              @compositionstart="isComposing = true"
              @compositionend="onCompositionEnd(item.unit.id, $event)"
              @input="onNarrationInput(item.unit.id, $event)"
            />

            <!-- Separate pronunciation field (narration vs tts_input) -->
            <div class="tts-row">
              <label class="tts-label" :for="`tts-${item.unit.id}`">发音</label>
              <input
                :id="`tts-${item.unit.id}`"
                type="text"
                class="tts-input"
                :value="item.unit.tts_input ?? ''"
                :disabled="editor.readOnly || item.unit.locked"
                placeholder="留空则按正文朗读（例如：AI 写作 => A-I 写作）"
                @compositionstart="isComposing = true"
                @compositionend="isComposing = false; onTtsInput(item.unit.id, $event)"
                @input="onTtsInput(item.unit.id, $event)"
              />
            </div>

            <!-- AI diff suggestion (never overwrites user text automatically) -->
            <div v-if="item.unit.ai_suggestion" class="diff-box">
              <div class="diff-reason">AI 改稿建议：{{ item.unit.ai_suggestion.reason }}</div>
              <div class="diff-preview">{{ item.unit.ai_suggestion.narration }}</div>
              <div class="diff-actions">
                <button
                  type="button"
                  class="btn-secondary"
                  :disabled="item.unit.locked || editor.readOnly"
                  @click.stop="editor.acceptAiSuggestion(item.unit.id)"
                >
                  采纳建议
                </button>
                <button
                  type="button"
                  class="btn-ghost"
                  @click.stop="editor.dismissAiSuggestion(item.unit.id)"
                >
                  忽略
                </button>
              </div>
            </div>

            <div v-if="mode === 'script' && !editor.readOnly" class="cue-shortcut-hint">
              <span>Ctrl+Enter 已核并下一句</span>
              <span>Alt+↑/↓ 切换语段</span>
            </div>
          </template>
        </article>
      </template>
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
  padding: clamp(12px, 1.4vw, 20px);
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
  flex-wrap: wrap;
  gap: 6px;
}

.filter-btn {
  font-size: 12px;
  padding: 2px 8px;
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
  gap: 6px;
  padding-right: 4px;
}

.cue-page-divider {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 6px 4px 2px;
  margin-top: 4px;
  font-size: 11px;
  color: var(--text-secondary);
  border-top: 1px solid var(--border-subtle);
}

.cue-page-divider:first-of-type {
  margin-top: 0;
  border-top: none;
  padding-top: 2px;
}

.cue-page-divider.active .page-divider-title {
  color: var(--accent-primary);
  font-weight: 600;
}

.cue-page-divider.done .page-divider-progress {
  color: var(--status-ok);
}

.cue-card {
  padding: var(--space-3);
  border-radius: 10px;
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  transition: border-color var(--motion-fast) var(--ease-standard),
    background var(--motion-fast) var(--ease-standard);
}

.cue-card.collapsed {
  padding: 8px 10px;
  gap: 4px;
  cursor: pointer;
  background: var(--surface-panel);
}

.cue-card.collapsed:hover {
  border-color: var(--accent-border);
  background: var(--surface-track);
}

.cue-card.collapsed.reviewed {
  opacity: 0.78;
  background: var(--surface-track);
  border-inline-start: 3px solid var(--status-ok-border);
}

.cue-card.collapsed.pending {
  border-inline-start: 3px solid var(--border-subtle);
}

.cue-card.active {
  background: var(--surface-active-cue);
  border-color: var(--accent-primary);
  border-inline-start: 3px solid var(--accent-primary);
  box-shadow: 0 2px 10px rgba(0, 0, 0, 0.05);
}

.cue-card.locked {
  opacity: 0.84;
}

.cue-collapsed-head {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.cue-state-dot {
  width: 16px;
  height: 16px;
  border-radius: 999px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 10px;
  font-weight: 700;
  flex-shrink: 0;
}

.cue-state-dot.is-reviewed {
  background: var(--status-ok-bg);
  color: var(--status-ok);
  border: 1px solid var(--status-ok-border);
}

.cue-state-dot.is-pending {
  border: 1.5px solid var(--text-secondary);
  opacity: 0.55;
}

.cue-collapsed-meta {
  margin-inline-start: auto;
  display: flex;
  align-items: center;
  gap: 5px;
  flex-shrink: 0;
}

.micro-tag {
  font-size: 10px;
  line-height: 1.2;
  padding: 1px 5px;
  border-radius: 4px;
  border: 1px solid var(--border-subtle);
  color: var(--text-secondary);
  background: var(--surface-shell);
}

.micro-tag.ai {
  border-color: var(--status-ok-border);
  color: var(--status-ok);
  background: var(--status-ok-bg);
}

.cue-preview {
  margin: 0;
  padding-inline-start: 22px;
  font-size: 12.5px;
  line-height: 1.45;
  color: var(--text-secondary);
  display: -webkit-box;
  -webkit-box-orient: vertical;
  overflow: hidden;
  word-break: break-word;
}

.cue-preview.is-reviewed {
  -webkit-line-clamp: 1;
}

.cue-preview.is-pending {
  -webkit-line-clamp: 2;
  color: var(--text-primary);
  opacity: 0.86;
}

.cue-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  min-width: 0;
}

.cue-id {
  font-size: 12px;
  color: var(--accent-primary);
  font-weight: 600;
  overflow-wrap: anywhere;
}

.cue-card.collapsed.reviewed .cue-id {
  color: var(--text-secondary);
}

.cue-badges {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: flex-end;
  gap: 6px;
}

.dur-pill {
  font-size: 11px;
  color: var(--text-secondary);
}

.mini-btn {
  padding: 2px 8px;
  min-height: 30px;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--control-bg);
  color: var(--text-primary);
  font-size: 11.5px;
}

.mini-btn.ok {
  border-color: var(--status-ok-border);
  background: var(--status-ok-bg);
  color: var(--status-ok);
  font-weight: 600;
}

.mini-btn.primary {
  border-color: var(--accent-primary);
  background: var(--accent-primary);
  color: #ffffff;
  font-weight: 600;
}

.mini-btn.primary:disabled {
  opacity: 0.5;
}

.cue-textarea {
  width: 100%;
  min-width: 0;
  min-height: 88px;
  padding: 8px 10px;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-panel);
  color: var(--text-primary);
  font-size: 15px;
  line-height: 1.65;
  resize: vertical;
  display: block;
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
  min-width: 0;
  min-height: 30px;
  padding: 4px 8px;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-panel);
  color: var(--text-primary);
  font-size: 12px;
}

.cue-shortcut-hint {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  font-size: 11px;
  color: var(--text-secondary);
  opacity: 0.8;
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
  flex-wrap: wrap;
  gap: 8px;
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
  gap: 8px;
}

.muted {
  color: var(--text-secondary);
  margin: 0;
}

.note-toggle-btn {
  padding: 2px 8px;
  min-height: 28px;
  font-size: 12px;
  font-weight: 600;
}

.cue-editor--script {
  gap: 10px;
}

.cue-editor--script .source-note-box {
  padding: 7px 10px;
}

.cue-editor--script .box-head {
  margin-bottom: 0;
}

.cue-editor--script .source-note-text {
  margin-top: 6px;
  max-height: min(12vh, 96px);
  overflow-y: auto;
  overflow-wrap: anywhere;
}

.cue-editor--script .source-note-empty {
  margin-top: 6px;
}

.cue-editor--script .cue-toolbar {
  flex-wrap: wrap;
  column-gap: 12px;
  row-gap: 4px;
}

.editor-heading {
  display: flex;
  align-items: baseline;
  gap: 8px;
  min-width: 0;
}

.editor-heading h2 {
  color: var(--text-primary);
  font-size: 16px;
  font-weight: 650;
  margin: 0;
}

.editor-heading span {
  color: var(--text-secondary);
  font-size: 12px;
  white-space: nowrap;
}

.cue-editor--script .cue-stats {
  margin-inline-start: auto;
}

.cue-editor--script .toolbar-actions {
  flex-basis: 100%;
  justify-content: flex-end;
}

.cue-editor--script .cue-list-scroll {
  padding: 1px 5px 1px 1px;
}

.cue-editor--script :is(button, textarea, input, .cue-card.collapsed):focus-visible {
  outline: 2px solid var(--accent-primary);
  outline-offset: 2px;
}

@media (max-width: 1160px) {
  .cue-toolbar {
    flex-wrap: wrap;
    gap: 8px;
  }
  .cue-toolbar > :first-child {
    flex-basis: 100%;
  }
  .cue-editor--script .cue-toolbar > :first-child {
    flex-basis: auto;
  }
  .toolbar-actions {
    justify-content: flex-start;
  }
}

@media (max-width: 990px) {
  .cue-editor {
    width: 100%;
    flex: none;
    border-left: none;
    border-top: 1px solid var(--border-subtle);
  }
  .cue-list-scroll {
    height: min(56vh, 460px);
  }
}
</style>
