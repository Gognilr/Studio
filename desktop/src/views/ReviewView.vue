<script setup lang="ts">
import { useProductionStore } from '../stores/production';

const prod = useProductionStore();

const emit = defineEmits<{
  jumpToScriptUnit: [unitId: string];
  openExport: [trigger: HTMLElement | null];
}>();

function severityLabel(sev: 'blocking' | 'audio' | 'visual'): string {
  if (sev === 'blocking') return '阻塞（硬失败）';
  if (sev === 'audio') return '待听（语音疑点）';
  return '待看（画面/板书）';
}

function sceneKindLabel(kind: string): string {
  const map: Record<string, string> = {
    ink_end: '笔迹终点',
    board: '板书帧',
    quiz_question: '互动题提问帧',
    quiz_answer: '互动题答案帧',
  };
  return map[kind] ?? kind;
}
</script>

<template>
  <section class="review-view" aria-labelledby="review-heading">
    <div v-if="!prod.canReview" class="alert-block" role="alert">
      <h1 id="review-heading" class="step-title">暂无可核验成片</h1>
      <span>没有当前版本的制作和机器检查回执，不能复核或交付。</span>
    </div>
    <template v-else>
    <div class="review-header">
      <div>
        <h1 id="review-heading" class="step-title">检查与交付复核（演示）</h1>
        <p class="review-sub">
          仅演示处理流程，不产生真实机检或主审回执。复检后仍需逐场景核对。
        </p>
      </div>
      <div class="review-header-actions">
        <button v-if="!prod.demoRechecked" type="button" class="btn-secondary" @click="prod.simulateRepairAndRecheck()">
          演示修复后重新制作与复检
        </button>
        <button type="button" class="btn-ghost" @click="prod.simulateStaleReportInvalidation()">
          演示旧报告失效
        </button>
        <button
          type="button"
          class="btn-primary"
          :disabled="!prod.canPreviewDemo"
          @click="emit('openExport', $event.currentTarget as HTMLElement)"
        >
          预览模拟清单
        </button>
      </div>
    </div>

    <div v-if="prod.staleReportInvalidated" class="alert-block" role="alert">
      <strong>待重新制作与复检，旧复核证据已失效</strong>
      <span>修改讲稿、申请重配音都不代表已修复。复检通过后才能重新核对场景。</span>
    </div>

    <div v-if="prod.activeReviewSeekMs !== null" class="seek-banner tabular-nums" role="status">
      已定位至疑点前后 2 秒窗口：起点 {{ (prod.activeReviewSeekMs / 1000).toFixed(1) }}s
    </div>

    <div class="review-grid">
      <!-- Left: Sorted Issue Queue -->
      <div class="panel-box">
        <div class="box-head">
          <h2 class="box-title">问题清单（按严重度排序）</h2>
          <span class="tabular-nums muted">阻塞未解决：{{ prod.unresolvedBlockingCount }}</span>
        </div>

        <ul class="issue-list">
          <li
            v-for="issue in prod.sortedIssues"
            :key="issue.id"
            class="issue-card"
            :class="{ resolved: issue.resolved, blocking: issue.hardFailure && !issue.resolved }"
          >
            <div class="issue-top">
              <span
                class="status-pill"
                :class="issue.hardFailure ? 'block' : issue.severity === 'audio' ? 'warn' : 'demo'"
              >
                {{ severityLabel(issue.severity) }}
              </span>
              <span class="tabular-nums muted">第 {{ issue.page }} 页 · {{ (issue.timestampMs / 1000).toFixed(1) }}s</span>
            </div>
            <div class="issue-title">{{ issue.title }}</div>
            <span v-if="issue.resolved" class="status-pill ok">演示已处理</span>
            <span v-else-if="issue.resolution" class="status-pill warn">待复检</span>
            <p class="issue-detail">{{ issue.detail }}</p>
            <div class="issue-actions">
              <button type="button" class="btn-ghost" @click="prod.selectIssueForReview(issue)">
                听 / 看前后 2 秒
              </button>
              <button
                type="button"
                class="btn-secondary"
                @click="prod.requestRepair(issue.id, 'edit_script'); emit('jumpToScriptUnit', issue.unitId)"
              >
                修改讲稿
              </button>
              <button
                v-if="issue.severity === 'audio'"
                type="button"
                class="btn-secondary"
                @click="prod.requestRepair(issue.id, 'redub')"
              >
                重新配音
              </button>
              <!-- Machine hard failure NEVER exposes "confirm ok" bypass (UI.md / ZK-08) -->
              <button
                v-if="!issue.hardFailure && !issue.resolution"
                type="button"
                class="btn-ghost"
                @click="prod.confirmOriginal(issue.id)"
              >
                确认原音无误
              </button>
            </div>
          </li>
        </ul>
      </div>

      <!-- Right: Per-page Scene Strip (no one-click all-pass) -->
      <div class="panel-box">
        <div class="box-head">
          <h2 class="box-title">逐页场景复看</h2>
          <span class="tabular-nums muted">
            已复看 {{ prod.reviewedSceneCount }} / {{ prod.scenes.length }} 场景
          </span>
        </div>

        <ul class="scene-list">
          <li v-for="sc in prod.scenes" :key="sc.id" class="scene-row">
            <div class="scene-info">
              <div class="scene-label">
                <span>{{ sc.label }}</span>
                <span class="status-pill">{{ sceneKindLabel(sc.kind) }}</span>
                <span v-if="sc.stale" class="status-pill block">旧证据失效</span>
              </div>
              <span class="tabular-nums muted">
                第 {{ sc.page }} 页 · {{ sc.unitId }} · {{ (sc.timestampMs / 1000).toFixed(1) }}s
              </span>
            </div>
            <button
              type="button"
              class="btn-secondary"
              :aria-pressed="sc.reviewed && !sc.stale"
              :disabled="sc.stale || !prod.demoRechecked"
              @click="prod.toggleSceneReviewed(sc.id)"
            >
              {{ sc.reviewed && !sc.stale ? '已复看' : '标记已复看' }}
            </button>
          </li>
        </ul>
      </div>
    </div>
    </template>
  </section>
</template>

<style scoped>
.review-view {
  padding: var(--space-5);
  height: 100%;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}

.review-header {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: var(--space-4);
}

.step-title {
  margin: 0;
  font-size: var(--text-step);
}

.review-sub {
  margin: 4px 0 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.review-header-actions {
  display: flex;
  gap: var(--space-2);
  flex-shrink: 0;
}

.alert-block {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: var(--space-3) var(--space-4);
  border-radius: var(--radius-input);
  border: 1px solid var(--status-block-border);
  background: var(--status-block-bg);
  color: var(--status-block);
  font-size: 13px;
}

.seek-banner {
  padding: var(--space-2) var(--space-4);
  border-radius: var(--radius-input);
  background: var(--surface-active-cue);
  color: var(--accent-primary);
  font-size: 13px;
}

.review-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: var(--space-5);
}

.panel-box {
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-stage);
  padding: var(--space-4);
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}

.box-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.box-title {
  margin: 0;
  font-size: 16px;
}

.issue-list,
.scene-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}

.issue-card {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.issue-card.blocking {
  border-color: var(--status-block-border);
}

.issue-card.resolved {
  opacity: 0.65;
}

.issue-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
}

.issue-title {
  font-weight: 600;
  font-size: 14px;
}

.issue-detail {
  margin: 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.issue-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.scene-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
}

.scene-label {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  font-weight: 600;
  font-size: 13px;
}

.muted {
  font-size: 12px;
  color: var(--text-secondary);
}

@media (max-width: 960px) {
  .review-grid {
    grid-template-columns: 1fr;
  }
}

.review-view { width: min(100%, 1600px); margin-inline: auto; padding: clamp(20px, 2.5vw, 36px) var(--window-gutter); height: auto; }
.review-grid { grid-template-columns: minmax(0, 1.18fr) minmax(0, 1fr); }
.review-header, .review-header-actions, .issue-actions { flex-wrap: wrap; gap: 10px 14px; }
.panel-box { min-width: 0; }
@media (max-width: 900px) { .review-grid { grid-template-columns: minmax(0, 1fr); } }
</style>
