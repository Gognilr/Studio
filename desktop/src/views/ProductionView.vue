<script setup lang="ts">
import { computed, ref } from 'vue';
import { useProductionStore } from '../stores/production';

const prod = useProductionStore();
const showDetails = ref(false);

const progressPercent = computed(() => {
  if (prod.totalCount === null || prod.totalCount <= 0) return null;
  return Math.min(100, Math.round((prod.doneCount / prod.totalCount) * 100));
});
</script>

<template>
  <section class="production-view" aria-labelledby="prod-title">
    <div v-if="!prod.isDemo" class="prod-card">
      <div class="prod-head">
        <div>
          <h1 id="prod-title" class="step-title">{{ prod.currentStage }}</h1>
          <p class="prod-sub">本机可检查已保存的讲稿版本。全课渲染尚未接入，不能生成成片。</p>
        </div>
        <span class="status-pill warn">未就绪</span>
      </div>
      <div v-if="prod.lastPreservedNote" class="preserved-box" role="status">
        {{ prod.lastPreservedNote }}
      </div>
      <p v-if="prod.lastBackendError" role="alert">{{ prod.lastBackendError }}</p>
      <div class="control-row">
        <button type="button" class="btn-secondary" :disabled="prod.state === 'checking'" @click="prod.startBackendJob()">
          {{ prod.state === 'checking' ? '正在检查…' : '检查制作条件' }}
        </button>
      </div>
    </div>
    <template v-else>
    <div class="demo-disclaimer" role="note">
      <span class="status-pill demo">流程演示</span>
      <span>当前仅演练事件流、暂停边界、中断恢复与低磁盘处理，不产生也不登记真实成片。</span>
    </div>

    <div v-if="prod.backgroundMode" class="bg-banner" role="status">
      <div>
        <strong>正在演示切换至后台，不会启动托盘任务</strong>
        <p class="muted">返回后会显示当前示例进度（#{{ prod.lastSeq }}），关闭应用不会保留。</p>
      </div>
      <button type="button" class="btn-primary" @click="prod.reopenFromBackground()">
        回到前台查看
      </button>
    </div>

    <div class="prod-card">
      <div class="prod-head">
        <div>
          <h1 id="prod-title" class="step-title">{{ prod.currentStage }}</h1>
          <p class="prod-sub">当前工作：{{ prod.currentUnitLabel }} · 下一项：{{ prod.nextUnitLabel }}</p>
        </div>
        <span
          class="status-pill"
          :class="{
            ok: prod.state === 'completed',
            warn: prod.state === 'pausing' || prod.state === 'paused' || prod.state === 'low_disk',
            block: prod.state === 'interrupted',
          }"
        >
          {{ prod.state }}
        </span>
      </div>

      <!-- Progress bar: NEVER fabricates percentage when totalCount is null (ZK-08 / UI.md) -->
      <div class="progress-block">
        <div class="progress-meta tabular-nums">
          <span v-if="prod.totalCount !== null">
            已完成 {{ prod.doneCount }} / {{ prod.totalCount }} 段（{{ progressPercent }}%）
          </span>
          <span v-else>
            已完成 {{ prod.doneCount }} 段（总量尚未确定，使用不定进度）
          </span>
          <span>快照序号 #{{ prod.lastSeq }}</span>
        </div>

        <div
          class="progress-track"
          role="progressbar"
          :aria-valuenow="progressPercent ?? undefined"
          aria-valuemin="0"
          aria-valuemax="100"
        >
          <div
            v-if="progressPercent !== null"
            class="progress-fill"
            :style="{ width: `${progressPercent}%` }"
          />
          <div v-else class="progress-indeterminate" />
        </div>
      </div>

      <div v-if="prod.lastPreservedNote" class="preserved-box" role="status">
        {{ prod.lastPreservedNote }}
      </div>

      <!-- Primary production controls -->
      <div class="control-row">
        <button
          v-if="prod.state === 'idle' || prod.state === 'cancelled'"
          type="button"
          class="btn-primary"
          @click="prod.startSimulation()"
        >
          开始模拟制作
        </button>
        <button
          v-if="prod.state === 'idle'"
          type="button"
          class="btn-secondary"
          @click="prod.startSimulation({ unknownTotal: true })"
        >
          演示不定进度（未知总量）
        </button>
        <button
          v-if="prod.state === 'running'"
          type="button"
          class="btn-secondary"
          @click="prod.advanceSimulatedStep()"
        >
          推进一步
        </button>
        <button
          v-if="prod.state === 'running'"
          type="button"
          class="btn-secondary"
          @click="prod.requestSafePause()"
        >
          暂停
        </button>
        <button
          v-if="prod.state === 'pausing'"
          type="button"
          class="btn-secondary"
          @click="prod.finishSafePause()"
        >
          完成本段并进入已暂停
        </button>
        <button
          v-if="prod.state === 'paused' || prod.state === 'interrupted' || prod.state === 'low_disk'"
          type="button"
          class="btn-primary"
          @click="prod.resumeProduction()"
        >
          从断点恢复
        </button>
        <button
          v-if="prod.isActiveJob"
          type="button"
          class="btn-ghost"
          @click="prod.cancelKeepCompleted()"
        >
          取消后续（保留已完成）
        </button>
      </div>

      <!-- Fault & recovery drill triggers (ZK-08) -->
      <div class="drill-bar">
        <span class="drill-label">故障演练：</span>
        <button type="button" class="btn-ghost" @click="prod.simulateInterruption()">
          演示一次中断
        </button>
        <button type="button" class="btn-ghost" @click="prod.simulateLowDisk()">
          演示空间不足
        </button>
        <button type="button" class="btn-ghost" @click="prod.showCloseGuard = true">
          演示关闭窗口保护
        </button>
        <button type="button" class="btn-ghost" @click="showDetails = !showDetails">
          {{ showDetails ? '收起详情' : '展开失败列表与资源限制' }}
        </button>
      </div>

      <div v-if="showDetails" class="details-panel">
        <div class="detail-row">
          <strong>资源限制：</strong>
          <span>单卡并发 1 路语音 + 2 路页面渲染，避免占满磁盘与内存。</span>
        </div>
        <div class="detail-row">
          <strong>失败记录（{{ prod.failures.length }}）：</strong>
          <ul v-if="prod.failures.length > 0" class="fail-list">
            <li v-for="f in prod.failures" :key="f.id">
              第 {{ f.page }} 页（{{ f.unitId }}）：{{ f.reason }} · 定位：<code>{{ f.logAnchor }}</code>
            </li>
          </ul>
          <span v-else class="muted">暂无失败记录。</span>
        </div>
      </div>
    </div>

    <!-- Window Close Guard modal (ZK-08 / UI.md) -->
    <div v-if="prod.showCloseGuard" class="modal-backdrop" @click.self="prod.showCloseGuard = false">
      <div class="modal-card" role="dialog" aria-modal="true" aria-labelledby="close-guard-title">
        <header class="modal-header">
          <h2 id="close-guard-title" class="modal-title">当前有活动制作任务</h2>
        </header>
        <div class="modal-body">
          <p>
            当前为示例演练，已推进 {{ prod.doneCount }} 段。可演示转入后台或停止，均不写入文件。
          </p>
        </div>
        <footer class="modal-footer">
          <button type="button" class="btn-ghost" @click="prod.showCloseGuard = false">返回</button>
          <button type="button" class="btn-secondary" @click="prod.cancelKeepCompleted()">保存并停止</button>
          <button type="button" class="btn-primary" @click="prod.stayInBackground()">留在后台</button>
        </footer>
      </div>
    </div>
    </template>
  </section>
</template>

<style scoped>
.production-view {
  max-width: 920px;
  width: 100%;
  margin: 0 auto;
  padding: var(--space-6);
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}

.demo-disclaimer,
.bg-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-3) var(--space-4);
  border-radius: var(--radius-stage);
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
  font-size: 13px;
}

.prod-card {
  padding: var(--space-6);
  border-radius: var(--radius-stage);
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: var(--space-5);
}

.prod-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: var(--space-3);
}

.step-title {
  margin: 0;
  font-size: var(--text-step);
}

.prod-sub {
  margin: 6px 0 0;
  font-size: 14px;
  color: var(--text-secondary);
}

.progress-block {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}

.progress-meta {
  display: flex;
  justify-content: space-between;
  font-size: 13px;
  color: var(--text-secondary);
}

.progress-track {
  height: 10px;
  border-radius: var(--radius-pill);
  background: var(--surface-track);
  overflow: hidden;
  position: relative;
}

.progress-fill {
  height: 100%;
  background: var(--accent-primary);
  transition: width var(--motion-fast) var(--ease-standard);
}

.progress-indeterminate {
  width: 35%;
  height: 100%;
  background: var(--accent-primary);
  border-radius: var(--radius-pill);
  opacity: 0.85;
}

.preserved-box {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--status-ok-bg);
  border: 1px solid var(--status-ok-border);
  color: var(--status-ok);
  font-size: 13px;
}

.control-row,
.drill-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}

.drill-bar {
  padding-top: var(--space-3);
  border-top: 1px solid var(--border-subtle);
}

.drill-label {
  font-size: 12px;
  color: var(--text-secondary);
}

.details-panel {
  padding: var(--space-4);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  font-size: 13px;
}

.fail-list {
  margin: 6px 0 0;
  padding-left: 18px;
}

.muted {
  color: var(--text-secondary);
  margin: 4px 0 0;
}

.modal-title {
  margin: 0;
  font-size: 18px;
}

.production-view { width: min(100%, 1430px); margin-inline: auto; padding: clamp(20px, 3vw, 44px) var(--window-gutter); }
.control-row, .drill-bar { gap: 10px 14px; flex-wrap: wrap; }
.control-row { padding-block: 8px; }
.drill-bar { padding-block: 12px; }
.modal-footer { flex-wrap: wrap; }
</style>
