<script setup lang="ts">
import { computed, nextTick, ref, watch } from 'vue';
import type { DemoSlideMeta } from '../../fixtures/demoCourse';

const props = defineProps<{
  slides: DemoSlideMeta[];
  selectedPage: number;
  mode: 'script' | 'sample';
  unitCountByPage: Record<number, number>;
  reviewedCountByPage?: Record<number, number>;
}>();

const emit = defineEmits<{
  selectPage: [page: number];
  generateSampleForPage: [page: number];
}>();

const listRef = ref<HTMLElement | null>(null);
const totalPages = computed(() => props.slides.length);

function pageReviewState(page: number) {
  const total = props.unitCountByPage[page] ?? 0;
  const reviewed = props.reviewedCountByPage?.[page] ?? 0;
  const done = total > 0 && reviewed >= total;
  const partial = total > 0 && reviewed > 0 && reviewed < total;
  return { total, reviewed, done, partial };
}

watch(
  () => props.selectedPage,
  async () => {
    await nextTick();
    const active = listRef.value?.querySelector<HTMLElement>('.slide-item.active');
    if (active && typeof active.scrollIntoView === 'function') {
      active.scrollIntoView({ block: 'nearest', behavior: 'smooth' });
    }
  },
  { flush: 'post' }
);
</script>

<template>
  <aside class="slide-rail" :class="{ 'slide-rail--script': mode === 'script' }" aria-label="课件页面列表">
    <div class="rail-header">
      <span class="rail-title">页面列表</span>
      <span class="rail-count tabular-nums">{{ selectedPage }} / {{ totalPages }}</span>
    </div>

    <ul ref="listRef" class="slide-list" role="listbox" aria-label="选择幻灯片页码">
      <li
        v-for="slide in slides"
        :key="slide.page"
        class="slide-item"
        :class="{
          active: slide.page === selectedPage,
          'is-reviewed': pageReviewState(slide.page).done,
        }"
      >
        <button
          type="button"
          class="slide-btn"
          role="option"
          :aria-selected="slide.page === selectedPage"
          @click="emit('selectPage', slide.page)"
        >
          <div class="thumb-box">
            <img
              v-if="slide.imageDataUrl"
              :src="slide.imageDataUrl"
              :alt="`第 ${slide.page} 页：${slide.title}`"
              class="thumb-img"
            />
            <div v-else class="thumb-text-preview">{{ slide.bodyText || slide.title }}</div>
            <span class="thumb-page tabular-nums">P{{ slide.page }}</span>
            <span
              v-if="mode === 'sample' && !slide.sampleGenerated"
              class="status-pill warn ungen-tag"
            >
              未生成
            </span>
            <span v-else-if="!slide.sourceNotes" class="status-pill warn ungen-tag">无备注</span>
          </div>
          <div class="thumb-caption" :title="slide.title">{{ slide.title }}</div>
          <div class="thumb-meta tabular-nums">
            <template v-if="mode === 'script' && pageReviewState(slide.page).done">
              <span class="meta-done">✓ 已核完（{{ pageReviewState(slide.page).total }} 句）</span>
            </template>
            <template v-else-if="mode === 'script' && pageReviewState(slide.page).partial">
              <span class="meta-partial">
                已核 {{ pageReviewState(slide.page).reviewed }}/{{ pageReviewState(slide.page).total }} 句
              </span>
            </template>
            <template v-else-if="mode === 'script' && pageReviewState(slide.page).total > 0">
              <span>{{ pageReviewState(slide.page).total }} 句 · 待核</span>
            </template>
            <template v-else>
              {{ unitCountByPage[slide.page] ?? 0 }} 句
            </template>
          </div>
        </button>

        <button
          v-if="mode === 'sample' && !slide.sampleGenerated && slide.page === selectedPage"
          type="button"
          class="btn-ghost regen-btn"
          @click.stop="emit('generateSampleForPage', slide.page)"
        >
          补做本页样片
        </button>
      </li>
    </ul>
  </aside>
</template>

<style scoped>
.slide-rail {
  width: var(--rail-left-width);
  flex-shrink: 0;
  background: var(--surface-panel);
  border-right: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.rail-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--space-3) var(--space-4);
  border-bottom: 1px solid var(--border-subtle);
  font-size: 13px;
}

.rail-title {
  font-weight: 600;
}

.rail-count {
  color: var(--text-secondary);
  font-size: 12px;
}

.slide-list {
  list-style: none;
  margin: 0;
  padding: var(--space-3);
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  flex: 1;
}

.slide-item {
  border-radius: var(--radius-input);
  border: 1px solid transparent;
  background: var(--surface-track);
  transition: border-color var(--motion-fast) var(--ease-standard), background var(--motion-fast) var(--ease-standard);
}

.slide-item.active {
  border-color: var(--accent-primary);
  background: var(--surface-active-cue);
}

.slide-btn {
  width: 100%;
  text-align: left;
  padding: var(--space-2);
  border: none;
  background: transparent;
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.thumb-box {
  aspect-ratio: 16 / 9;
  border-radius: 6px;
  background: var(--surface-shell);
  border: 1px solid var(--border-subtle);
  padding: 6px;
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
}

.thumb-page {
  font-size: 11px;
  color: var(--accent-primary);
  font-weight: 600;
}

.ungen-tag {
  font-size: 10px;
  padding: 1px 6px;
}

.thumb-caption {
  font-size: 12px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.thumb-meta {
  font-size: 11px;
  color: var(--text-secondary);
}

.meta-done {
  color: var(--status-ok);
  font-weight: 600;
}

.meta-partial {
  color: var(--accent-primary);
  font-weight: 500;
}

.slide-item.is-reviewed:not(.active) {
  opacity: 0.85;
}

.regen-btn {
  width: 100%;
  font-size: 12px;
  min-height: 30px;
  border-top: 1px solid var(--border-subtle);
  border-radius: 0 0 var(--radius-input) var(--radius-input);
}

@media (max-width: 1000px) {
  .slide-rail {
    width: 100%;
    border-right: none;
    border-bottom: 1px solid var(--border-subtle);
  }
  .slide-list {
    flex-direction: row;
    overflow-x: auto;
    overflow-y: hidden;
  }
  .slide-item {
    min-width: 150px;
  }
}
.thumb-box {
  position: relative;
  overflow: hidden;
}
.thumb-img {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: contain;
  background: #ffffff;
}
.thumb-text-preview {
  position: absolute;
  inset: 20px 6px 6px;
  font-size: 10px;
  line-height: 1.35;
  color: var(--text-secondary);
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
}
.thumb-page,
.ungen-tag {
  position: relative;
  z-index: 2;
}

.slide-rail { background: var(--surface-chrome); }
.slide-list { gap: 12px; }
.slide-btn { border-radius: 10px; }
.regen-btn { min-height: 34px; }
@media (max-width: 990px) {
  .slide-rail { width: 100%; flex: none; border-right: 0; border-bottom: 1px solid var(--border-subtle); }
  .slide-list { display: flex; flex-direction: row; overflow-x: auto; }
  .slide-item { flex: 0 0 144px; }
}

.slide-rail--script .rail-header { min-height: 42px; }
.slide-rail--script .slide-list { gap: 8px; }
.slide-rail--script .slide-item { border-radius: 10px; }
.slide-rail--script .slide-btn:focus-visible {
  outline: 2px solid var(--accent-primary);
  outline-offset: -2px;
}
.slide-rail--script .thumb-page {
  background: var(--surface-panel);
  padding: 1px 4px;
  border-radius: 3px;
}
.slide-rail--script .thumb-text-preview { inset-block-start: 25px; }
@media (min-width: 991px) and (max-width: 1000px) {
  .slide-rail--script { width: var(--rail-left-width); border-right: 1px solid var(--border-subtle); }
  .slide-rail--script .slide-list { flex-direction: column; overflow: hidden auto; }
  .slide-rail--script .slide-item { min-width: 0; }
}
</style>
