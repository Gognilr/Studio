<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useProductionStore } from '../stores/production';
import { useImportSessionStore } from '../stores/session';
import { useEditorStore } from '../stores/editor';

const emit = defineEmits<{
  jumpToScriptUnit: [unitId: string];
  openSpeaker: [trigger: HTMLElement | null];
}>();

const prod = useProductionStore();
const session = useImportSessionStore();
const editor = useEditorStore();
const showDetails = ref(false);
const logsOpen = ref(true);
const reelFilter = ref<'all' | 'running' | 'done' | 'error'>('all');
const selectedUnitId = ref<string>('');
const copiedTip = ref(false);
const elapsedSec = ref(0);
let elapsedTimer: ReturnType<typeof setInterval> | undefined;

function formatElapsed(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`;
}

function updateElapsed() {
  if (!prod.isDemo && typeof prod.startedAtMs === 'number' && prod.state === 'running') {
    elapsedSec.value = Math.max(0, Math.floor((Date.now() - prod.startedAtMs) / 1000));
  }
}

watch(
  () => [prod.state, prod.startedAtMs, prod.isDemo],
  () => {
    clearInterval(elapsedTimer);
    elapsedTimer = undefined;
    if (typeof prod.startedAtMs !== 'number') {
      elapsedSec.value = 0;
      return;
    }
    updateElapsed();
    if (!prod.isDemo && prod.state === 'running') {
      elapsedTimer = setInterval(updateElapsed, 1000);
    }
  },
  { immediate: true },
);

onMounted(() => {
  if (!selectedUnitId.value && editor.units.length) {
    selectedUnitId.value = toneConflicts.value[0]?.id ?? editor.units[0]!.id;
  }
});

onBeforeUnmount(() => {
  clearInterval(elapsedTimer);
});

const nativeStateLabel = computed(() => ({
  idle: '待制作',
  checking: '准备中',
  blocked: '待处理',
  running: '制作中',
  pausing: '暂停中',
  paused: '已暂停',
  interrupted: '中断',
  low_disk: '磁盘空间不足',
  cancelled: '已取消',
  completed: '机检通过',
})[prod.state]);

const progressPercent = computed(() => {
  if (prod.totalCount === null || prod.totalCount <= 0) return null;
  return Math.min(100, Math.round((prod.doneCount / prod.totalCount) * 100));
});

const toneConflicts = computed(() =>
  prod.isDemo ? [] : editor.units.filter((u) => u.reference !== 'neutral'),
);

const missingPages = computed(() =>
  prod.isDemo ? [] : session.missingImagePages,
);

const triggerProblems = computed(() =>
  prod.isDemo ? [] : editor.annotationTriggerProblems,
);

const preflightChecks = computed(() => {
  const total = editor.units.length;
  const reviewed = total - editor.unreviewedCount;
  const scriptOk = total > 0 && editor.unreviewedCount === 0 && !editor.hasUnsavedChanges && !editor.readOnly;
  const speakerOk = session.canSynthesizeVoice;
  const assetsOk = !session.sourceMissing && missingPages.value.length === 0 && triggerProblems.value.length === 0;
  const toneOk = toneConflicts.value.length === 0;
  return [
    {
      id: 'script',
      ok: scriptOk,
      title: '讲稿核对与保存',
      value: total === 0
        ? '无语段'
        : editor.readOnly
          ? '当前只读'
          : editor.hasUnsavedChanges
            ? '有未保存改动'
            : `${reviewed}/${total} 已核对`,
    },
    {
      id: 'speaker',
      ok: speakerOk,
      title: '讲师声音授权',
      value: speakerOk
        ? `${session.selectedSpeaker?.name ?? '已授权'} · 原声`
        : '尚未授权',
    },
    {
      id: 'assets',
      ok: assetsOk,
      title: '页图与触发词',
      value: session.sourceMissing
        ? '课件来源缺失'
        : missingPages.value.length
          ? `缺 ${missingPages.value.length} 页图`
          : triggerProblems.value.length
            ? `${triggerProblems.value.length} 处触发词无效`
            : `${session.slides.length} 页完整`,
    },
    {
      id: 'tone',
      ok: toneOk,
      title: '语气与授权匹配',
      value: toneOk
        ? `${total}/${total} 均为原声`
        : `${toneConflicts.value[0]!.id} 冲突 (${toneConflicts.value[0]!.reference})`,
    },
  ];
});

const hasPreflightBlocker = computed(() => toneConflicts.value.length > 0);

const safeEventLog = computed(() => (Array.isArray(prod.eventLog) ? prod.eventLog : []));

const stageIndex = computed(() => {
  const stageKey = prod.currentStageKey ?? 'preflight';
  if (prod.state === 'completed' || prod.canReview) return 4;
  if (prod.state === 'blocked' && stageKey === 'preflight') return 0;
  if (stageKey === 'voice') return 1;
  if (stageKey === 'render') return 2;
  if (stageKey === 'qc' || stageKey === 'completion') return 3;
  return 0;
});

const pipelineDefs = computed(() => [
  { idx: 0, label: '开跑预检', sub: '授权 · 版本 · 语气' },
  { idx: 1, label: '语音与对齐', sub: 'GPT-SoVITS + ASR' },
  { idx: 2, label: '视频合成', sub: 'FFmpeg 封装字幕' },
  { idx: 3, label: '机器质检', sub: '回执与时长核验' },
]);

function pipelineState(idx: number): 'done' | 'active' | 'blocked' | 'pending' {
  if (prod.state === 'completed' || prod.canReview) return 'done';
  if ((prod.state === 'blocked' || hasPreflightBlocker.value) && idx === stageIndex.value) return 'blocked';
  if (stageIndex.value > idx) return 'done';
  if (stageIndex.value === idx && (prod.state === 'running' || prod.state === 'checking' || prod.state === 'paused' || prod.state === 'pausing')) return 'active';
  return 'pending';
}

const RING_CIRCUMFERENCE = 2 * Math.PI * 48;
const ringStrokeOffset = computed(() => {
  if (prod.state === 'completed' || prod.canReview) return 0;
  if (prod.state === 'blocked' || hasPreflightBlocker.value) return RING_CIRCUMFERENCE * 0.9;
  if (progressPercent.value !== null) {
    return RING_CIRCUMFERENCE * (1 - progressPercent.value / 100);
  }
  if (prod.state === 'running' || prod.state === 'checking') return RING_CIRCUMFERENCE * 0.72;
  return RING_CIRCUMFERENCE;
});

const ringGradientId = computed(() => {
  if (prod.state === 'completed' || prod.canReview) return 'url(#prodRingDone)';
  if (prod.state === 'blocked' || hasPreflightBlocker.value) return 'url(#prodRingErr)';
  return 'url(#prodRingOk)';
});

const ringCenterBig = computed(() => {
  if (prod.state === 'completed' || prod.canReview) return '100%';
  if (prod.state === 'blocked' || hasPreflightBlocker.value) return '!';
  if (progressPercent.value !== null) return `${progressPercent.value}%`;
  return prod.state === 'running' || prod.state === 'checking' ? `${prod.doneCount}` : '0%';
});

const errorUnitId = computed(() => {
  const err = prod.lastBackendError;
  if (!err) return null;
  const match = err.match(/\b(u-\d+|[a-zA-Z0-9_-]*-[a-f0-9-]{4,})\b/);
  if (match && editor.units.some((u) => u.id === match[1])) {
    return match[1]!;
  }
  return null;
});

function unitStatus(unitId: string, index: number): 'done' | 'running' | 'queued' | 'error' {
  const unit = editor.units[index];
  if (unit && unit.reference !== 'neutral') return 'error';
  if (errorUnitId.value === unitId && prod.state === 'blocked') return 'error';
  if (prod.state === 'completed' || prod.canReview) return 'done';
  if (prod.activeJobId && prod.currentUnitLabel === unitId && ['running', 'paused', 'pausing', 'checking'].includes(prod.state)) {
    return 'running';
  }
  if (prod.activeJobId && (prod.currentStageKey ?? 'preflight') !== 'preflight') {
    if (index < prod.doneCount) return 'done';
    if (index === prod.doneCount && prod.state === 'running') return 'running';
  }
  return 'queued';
}

const reelItems = computed(() =>
  editor.units.map((u, idx) => ({
    unit: u,
    shortId: u.id.startsWith('u-') ? u.id.slice(2) : String(idx + 1).padStart(2, '0'),
    status: unitStatus(u.id, idx),
    chars: Array.from(u.narration).length,
    estSec: Math.max(1, Math.round(u.duration_ms / 1000)),
  })),
);

const reelCounts = computed(() => ({
  all: reelItems.value.length,
  running: reelItems.value.filter((i) => i.status === 'running').length,
  done: reelItems.value.filter((i) => i.status === 'done').length,
  error: reelItems.value.filter((i) => i.status === 'error').length,
}));

const inspectedItem = computed(() =>
  reelItems.value.find((i) => i.unit.id === selectedUnitId.value)
  ?? reelItems.value.find((i) => i.status === 'error')
  ?? reelItems.value.find((i) => i.status === 'running')
  ?? reelItems.value[0]
  ?? null,
);

watch(
  () => [prod.currentUnitLabel, toneConflicts.value.map((u) => u.id).join(',')],
  () => {
    if (prod.state === 'running' && editor.units.some((u) => u.id === prod.currentUnitLabel)) {
      selectedUnitId.value = prod.currentUnitLabel;
    } else if (!selectedUnitId.value && toneConflicts.value[0]) {
      selectedUnitId.value = toneConflicts.value[0].id;
    }
  },
);

function fixToneUnit(unitId: string) {
  editor.useAuthorizedNeutralReference(unitId);
}

function fixAllToneConflicts() {
  for (const u of [...toneConflicts.value]) {
    editor.useAuthorizedNeutralReference(u.id);
  }
}

function jumpToUnit(unitId: string) {
  emit('jumpToScriptUnit', unitId);
}

function formatLogStatusClass(status: string): string {
  if (['failed', 'blocked', 'error'].includes(status)) return 'is-err';
  if (['succeeded', 'ok', 'done'].includes(status)) return 'is-ok';
  return 'is-run';
}

async function copyDiagnostics() {
  const lines = safeEventLog.value.map(
    (ev) => `#${ev.seq} ${ev.stage}/${ev.status} ${ev.unit_id ?? '-'} ${ev.event}`,
  );
  if (prod.lastBackendError) lines.push(`ERROR: ${prod.lastBackendError}`);
  const summary = lines.length ? lines.join('\n') : `状态：${nativeStateLabel.value}；项目：${editor.projectId || '未建项'} R${editor.activeRevision}#${editor.draftSeq}`;
  try {
    await navigator.clipboard?.writeText(summary);
    copiedTip.value = true;
    setTimeout(() => { copiedTip.value = false; }, 2200);
  } catch {
    copiedTip.value = false;
  }
}
</script>

<template>
  <section class="production-view studio-page" aria-labelledby="prod-title">
    <div v-if="!prod.isDemo" class="sunny-console">
      <!-- 1. Hero Glass Telemetry Deck -->
      <div class="glass-panel telemetry-deck">
        <div class="telemetry-left">
          <div class="ring-wrap" :class="{ 'is-pulsing': prod.state === 'running' || prod.state === 'checking' }">
            <svg viewBox="0 0 128 128" class="ring-svg" aria-hidden="true">
              <defs>
                <linearGradient id="prodRingOk" x1="0%" y1="0%" x2="100%" y2="100%">
                  <stop offset="0%" stop-color="#0ea5e9" />
                  <stop offset="55%" stop-color="#2563eb" />
                  <stop offset="100%" stop-color="#06b6d4" />
                </linearGradient>
                <linearGradient id="prodRingDone" x1="0%" y1="0%" x2="100%" y2="100%">
                  <stop offset="0%" stop-color="#10b981" />
                  <stop offset="100%" stop-color="#14b8a6" />
                </linearGradient>
                <linearGradient id="prodRingErr" x1="0%" y1="0%" x2="100%" y2="100%">
                  <stop offset="0%" stop-color="#f43f5e" />
                  <stop offset="100%" stop-color="#f59e0b" />
                </linearGradient>
              </defs>
              <circle cx="64" cy="64" r="56" fill="none" stroke="rgba(14,116,184,0.22)" stroke-width="2" stroke-dasharray="2 6" />
              <circle cx="64" cy="64" r="48" fill="none" stroke="#e2eefb" stroke-width="10" />
              <circle
                cx="64" cy="64" r="48" fill="none"
                :stroke="ringGradientId"
                stroke-width="10"
                stroke-linecap="round"
                :stroke-dasharray="RING_CIRCUMFERENCE"
                :stroke-dashoffset="ringStrokeOffset"
                class="ring-arc"
              />
            </svg>
            <div class="ring-center tabular-nums">
              <span class="ring-big" :class="{ 'is-err': prod.state === 'blocked' || hasPreflightBlocker, 'is-ok': prod.state === 'completed' || prod.canReview }">{{ ringCenterBig }}</span>
              <span class="ring-sub">{{ nativeStateLabel }}</span>
            </div>
          </div>

          <div class="telemetry-meta">
            <div class="meta-pills">
              <span class="status-pill" :class="prod.canReview ? 'ok' : (prod.state === 'blocked' || hasPreflightBlocker ? 'block' : 'demo')">{{ nativeStateLabel }}</span>
              <span v-if="editor.projectId" class="meta-chip tabular-nums">R{{ editor.activeRevision }} · 草稿 #{{ editor.draftSeq }}</span>
            </div>
            <h1 id="prod-title" class="step-title">{{ prod.currentStage }}</h1>
            <p class="prod-sub">真实制作 · 仅显示本机当前讲稿版本的任务事件与机检回执。</p>
            <div class="meta-stats tabular-nums">
              <span>耗时 <strong>{{ formatElapsed(elapsedSec) }}</strong></span>
              <span>事件 <strong>#{{ prod.lastSeq }}</strong></span>
              <span><strong>{{ prod.doneCount }}/{{ prod.totalCount ?? editor.units.length }}</strong> 段</span>
            </div>
          </div>
        </div>

        <div class="telemetry-right">
          <div class="optical-pipeline">
            <div
              v-for="p in pipelineDefs"
              :key="p.idx"
              class="pipe-node"
              :class="`is-${pipelineState(p.idx)}`"
            >
              <div class="pipe-node-top">
                <span class="pipe-label">{{ p.label }}</span>
                <span class="pipe-badge tabular-nums">
                  {{ pipelineState(p.idx) === 'done' ? '✓' : pipelineState(p.idx) === 'blocked' ? '!' : pipelineState(p.idx) === 'active' ? '●' : p.idx + 1 }}
                </span>
              </div>
              <div class="pipe-bar-track">
                <div class="pipe-bar-fill" />
              </div>
              <div class="pipe-sub">{{ p.sub }}</div>
            </div>
          </div>

          <!-- Progress bar: ONLY rendered when activeJobId exists and not blocked -->
          <div v-if="prod.activeJobId && prod.state !== 'blocked'" class="progress-block">
            <div class="progress-meta tabular-nums">
              <span v-if="progressPercent !== null">本阶段已完成 {{ prod.doneCount }} / {{ prod.totalCount }} 段（{{ progressPercent }}%）</span>
              <span v-else>本阶段已完成 {{ prod.doneCount }} 段，总量尚未确定</span>
              <span>当前语段：{{ prod.currentUnitLabel }}</span>
            </div>
            <div class="progress-track" role="progressbar" :aria-valuenow="progressPercent ?? undefined" aria-valuemin="0" aria-valuemax="100">
              <div v-if="progressPercent !== null" class="progress-fill" :style="{ width: `${progressPercent}%` }" />
              <div v-else class="progress-indeterminate" />
            </div>
          </div>

          <!-- Primary action row MUST hold the first button in DOM for test contract -->
          <div class="control-row">
            <button
              v-if="['idle', 'blocked', 'cancelled'].includes(prod.state) && prod.canStartNative"
              type="button"
              class="btn-primary"
              :disabled="prod.isActiveJob"
              @click="prod.startBackendJob()"
            >
              {{ prod.state === 'idle' ? '开始全课制作' : '重新制作' }}
            </button>
            <button v-if="prod.state === 'running'" type="button" class="btn-secondary" :disabled="prod.nativeControlPending" @click="prod.requestNativeControl('pause')">暂停</button>
            <button v-if="['paused', 'interrupted', 'low_disk'].includes(prod.state)" type="button" class="btn-primary" :disabled="prod.nativeControlPending" @click="prod.requestNativeControl('resume')">恢复任务</button>
            <button v-if="['running', 'pausing', 'paused', 'interrupted', 'low_disk'].includes(prod.state)" type="button" class="btn-ghost" :disabled="prod.nativeControlPending" @click="prod.requestNativeControl('cancel')">取消后续制作</button>
            <button v-if="prod.activeJobId && prod.state === 'blocked' && !prod.nativeSucceeded" type="button" class="btn-secondary" :disabled="prod.nativeBusy" @click="prod.refreshNativeJob()">重新核取任务事件</button>
            <button v-if="prod.nativeSucceeded && !prod.canReview" type="button" class="btn-secondary" :disabled="prod.nativeBusy" @click="prod.verifyNativeCandidate()">重新机检</button>
            <button v-if="!session.canSynthesizeVoice" type="button" class="btn-secondary" @click="emit('openSpeaker', $event.currentTarget as HTMLElement)">前往声音中心授权</button>
          </div>

          <p v-if="prod.nativeBusy" class="status-note" role="status">正在等待本机核验回执…</p>
          <div v-if="prod.lastBackendError" class="backend-alert" role="alert">
            <span>{{ prod.lastBackendError }}</span>
            <button v-if="errorUnitId" type="button" class="alert-jump-btn" @click="jumpToUnit(errorUnitId)">跳转修改 {{ errorUnitId }}</button>
          </div>
          <p v-if="!session.canSynthesizeVoice" class="muted">当前没有新制配音授权。已核验的原有成片仍可复核；如需重新制作，请在声音中心另行导入并授权讲师录音。</p>
          <p v-if="prod.canReview" class="ok-note">机检通过仅表示候选符合机器检查条件，须进行完整人工复核才可导出。</p>
          <div v-if="prod.showCloseGuard" role="alert" class="backend-alert">
            <span>当前本机任务仍在进行，请等待完成或使用取消操作后返回。</span>
            <button type="button" class="btn-secondary" @click="prod.showCloseGuard = false">知道了</button>
          </div>
        </div>
      </div>

      <!-- 2. Pre-Flight 4 Indicator Lamps + Light Rose Conflict Bridge -->
      <div class="preflight-section">
        <div class="preflight-lamps">
          <div v-for="item in preflightChecks" :key="item.id" class="lamp-card" :class="item.ok ? 'is-ok' : 'is-bad'">
            <div class="lamp-left">
              <span class="lamp-dot" :class="item.ok ? 'is-ok' : 'is-bad'" />
              <span class="lamp-title">{{ item.title }}</span>
            </div>
            <span class="lamp-val tabular-nums">{{ item.value }}</span>
          </div>
        </div>

        <div v-if="toneConflicts.length > 0" class="conflict-bridge" role="region" aria-label="语气冲突处理">
          <div class="conflict-info">
            <div class="conflict-head">
              <span class="conflict-tag">阻塞定位</span>
              <strong>检测到 {{ toneConflicts.length }} 段语气与当前本机授权录音不匹配</strong>
            </div>
            <div class="conflict-map tabular-nums">
              <span class="map-bad">{{ toneConflicts[0]!.reference }} · 无对应录音</span>
              <span class="map-arrow">━━▶</span>
              <span class="map-ok">neutral · 当前已授权原声</span>
            </div>
            <p class="conflict-desc">
              首处冲突：第 {{ toneConflicts[0]!.page }} 页 · {{ toneConflicts[0]!.id }}。经你确认切回已授权原声后，请重新核对并保存再启动制作。
            </p>
          </div>
          <div class="conflict-actions">
            <button
              type="button"
              class="btn-fix-rose"
              :disabled="!session.canSynthesizeVoice || editor.readOnly"
              @click="fixAllToneConflicts"
            >
              一键切回已授权原声
            </button>
            <button type="button" class="btn-outline-rose" @click="jumpToUnit(toneConflicts[0]!.id)">
              跳转第 {{ toneConflicts[0]!.page }} 页 {{ toneConflicts[0]!.id }}
            </button>
          </div>
        </div>
      </div>

      <!-- 3. Dual-Column Workspace: Unit Reel Heatmap + Light Event Stream -->
      <div class="workspace-grid">
        <div class="glass-panel reel-panel">
          <div class="panel-head">
            <div>
              <h2 class="panel-title">全课 {{ reelCounts.all }} 段胶片热力矩阵</h2>
              <p class="panel-sub">点击任意方块查看该段详情、页码与实时状态</p>
            </div>
            <div class="reel-filters" role="group" aria-label="按状态筛选语段">
              <button type="button" class="flt-btn" :class="{ active: reelFilter === 'all' }" @click="reelFilter = 'all'">全部 {{ reelCounts.all }}</button>
              <button type="button" class="flt-btn" :class="{ active: reelFilter === 'running' }" @click="reelFilter = 'running'">处理中 {{ reelCounts.running }}</button>
              <button type="button" class="flt-btn" :class="{ active: reelFilter === 'done' }" @click="reelFilter = 'done'">完成 {{ reelCounts.done }}</button>
              <button type="button" class="flt-btn" :class="{ active: reelFilter === 'error' }" @click="reelFilter = 'error'">冲突 {{ reelCounts.error }}</button>
            </div>
          </div>

          <div v-if="reelItems.length > 0" class="reel-grid">
            <button
              v-for="item in reelItems"
              :key="item.unit.id"
              type="button"
              class="reel-cell tabular-nums"
              :class="[
                `is-${item.status}`,
                {
                  selected: inspectedItem?.unit.id === item.unit.id,
                  dimmed: reelFilter !== 'all' && item.status !== reelFilter,
                },
              ]"
              :title="`第 ${item.unit.page} 页 · ${item.unit.id}（${item.unit.reference}）`"
              @click="selectedUnitId = item.unit.id"
            >
              <span class="cell-id">{{ item.shortId }}</span>
              <span class="cell-page">P{{ item.unit.page }}</span>
            </button>
          </div>
          <p v-else class="muted">当前项目暂无语段。</p>

          <div class="reel-legend">
            <span><i class="lg-dot is-done" />已完成</span>
            <span><i class="lg-dot is-running" />处理中</span>
            <span><i class="lg-dot is-queued" />排队中</span>
            <span><i class="lg-dot is-error" />语气冲突</span>
            <span class="lg-tip">按本机核心数动态留余量调度</span>
          </div>

          <div v-if="inspectedItem" class="unit-inspector">
            <div class="inspector-main">
              <div class="inspector-meta tabular-nums">
                <strong>P{{ inspectedItem.unit.page }} · {{ inspectedItem.unit.id }}</strong>
                <span class="insp-status" :class="`is-${inspectedItem.status}`">
                  {{ { done: '已完成', running: '处理中…', queued: '排队中', error: '语气冲突' }[inspectedItem.status] }}
                </span>
                <span class="insp-extra">语气：{{ inspectedItem.unit.reference }} · {{ inspectedItem.chars }} 字 / 约 {{ inspectedItem.estSec }}s</span>
              </div>
              <div class="inspector-text">{{ inspectedItem.unit.narration }}</div>
            </div>
            <div class="inspector-actions">
              <button
                v-if="inspectedItem.unit.reference !== 'neutral'"
                type="button"
                class="btn-fix-rose compact"
                :disabled="!session.canSynthesizeVoice || editor.readOnly || inspectedItem.unit.locked"
                @click="fixToneUnit(inspectedItem.unit.id)"
              >
                切回原声
              </button>
              <button type="button" class="btn-secondary compact" @click="jumpToUnit(inspectedItem.unit.id)">
                定位讲稿
              </button>
            </div>
          </div>
        </div>

        <div class="glass-panel log-panel" :class="{ 'is-collapsed': !logsOpen }">
          <div class="log-head">
            <button type="button" class="log-toggle" :aria-expanded="logsOpen" @click="logsOpen = !logsOpen">
              <span class="log-chevron" :class="{ closed: !logsOpen }">▼</span>
              <span>实时事件流</span>
              <span class="log-badge tabular-nums">{{ safeEventLog.length }}</span>
            </button>
            <button type="button" class="btn-secondary compact" @click="copyDiagnostics">
              {{ copiedTip ? '已复制摘要' : '复制诊断摘要' }}
            </button>
          </div>
          <div v-if="logsOpen" class="log-body" :class="{ 'is-empty': safeEventLog.length === 0 }">
            <div v-if="safeEventLog.length === 0" class="log-empty">
              暂无已接收的本机任务事件。点击「开始全课制作」后，此处将实时记录 `job_events`。
            </div>
            <div v-for="ev in safeEventLog" :key="ev.seq" class="log-row tabular-nums">
              <span class="log-dot" :class="formatLogStatusClass(ev.status)" />
              <div class="log-content">
                <span class="log-seq">#{{ String(ev.seq).padStart(2, '0') }}</span>
                <span class="log-stage" :class="formatLogStatusClass(ev.status)">{{ ev.stage }}/{{ ev.status }}</span>
                <span v-if="ev.unit_id" class="log-unit">{{ ev.unit_id }}</span>
                <span class="log-msg">{{ ev.event }}</span>
              </div>
            </div>
          </div>
          <div class="log-foot">
            <span>仅展示本机真实 `job_events` 回执</span>
            <span class="log-safe">● 离线安全</span>
          </div>
        </div>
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
  --studio-page-max: 1500px;
  flex: 1 0 auto;
  display: flex;
  flex-direction: column;
}

.sunny-console {
  flex: 1 0 auto;
  display: flex;
  flex-direction: column;
  gap: 16px;
  padding: 2px;
  border-radius: 18px;
  background-image:
    radial-gradient(640px 260px at 8% 0%, rgba(14, 165, 233, 0.1), transparent 65%),
    radial-gradient(520px 240px at 94% 6%, rgba(6, 182, 212, 0.08), transparent 65%);
}

.glass-panel {
  background: rgba(255, 255, 255, 0.92);
  backdrop-filter: blur(10px);
  border: 1px solid rgba(14, 165, 233, 0.22);
  border-radius: 16px;
  box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.95), 0 8px 24px rgba(14, 74, 134, 0.07);
}

/* Telemetry Deck */
.telemetry-deck {
  padding: 20px;
  display: grid;
  grid-template-columns: minmax(260px, 4fr) minmax(0, 8fr);
  gap: 20px;
  align-items: center;
}

.telemetry-left {
  display: flex;
  align-items: center;
  gap: 16px;
  min-width: 0;
}

.ring-wrap {
  position: relative;
  width: 118px;
  height: 118px;
  flex-shrink: 0;
  border-radius: 50%;
  background: linear-gradient(145deg, #ffffff, #edf6ff);
  border: 1px solid #d4e7fa;
  display: flex;
  align-items: center;
  justify-content: center;
}

.ring-wrap.is-pulsing {
  animation: ringPulse 1.8s ease-in-out infinite;
}

@keyframes ringPulse {
  0%, 100% { filter: drop-shadow(0 0 3px rgba(14, 165, 233, 0.24)); }
  50% { filter: drop-shadow(0 0 10px rgba(14, 165, 233, 0.5)); }
}

.ring-svg {
  width: 100%;
  height: 100%;
  transform: rotate(-90deg);
}

.ring-arc {
  transition: stroke-dashoffset 400ms var(--ease-standard);
}

.ring-center {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  text-align: center;
}

.ring-big {
  font-size: 24px;
  font-weight: 700;
  line-height: 1;
  color: var(--text-primary);
}
.ring-big.is-err { color: var(--status-block); font-size: 28px; }
.ring-big.is-ok { color: var(--status-ok); font-size: 21px; }

.ring-sub {
  margin-top: 4px;
  font-size: 11px;
  font-weight: 600;
  color: var(--text-secondary);
}

.telemetry-meta {
  min-width: 0;
  display: grid;
  gap: 6px;
}

.meta-pills {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.meta-chip {
  font-size: 11px;
  font-weight: 600;
  color: var(--text-secondary);
  background: var(--surface-shell);
  border: 1px solid var(--border-subtle);
  border-radius: 6px;
  padding: 2px 7px;
}

.meta-stats {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 14px;
  font-size: 12px;
  color: var(--text-secondary);
}

.meta-stats strong { color: var(--text-primary); }

.telemetry-right {
  min-width: 0;
  display: grid;
  gap: 14px;
}

.optical-pipeline {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
}

.pipe-node {
  padding: 10px 12px;
  border-radius: 12px;
  border: 1px solid #d8e7f6;
  background: #f7fbff;
  color: var(--text-secondary);
  display: grid;
  gap: 7px;
}

.pipe-node.is-done {
  border-color: #6ee7b7;
  background: linear-gradient(145deg, #ecfdf5, #ffffff);
  color: #065f46;
}
.pipe-node.is-active {
  border-color: #38bdf8;
  background: linear-gradient(145deg, #e0f2fe, #ffffff);
  color: #0c4a6e;
  box-shadow: 0 4px 12px rgba(14, 165, 233, 0.14);
}
.pipe-node.is-blocked {
  border-color: #fda4af;
  background: linear-gradient(145deg, #fff1f2, #ffffff);
  color: #9f1239;
}

.pipe-node-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  font-size: 12px;
  font-weight: 700;
}

.pipe-badge {
  width: 20px;
  height: 20px;
  border-radius: 50%;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 11px;
  background: #dceafa;
  color: var(--text-secondary);
}

.pipe-node.is-done .pipe-badge { background: #10b981; color: #fff; }
.pipe-node.is-active .pipe-badge { background: #0284c7; color: #fff; }
.pipe-node.is-blocked .pipe-badge { background: #e11d48; color: #fff; }

.pipe-bar-track {
  height: 5px;
  border-radius: 999px;
  background: #e6f0fc;
  overflow: hidden;
}

.pipe-bar-fill {
  height: 100%;
  width: 100%;
  background: #dbeafe;
}
.pipe-node.is-done .pipe-bar-fill { background: #10b981; }
.pipe-node.is-blocked .pipe-bar-fill { background: #f43f5e; }
.pipe-node.is-active .pipe-bar-fill {
  background: linear-gradient(90deg, #0ea5e9 0%, #2dd4bf 50%, #2563eb 100%);
  background-size: 200% 100%;
  animation: pipeShift 1.5s linear infinite;
}

@keyframes pipeShift {
  from { background-position: 0% 0%; }
  to { background-position: 200% 0%; }
}

.pipe-sub { font-size: 11px; opacity: 0.85; }

/* Pre-flight Lamps & Conflict Bridge */
.preflight-section { display: grid; gap: 12px; }

.preflight-lamps {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
}

.lamp-card {
  padding: 10px 12px;
  border-radius: 12px;
  background: rgba(255, 255, 255, 0.92);
  border: 1px solid #cce6db;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  font-size: 12px;
}

.lamp-card.is-bad {
  background: #fff1f2;
  border-color: #fda4af;
}

.lamp-left {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.lamp-dot {
  width: 9px;
  height: 9px;
  border-radius: 50%;
  flex-shrink: 0;
}
.lamp-dot.is-ok { background: #10b981; box-shadow: 0 0 0 3px rgba(16, 185, 129, 0.16); }
.lamp-dot.is-bad { background: #e11d48; box-shadow: 0 0 0 3px rgba(225, 29, 72, 0.16); }

.lamp-title {
  font-weight: 600;
  color: var(--text-primary);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.lamp-val {
  font-size: 12px;
  font-weight: 600;
  color: #059669;
  white-space: nowrap;
}
.lamp-card.is-bad .lamp-val { color: #be123c; font-weight: 700; }

.conflict-bridge {
  padding: 16px 18px;
  border-radius: 16px;
  background: linear-gradient(135deg, #fff2f5 0%, #fff8f1 100%);
  border: 1px solid #fda4af;
  box-shadow: 0 8px 22px rgba(225, 29, 72, 0.08);
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 14px;
}

.conflict-info {
  flex: 1 1 320px;
  min-width: 0;
  display: grid;
  gap: 8px;
}

.conflict-head {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
  color: #881337;
  font-size: 14px;
}

.conflict-tag {
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 700;
  background: #ffe4e6;
  color: #be123c;
  border: 1px solid #fda4af;
}

.conflict-map {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  font-size: 12px;
}

.map-bad {
  padding: 3px 10px;
  border-radius: 8px;
  background: #ffffff;
  border: 1px solid #fda4af;
  color: #be123c;
  font-weight: 600;
  text-decoration: line-through;
}
.map-arrow { color: #0284c7; font-weight: 700; }
.map-ok {
  padding: 3px 10px;
  border-radius: 8px;
  background: #ecfdf5;
  border: 1px solid #6ee7b7;
  color: #047857;
  font-weight: 600;
}

.conflict-desc {
  margin: 0;
  font-size: 12px;
  color: #9f1239;
}

.conflict-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.btn-fix-rose {
  min-height: 38px;
  padding: 0 14px;
  border: none;
  border-radius: 10px;
  background: #e11d48;
  color: #fff;
  font-size: 12px;
  font-weight: 700;
  box-shadow: 0 4px 12px rgba(225, 29, 72, 0.24);
}
.btn-fix-rose:hover:not(:disabled) { background: #be123c; }
.btn-fix-rose.compact { min-height: 32px; padding: 0 10px; }

.btn-outline-rose {
  min-height: 38px;
  padding: 0 12px;
  border-radius: 10px;
  border: 1px solid #fda4af;
  background: #fff;
  color: #9f1239;
  font-size: 12px;
  font-weight: 600;
}
.btn-outline-rose:hover:not(:disabled) { background: #fff1f2; }

.alert-jump-btn {
  padding: 3px 9px;
  border-radius: 6px;
  border: 1px solid #f59e0b;
  background: #fff;
  color: #b45309;
  font-size: 12px;
  font-weight: 600;
  flex-shrink: 0;
}

/* Dual-column Workspace */
.workspace-grid {
  flex: 1 1 auto;
  min-height: 320px;
  max-height: 640px;
  display: grid;
  grid-template-columns: minmax(0, 7fr) minmax(280px, 5fr);
  gap: 16px;
  align-items: stretch;
}

.reel-panel {
  padding: 16px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-height: 0;
}

.panel-head {
  display: flex;
  flex-wrap: wrap;
  align-items: flex-start;
  justify-content: space-between;
  gap: 8px 12px;
}

.panel-title {
  margin: 0;
  font-size: 15px;
  font-weight: 700;
  color: var(--text-primary);
}

.panel-sub {
  margin: 2px 0 0;
  font-size: 12px;
  color: var(--text-secondary);
}

.reel-filters {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.flt-btn {
  min-height: 28px;
  padding: 0 9px;
  border-radius: 8px;
  border: 1px solid var(--border-subtle);
  background: #fff;
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 500;
}

.flt-btn.active {
  background: #e0f2fe;
  border-color: #7dd3fc;
  color: #0284c7;
  font-weight: 700;
}

.reel-grid {
  flex: 1 1 0;
  min-height: 140px;
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(56px, 1fr));
  align-content: start;
  gap: 7px;
  overflow-y: auto;
  padding: 2px;
}

.reel-cell {
  border-radius: 9px;
  border: 1px solid #cfe2f5;
  background: #f4f9ff;
  color: #476382;
  padding: 7px 4px;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 2px;
  font-size: 12px;
  transition: transform 120ms ease, box-shadow 120ms ease;
}

.reel-cell:hover { transform: translateY(-1px); }
.reel-cell.is-done {
  background: linear-gradient(145deg, #d1fae5, #ecfdf5);
  border-color: #6ee7b7;
  color: #065f46;
}
.reel-cell.is-running {
  background: linear-gradient(145deg, #0ea5e9, #2563eb);
  border-color: #0284c7;
  color: #fff;
  box-shadow: 0 0 0 3px rgba(14, 165, 233, 0.22);
}
.reel-cell.is-error {
  background: linear-gradient(145deg, #ffe4e6, #fff1f2);
  border-color: #fb7185;
  color: #be123c;
}
.reel-cell.selected {
  box-shadow: 0 0 0 2px #0284c7;
}
.reel-cell.dimmed { opacity: 0.28; }

.cell-id { font-weight: 700; line-height: 1.1; }
.cell-page { font-size: 11px; opacity: 0.85; line-height: 1.1; }

.reel-legend {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 14px;
  margin-top: auto;
  padding-top: 8px;
  border-top: 1px solid #deecfb;
  font-size: 12px;
  color: var(--text-secondary);
}

.reel-legend > span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.lg-dot {
  width: 10px;
  height: 10px;
  border-radius: 3px;
  display: inline-block;
}
.lg-dot.is-done { background: #10b981; }
.lg-dot.is-running { background: #0ea5e9; }
.lg-dot.is-queued { background: #e6f0fc; border: 1px solid #b9d4f0; }
.lg-dot.is-error { background: #f43f5e; }
.lg-tip { margin-left: auto; font-size: 11px; }

.unit-inspector {
  padding: 12px;
  border-radius: 12px;
  background: #f3f9ff;
  border: 1px solid #cfe3f8;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  font-size: 12px;
}

.inspector-main {
  flex: 1 1 200px;
  min-width: 0;
  display: grid;
  gap: 4px;
}

.inspector-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.insp-status { font-weight: 700; }
.insp-status.is-done { color: #059669; }
.insp-status.is-running { color: #0284c7; }
.insp-status.is-error { color: #e11d48; }
.insp-status.is-queued { color: var(--text-secondary); }
.insp-extra { color: var(--text-secondary); }

.inspector-text {
  color: #334e6f;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.inspector-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}

.btn-secondary.compact { min-height: 32px; padding: 0 10px; font-size: 12px; }

/* Light Event Stream Panel */
.log-panel {
  overflow: hidden;
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.log-panel.is-collapsed {
  align-self: start;
}

.log-head {
  padding: 12px 14px;
  border-bottom: 1px solid #deecfb;
  background: #f7fbff;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.log-toggle {
  border: none;
  background: transparent;
  padding: 0;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  font-size: 14px;
  font-weight: 700;
  color: var(--text-primary);
}

.log-chevron {
  font-size: 11px;
  color: #0284c7;
  transition: transform 150ms ease;
}
.log-chevron.closed { transform: rotate(-90deg); }

.log-badge {
  padding: 1px 7px;
  border-radius: 999px;
  background: #e0f2fe;
  border: 1px solid #bae6fd;
  color: #0284c7;
  font-size: 12px;
  font-weight: 700;
}

.log-body {
  flex: 1 1 0;
  padding: 12px;
  min-height: 180px;
  overflow-y: auto;
  display: grid;
  align-content: start;
  gap: 6px;
  background-color: #f6faff;
  background-image:
    linear-gradient(to right, rgba(14, 165, 233, 0.06) 1px, transparent 1px),
    linear-gradient(to bottom, rgba(14, 165, 233, 0.06) 1px, transparent 1px);
  background-size: 26px 26px;
}

.log-body.is-empty {
  align-content: center;
  justify-items: center;
}

.log-empty {
  padding: 20px 10px;
  text-align: center;
  font-size: 12px;
  color: var(--text-secondary);
}

.log-row {
  padding: 6px 9px;
  border-radius: 8px;
  background: #fff;
  border: 1px solid #dcebfa;
  display: flex;
  align-items: flex-start;
  gap: 8px;
  font-size: 12px;
  line-height: 1.45;
}

.log-dot {
  width: 7px;
  height: 7px;
  border-radius: 50%;
  margin-top: 6px;
  flex-shrink: 0;
  background: #0ea5e9;
}
.log-dot.is-ok { background: #10b981; }
.log-dot.is-err { background: #e11d48; }

.log-content {
  min-width: 0;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  overflow-wrap: anywhere;
}

.log-seq { color: #647f9d; }
.log-stage {
  padding: 1px 6px;
  border-radius: 5px;
  font-size: 11px;
  font-weight: 700;
  border: 1px solid #7dd3fc;
  background: #e0f2fe;
  color: #0369a1;
}
.log-stage.is-ok { background: #d1fae5; border-color: #6ee7b7; color: #047857; }
.log-stage.is-err { background: #ffe4e6; border-color: #fda4af; color: #be123c; }
.log-unit { color: #b45309; font-weight: 700; }
.log-msg { color: #1e3a5f; }

.log-foot {
  padding: 9px 14px;
  border-top: 1px solid #deecfb;
  background: #f7fbff;
  font-size: 12px;
  color: var(--text-secondary);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.log-safe { color: #059669; font-weight: 600; }

.status-note, .ok-note {
  margin: 0;
  font-size: 12px;
  font-weight: 600;
}
.status-note { color: var(--accent-primary); }
.ok-note { color: var(--status-ok); }

/* Existing Demo & Shared Styles */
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
.step-title { font-size: clamp(20px, 1.8vw, 24px); line-height: 1.25; }
.modal-title { font-size: var(--text-heading); }
.prod-sub, .muted { margin: 0; color: var(--text-secondary); font-size: 13px; }

.progress-block { display: grid; gap: 8px; }
.progress-meta { display: flex; justify-content: space-between; flex-wrap: wrap; gap: 6px 12px; font-size: var(--text-aux); color: var(--text-secondary); }
.progress-track { height: 8px; border-radius: var(--radius-pill); background: var(--surface-track); overflow: hidden; }
.progress-fill { height: 100%; background: linear-gradient(90deg, #0ea5e9, #2563eb); transition: width var(--motion-fast) var(--ease-standard); }
.progress-indeterminate { width: 35%; height: 100%; border-radius: var(--radius-pill); background: var(--accent-primary); }
.preserved-box, .backend-alert {
  margin: 0;
  padding: 10px 12px;
  border-radius: var(--radius-input);
  font-size: var(--text-aux);
  overflow-wrap: anywhere;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 12px;
}
.preserved-box { border: 1px solid var(--status-ok-border); color: var(--status-ok); background: var(--status-ok-bg); }
.backend-alert { border: 1px solid var(--status-warn-border); color: var(--status-warn); background: var(--status-warn-bg); }
.control-row, .drill-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 10px; }
.drill-bar { padding-top: 12px; border-top: 1px solid var(--border-subtle); }
.drill-label { font-size: var(--text-aux); font-weight: 600; color: var(--text-secondary); }
.details-panel { padding: 12px 16px; border-radius: var(--radius-input); background: var(--surface-chrome); border: 1px solid var(--border-subtle); display: grid; gap: 8px; font-size: var(--text-aux); overflow-wrap: anywhere; }
.fail-list { margin: 6px 0 0; padding-inline-start: 20px; }

@media (max-width: 1080px) {
  .production-view { flex: 0 0 auto; }
  .sunny-console { flex: 0 0 auto; }
  .telemetry-deck { grid-template-columns: 1fr; }
  .workspace-grid { flex: 0 0 auto; min-height: 0; max-height: none; grid-template-columns: 1fr; }
  .preflight-lamps { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .reel-grid { flex: 0 0 auto; max-height: 256px; }
  .log-body { flex: 0 0 auto; max-height: 320px; }
  .reel-legend { margin-top: 0; }
}

@media (max-width: 680px) {
  .optical-pipeline { grid-template-columns: repeat(2, minmax(0, 1fr)); }
  .preflight-lamps { grid-template-columns: 1fr; }
  .telemetry-left { flex-direction: column; align-items: flex-start; }
}
</style>
