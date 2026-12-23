<script setup lang="ts">
import { computed, ref } from 'vue';
import { useProductionStore } from '../stores/production';
import { useImportSessionStore } from '../stores/session';

const prod = useProductionStore();
const session = useImportSessionStore();
const showDetails = ref(false);
const nativeStateLabel = computed(() => ({
  idle:'待制作', checking:'准备中', blocked:'待处理', running:'制作中', pausing:'暂停中',
  paused:'已暂停', interrupted:'中断', low_disk:'磁盘空间不足', cancelled:'已取消', completed:'机检通过',
})[prod.state]);

const progressPercent = computed(() => {
  if (prod.totalCount === null || prod.totalCount <= 0) return null;
  return Math.min(100, Math.round((prod.doneCount / prod.totalCount) * 100));
});
</script>

<template>
  <section class="production-view studio-page" aria-labelledby="prod-title">
    <div v-if="!prod.isDemo" class="prod-card studio-panel">
      <div class="prod-head">
        <div>
          <h1 id="prod-title" class="step-title">{{ prod.currentStage }}</h1>
          <p class="prod-sub">真实制作 · 仅显示本机当前讲稿版本的任务事件与机检回执。</p>
        </div>
        <span class="status-pill" :class="prod.canReview ? 'ok' : 'warn'">{{ nativeStateLabel }}</span>
      </div>
      <div v-if="prod.activeJobId && prod.state !== 'blocked'" class="progress-block">
        <div class="progress-meta tabular-nums">
          <span v-if="progressPercent !== null">本阶段已完成 {{ prod.doneCount }} / {{ prod.totalCount }} 段（{{ progressPercent }}%）</span>
          <span v-else>本阶段已完成 {{ prod.doneCount }} 段，总量尚未确定</span>
          <span>事件 #{{ prod.lastSeq }} · {{ prod.currentUnitLabel }}</span>
        </div>
        <div class="progress-track" role="progressbar" :aria-valuenow="progressPercent ?? undefined" aria-valuemin="0" aria-valuemax="100">
          <div v-if="progressPercent !== null" class="progress-fill" :style="{ width: `${progressPercent}%` }" />
          <div v-else class="progress-indeterminate" />
        </div>
      </div>
      <p v-if="prod.nativeBusy" role="status">正在等待本机核验回执…</p>
      <p v-if="prod.lastBackendError" class="backend-alert" role="alert">{{ prod.lastBackendError }}</p>
      <p v-if="!session.canSynthesizeVoice" class="muted">当前没有新制配音授权。已核验的原有成片仍可复核；如需重新制作，请在声音中心另行导入并授权讲师录音。</p>
      <div class="control-row">
        <button v-if="['idle','blocked','cancelled'].includes(prod.state) && prod.canStartNative" type="button" class="btn-primary" :disabled="prod.isActiveJob" @click="prod.startBackendJob()">
          {{ prod.state === 'idle' ? '开始全课制作' : '重新制作' }}
        </button>
        <button v-if="prod.state === 'running'" type="button" class="btn-secondary" :disabled="prod.nativeControlPending" @click="prod.requestNativeControl('pause')">暂停</button>
        <button v-if="['paused','interrupted','low_disk'].includes(prod.state)" type="button" class="btn-primary" :disabled="prod.nativeControlPending" @click="prod.requestNativeControl('resume')">恢复任务</button>
        <button v-if="['running','pausing','paused','interrupted','low_disk'].includes(prod.state)" type="button" class="btn-ghost" :disabled="prod.nativeControlPending" @click="prod.requestNativeControl('cancel')">取消后续制作</button>
        <button v-if="prod.activeJobId && prod.state === 'blocked' && !prod.nativeSucceeded" type="button" class="btn-secondary" :disabled="prod.nativeBusy" @click="prod.refreshNativeJob()">重新核取任务事件</button>
        <button v-if="prod.nativeSucceeded && !prod.canReview" type="button" class="btn-secondary" :disabled="prod.nativeBusy" @click="prod.verifyNativeCandidate()">重新机检</button>
      </div>
      <p v-if="prod.canReview" class="muted">机检通过仅表示候选符合机器检查条件，须进行完整人工复核才可导出。</p>
      <div v-if="prod.showCloseGuard" role="alert" class="backend-alert">
        当前本机任务仍在进行，请等待完成或使用取消操作后返回。
        <button type="button" class="btn-secondary" @click="prod.showCloseGuard = false">知道了</button>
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

    <div class="prod-card studio-panel">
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
      <div class="modal-card modal-card--form" role="dialog" aria-modal="true" aria-labelledby="close-guard-title">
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
  --studio-page-max: 1120px;
  display: grid;
  align-content: start;
}

.demo-disclaimer, .bg-banner {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px 16px;
  padding: 12px 16px;
  border-radius: var(--radius-stage);
  background: var(--surface-active-cue);
  border: 1px solid var(--accent-border);
  color: var(--text-primary);
  font-size: var(--text-aux);
}
.demo-disclaimer > span:last-child, .bg-banner > div { flex: 1 1 240px; }
.demo-disclaimer > .status-pill { flex-shrink: 0; }
.prod-card { display: grid; gap: 16px; align-content: start; }
.prod-head { display: flex; align-items: flex-start; flex-wrap: wrap; justify-content: space-between; gap: 8px 16px; }
.prod-head > div { flex: 1 1 190px; min-width: 0; }
.step-title, .modal-title { margin: 0; }
.step-title { font-size: var(--text-step); line-height: 1.3; }
.modal-title { font-size: var(--text-heading); }
.prod-sub, .muted { margin: 6px 0 0; color: var(--text-secondary); }
.prod-sub { max-width: 66ch; }

.progress-block { display: grid; gap: 8px; }
.progress-meta { display: flex; justify-content: space-between; flex-wrap: wrap; gap: 6px 12px; font-size: var(--text-aux); color: var(--text-secondary); }
.progress-track { height: 8px; border-radius: var(--radius-pill); background: var(--surface-track); overflow: hidden; }
.progress-fill { height: 100%; background: var(--accent-primary); transition: width var(--motion-fast) var(--ease-standard); }
.progress-indeterminate { width: 35%; height: 100%; border-radius: var(--radius-pill); background: var(--accent-primary); }
.preserved-box, .backend-alert { margin: 0; padding: 10px 12px; border-radius: var(--radius-input); font-size: var(--text-aux); overflow-wrap: anywhere; }
.preserved-box { border: 1px solid var(--status-ok-border); color: var(--status-ok); background: var(--status-ok-bg); }
.backend-alert { border: 1px solid var(--status-warn-border); color: var(--status-warn); background: var(--status-warn-bg); }
.control-row, .drill-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
.drill-bar { padding-top: 12px; border-top: 1px solid var(--border-subtle); }
.drill-label { font-size: var(--text-aux); font-weight: 600; color: var(--text-secondary); }
.details-panel { padding: 12px 16px; border-radius: var(--radius-input); background: var(--surface-chrome); border: 1px solid var(--border-subtle); display: grid; gap: 8px; font-size: var(--text-aux); overflow-wrap: anywhere; }
.fail-list { margin: 6px 0 0; padding-inline-start: 20px; }
</style>
