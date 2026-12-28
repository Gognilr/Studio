<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useProductionStore } from '../stores/production';
import { useImportSessionStore } from '../stores/session';
import { useEditorStore } from '../stores/editor';
import { exportJobDiagnostics, manageClipCache, listSpeechReviews,playSpeechReview,decideSpeechReview,type SpeechReviewItem,type SpeechReviewPlayback,type ProductionLock } from '../ipc/client';

import { displayStage, displayLogStage, displayStatus, unitStateText } from '../productionDisplay';
import { diagnosticSummary, jobClock, phaseEstimate } from '../productionMetrics';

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
const stageEta = computed(() => phaseEstimate(prod.eventLog,prod.priorTimings));
let elapsedTimer: ReturnType<typeof setInterval> | undefined;

function formatElapsed(sec: number): string {
  const s = Math.max(0, Math.floor(sec));
  const m = Math.floor(s / 60);
  const r = s % 60;
  return `${String(m).padStart(2, '0')}:${String(r).padStart(2, '0')}`;
}

function updateElapsed() {
  if (!prod.isDemo && typeof prod.startedAtMs === 'number') {
    elapsedSec.value = Math.max(0, Math.floor(jobClock(prod.eventLog, Date.now()) / 1000));
  }
}

watch(
  () => [prod.state, prod.startedAtMs, prod.isDemo,prod.lastSeq],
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

// Exact production-failure audio, never an audition or the final review.
const speechItems=ref<SpeechReviewItem[]>([]);
const speechPlayback=ref<SpeechReviewPlayback|null>(null);
const speechHeard=ref(false);
const speechRanges=ref<[number,number][]>([]);
function checkPlayed(event:Event){
  const a=event.currentTarget as HTMLAudioElement,p=speechPlayback.value;
  if(!p||a.dataset.ticket!==p.ticket)return;
  speechRanges.value=[];speechHeard.value=false;
  if(a.error||a.muted||a.volume===0||a.playbackRate!==1){
    speechPlayback.value=null;speechConfirmed.value=false;speechMessage.value='请重新加载原句，并用正常音量和原速复听。';return;
  }
  if(!Number.isFinite(a.duration)||a.duration<=0||Math.abs(a.duration-p.item.seconds)>.001)return;
  // The media decoder supplies played ranges; currentTime and wall time are not coverage.
  const r=a.played, end=Math.round(a.duration*1000);
  if(r.length<1||r.length>128||end<1)return;
  let through=0;const spans:[number,number][]=[];
  for(let i=0;i<r.length;i++){
    const lo=Math.round(r.start(i)*1000),hi=Math.round(r.end(i)*1000);
    if(!Number.isSafeInteger(lo)||!Number.isSafeInteger(hi)||lo<0||lo>through||hi<=lo||hi>end)return;
    through=Math.max(through,hi);spans.push([lo,hi]);
  }
  speechHeard.value=through===end;
  if(speechHeard.value)speechRanges.value=spans;
}
const speechConfirmed=ref(false);
const speechBusy=ref(false);
const speechMessage=ref('');
let speechEpoch=0;
let diagnosticTimeout:ReturnType<typeof setTimeout>|undefined;
const speechLock=():ProductionLock=>({project_id:editor.projectId,base_revision:editor.activeRevision,draft_seq:editor.draftSeq});
const mayReviewSpeech=computed(()=>!prod.isDemo&&!prod.isActiveJob&&!editor.hasUnsavedChanges&&!editor.readOnly&&!!editor.projectId&&session.canSynthesizeVoice);
const sameSpeechContext=(e:number,l:ProductionLock)=>e===speechEpoch&&mayReviewSpeech.value&&l.project_id===editor.projectId&&l.base_revision===editor.activeRevision&&l.draft_seq===editor.draftSeq;
function clearSpeech(){if(diagnosticTimeout!==undefined){clearTimeout(diagnosticTimeout);diagnosticTimeout=undefined;}speechEpoch++;speechItems.value=[];speechPlayback.value=null;speechHeard.value=false;speechConfirmed.value=false;speechBusy.value=false;speechMessage.value='';}
watch(()=>[editor.projectId,editor.activeRevision,editor.draftSeq,editor.hasUnsavedChanges,editor.readOnly,session.selectedSpeaker?.id,session.selectedSpeaker?.speakerRev,session.canSynthesizeVoice,prod.isActiveJob],clearSpeech);
onBeforeUnmount(clearSpeech);
async function refreshSpeech(){
  if(!mayReviewSpeech.value)return;
  clearSpeech();const e=speechEpoch,l=speechLock();speechBusy.value=true;
  try {const r=await listSpeechReviews(l);if(!sameSpeechContext(e,l))return;
    if(!r.ok)throw new Error(r.error.message);
    if(r.revision!==l.base_revision||r.draft_seq!==l.draft_seq)throw new Error("疑音回执版本已变化。");
    speechItems.value=r.data;
    if(!r.data.length)speechMessage.value='当前活跃授权与保存版本没有待复听的正式疑音。';
  } catch(err){if(sameSpeechContext(e,l))speechMessage.value=err instanceof Error?err.message:'无法取得正式疑音。';}
  finally {if(e===speechEpoch)speechBusy.value=false;}
}
async function loadSpeech(item:SpeechReviewItem){
  if(!mayReviewSpeech.value||speechBusy.value)return;const e=++speechEpoch,l=speechLock();speechPlayback.value=null;speechHeard.value=false;speechConfirmed.value=false;speechBusy.value=true;speechMessage.value='';
  try {const r=await playSpeechReview(l,item);if(!sameSpeechContext(e,l))return;
    if(!r.ok)throw new Error(r.error.message);
    if(r.revision!==l.base_revision||r.draft_seq!==l.draft_seq)throw new Error("疑音回执版本已变化。");
    if(r.data.item.review_id!==item.review_id||r.data.item.segment_id!==item.segment_id||r.data.item.wav_sha!==item.wav_sha||!r.data.audio_data_url.startsWith('data:audio/wav;base64,UklGR'))throw new Error('疑音回放身份已变化。');
    speechPlayback.value=r.data;
    if(r.data.item.decision==='diagnostic'){
      const expiry=r.data.item.diagnostic_expires_ms;
      if(typeof expiry!=='number'||!Number.isFinite(expiry)||expiry<=Date.now()){clearSpeech();speechMessage.value='诊断复听已过期，请重新制作。';return;}
      if(diagnosticTimeout!==undefined)clearTimeout(diagnosticTimeout);
      diagnosticTimeout=setTimeout(()=>{clearSpeech();speechMessage.value='诊断复听已过期，请重新制作。';},Math.min(600000,expiry-Date.now()));
    }
  }catch(err){if(sameSpeechContext(e,l))speechMessage.value=err instanceof Error?err.message:'无法播放正式疑音。';}
  finally{if(e===speechEpoch)speechBusy.value=false;}
}
async function discardDiagnostic(){
 const p=speechPlayback.value;if(!p||p.item.decision!=='diagnostic'||!mayReviewSpeech.value||speechBusy.value)return;
 const e=++speechEpoch,l=speechLock();speechBusy.value=true;
 try{const r=await decideSpeechReview(l,p.item,'',false,false,[]);if(!sameSpeechContext(e,l))return;
 if(!r.ok)throw new Error(r.error.message);speechPlayback.value=null;speechItems.value=speechItems.value.filter(x=>x.review_id!==p.item.review_id);speechMessage.value='已删除本次诊断音频，机检失败仍保留。';
 }catch(err){if(sameSpeechContext(e,l))speechMessage.value=String(err);}
 finally{if(sameSpeechContext(e,l))speechBusy.value=false;}
}
async function markSpeech(accepted:boolean){
  const p=speechPlayback.value;if(!p||p.item.decision==='diagnostic'||!speechHeard.value||!speechConfirmed.value||speechBusy.value||!mayReviewSpeech.value)return;
  const e=speechEpoch,l=speechLock();speechBusy.value=true;
  try{const r=await decideSpeechReview(l,p.item,p.ticket,accepted,speechConfirmed.value,speechRanges.value);if(!sameSpeechContext(e,l))return;
    if(!r.ok)throw new Error(r.error.message);
    if(r.revision!==l.base_revision||r.draft_seq!==l.draft_seq)throw new Error("疑音回执版本已变化。");
    await refreshSpeech();
    if(l.project_id!==editor.projectId||l.base_revision!==editor.activeRevision||l.draft_seq!==editor.draftSeq)return;
    speechMessage.value=accepted?'已记录当前正式句的人工接受；不是机器或全课签收。可点击从断点续做。':'已记录拒绝。请修正该段并保存，不会使用此音频。';
  }catch(err){if(sameSpeechContext(e,l))speechMessage.value=err instanceof Error?err.message:'疑音判定未记录。';}
  finally{if(e===speechEpoch)speechBusy.value=false;}
}
const nativeStateLabel = computed(() => ({
  idle: session.canProduceVoice ? '待制作' : '待取得制作用途授权',
  checking: '准备中',
  blocked: prod.unresolvedJob ? (prod.materialChanged ? '材料已改变' : '任务待重连') : '待处理',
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
  const speakerOk = session.canProduceVoice;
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
      title: '讲师制作用途授权',
      value: speakerOk
        ? `${session.selectedSpeaker?.name ?? '已授权'} · 原声`
        : session.productionPermissionHint,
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

const hasPreflightBlocker = computed(() => toneConflicts.value.length > 0 || (prod.state === 'idle' && !session.canProduceVoice));

const safeEventLog = computed(() => (Array.isArray(prod.eventLog) ? prod.eventLog : []));

const stageIndex = computed(() => {
  const stageKey = prod.currentStageKey ?? 'preflight';
  if (prod.canReview) return 4;
  if (prod.state === 'blocked' && stageKey === 'preflight') return 0;
  if (stageKey === 'voice') return 1;
  if (stageKey === 'render' || stageKey === 'mux') return 2;
  if (stageKey === 'qc' || stageKey === 'completion') return 3;
  return 0;
});

const pipelineDefs = computed(() => [
  { idx: 0, label: '制作前检查', sub: '授权 · 版本 · 语气' },
  { idx: 1, label: '语音与对齐', sub: '配音与字幕对齐' },
  { idx: 2, label: '视频合成', sub: '合成画面与字幕' },
  { idx: 3, label: '机器质检', sub: '回执与时长核验' },
]);

function pipelineState(idx: number): 'done' | 'active' | 'blocked' | 'pending' {
  if (prod.canReview) return 'done';
  if ((prod.state === 'blocked' || hasPreflightBlocker.value) && idx === stageIndex.value) return 'blocked';
  if (stageIndex.value > idx) return 'done';
  if (stageIndex.value === idx && (prod.state === 'running' || prod.state === 'checking' || prod.state === 'paused' || prod.state === 'pausing')) return 'active';
  return 'pending';
}

const failedUnit = computed(() => [...safeEventLog.value].reverse().find(ev => ev.status === 'failed')?.unit_id ?? null);
const errorUnitId = computed(() => editor.units.some(u => u.id === failedUnit.value) ? failedUnit.value : null);

function unitStatus(unitId: string, index: number): 'done' | 'running' | 'queued' | 'error' {
  const unit = editor.units[index];
  if (unit && unit.reference !== 'neutral') return 'error';
  if (errorUnitId.value === unitId && prod.state === 'blocked') return 'error';
  if (prod.canReview) return 'done';
  const observed = [...safeEventLog.value].reverse().find(e => e.stage === prod.currentStageKey && e.unit_id === unitId);
  if (observed?.event === 'unit_computed' || observed?.event === 'unit_reused') return 'done';
  if (prod.activeJobId && prod.currentUnitLabel === unitId && ['running', 'paused', 'pausing', 'checking'].includes(prod.state)) {
    return 'running';
  }
  // An ordinal is not proof that this particular unit finished.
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

const revokedVoice=ref(false);
const retention=ref<number|null>(null), cleanupTicket=ref<string|null>(null), cleanupNote=ref(''),cleanupBusy=ref(false);
let cleanupEpoch=0;
watch(()=>[editor.projectId,editor.activeRevision,editor.draftSeq,retention.value,revokedVoice.value,prod.isActiveJob],()=>{cleanupEpoch++;cleanupTicket.value=null;cleanupNote.value='';cleanupBusy.value=false;});
async function handleCleanup(commit:boolean) {
  if(cleanupBusy.value||!retention.value||prod.isActiveJob||!editor.projectId||editor.readOnly||editor.hasUnsavedChanges||commit&&!cleanupTicket.value)return;
  const epoch=++cleanupEpoch;cleanupBusy.value=true;
  try{
    const r=await manageClipCache(speechLock(),retention.value,commit?cleanupTicket.value:null,revokedVoice.value);
    if(epoch!==cleanupEpoch)return;
    cleanupTicket.value=null;
    if(!r.ok)throw new Error(r.error.message);
    const v=r.data.receipt;cleanupTicket.value=r.data.ticket;
    cleanupNote.value=commit?`已清理 ${v.removed} 件（${v.removed_bytes} 字节），失败 ${v.failed} 件。`:`可清理 ${v.eligible} 件（${v.bytes} 字节）；保留 ${v.protected} 项。尚未删除。`;
  }catch(e){if(epoch===cleanupEpoch){cleanupTicket.value=null;cleanupNote.value=e instanceof Error?e.message:'未完成，请重新预览。';}}
  finally{if(epoch===cleanupEpoch)cleanupBusy.value=false;}
}
function eventTitle(code:string):string {
  const label:Record<string,string>={production_queued:'任务已入队',processing_unit:'处理当前工作项',paused_at_boundary:'已在安全边界暂停',unit_reused:'本段已校验并复用',unit_computed:'本段重新制作完成',ready_for_primary_review:'候选已保存，待人工复核',ready_session_only_checkpoint_failed:'本次可用，检查点未保存',PRODUCTION_INTERRUPTED:'上次进程已中断',SPEECH_REVIEW_REQUIRED:'本句需要人工复听',DISK_SPACE_UNAVAILABLE:'磁盘空间不可用',MEDIA_TOOL_TIMEOUT:'本机工具超时',MEDIA_TOOL_OUTPUT_LIMIT:'工具输出超出限额',MEDIA_TOOL_NONZERO:'本机工具返回失败',MEDIA_TOOL_LAUNCH_FAILED:'本机工具未能启动',MEDIA_TOOL_IO_FAILED:'本机工具或管道读写失败',MEDIA_TOOL_RECEIPT_MISSING:'本机工具没有生成当前回执',MEDIA_TOOL_BUSY:'本机工具正忙',MACHINE_CHECK_FAILED:'机器检查失败',PRODUCTION_STEP_FAILED:'本阶段失败'};
  return Object.hasOwn(label,code) ? label[code]! : '未识别的事件';
}

const exportNote=ref(''),diagnosticBusy=ref(false);
async function saveDiagnostic(){
  const job=prod.activeJobId;if(!job||diagnosticBusy.value)return;diagnosticBusy.value=true;
  try{const r=await exportJobDiagnostics(speechLock(),job);if(job!==prod.activeJobId)return;
    exportNote.value=r.ok?(r.data?'已写入脱敏诊断包。':'已取消，没有写入。'):'未写入诊断包，可重新选择目录。';
  }catch{if(job===prod.activeJobId)exportNote.value='导出失败，原任务未改变。';}finally{diagnosticBusy.value=false;}
}
async function copyDiagnostics() {
  // A support export is not a transcript: never include backend strings, source IDs or paths.
  const summary = diagnosticSummary(safeEventLog.value);
  try {
    await navigator.clipboard.writeText(summary);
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
          <div class="telemetry-meta">
            <div class="meta-pills">
              <span class="status-pill" :class="prod.canReview ? 'ok' : (prod.state === 'blocked' || hasPreflightBlocker ? 'block' : 'demo')">{{ nativeStateLabel }}</span>
              <span v-if="editor.projectId" class="meta-chip tabular-nums">R{{ editor.activeRevision }} · 草稿 #{{ editor.draftSeq }}</span>
            </div>
            <h1 id="prod-title" class="step-title">{{ displayStage(prod.currentStage) }}</h1>
            <p class="prod-sub">真实制作 · 仅显示本机当前讲稿版本的任务事件与机检回执。</p>
            <div class="meta-stats tabular-nums">
              <span>耗时 <strong>{{ formatElapsed(elapsedSec) }}</strong></span>
              <span v-if="prod.unresolvedJob && prod.state==='blocked'">等待核取原任务状态，暂不估时</span>
              <span v-else-if="prod.activeJobId">本阶段剩余：{{ stageEta ? formatElapsed(stageEta.remaining/1000) + (stageEta.mode === 'unit_reused' ? '（按最近缓存段估算）' : '（按最近新制段估算）') : '估算中' }}</span>
              <span>事件 <strong>#{{ prod.lastSeq }}</strong></span>
              <span v-if="prod.totalCount !== null">本阶段 <strong>{{ prod.doneCount }}/{{ prod.totalCount }}</strong></span><span v-else>本阶段总量待确定</span>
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
                  {{ { done: '已完成', blocked: '需处理', active: nativeStateLabel, pending: '待处理' }[pipelineState(p.idx)] }}
                </span>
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
            <div :class="{ 'progress-track': progressPercent !== null }" role="progressbar" aria-label="本阶段制作进度" :aria-valuetext="progressPercent === null ? `已完成 ${prod.doneCount} 段，总量未知` : undefined" :aria-valuenow="progressPercent ?? undefined" aria-valuemin="0" aria-valuemax="100">
              <div v-if="progressPercent !== null" class="progress-fill" :style="{ width: `${progressPercent}%` }" />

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
            <button v-if="prod.unresolvedJob && (prod.activeJobId || prod.otherOwner)" type="button" class="btn-ghost" :disabled="prod.nativeControlPending" @click="prod.requestNativeControl('cancel')">{{ prod.otherOwner ? '取消本课原任务' : '取消后续制作' }}</button>
            <button v-if="prod.unresolvedJob && prod.state === 'blocked'" type="button" class="btn-secondary" :disabled="prod.nativeBusy || prod.nativeControlPending" @click="prod.refreshNativeJob()">重新核取任务事件</button>
            <button v-if="prod.nativeSucceeded && !prod.canReview" type="button" class="btn-secondary" :disabled="prod.nativeBusy" @click="prod.verifyNativeCandidate()">重新机检</button>
            <button v-if="!session.canProduceVoice && !prod.isActiveJob" type="button" class="btn-secondary" @click="emit('openSpeaker', $event.currentTarget as HTMLElement)">改选或登记具备制作用途的讲师</button>
          </div>
          <details v-if="editor.projectId && !editor.readOnly" class="cache-maintenance">
            <summary>管理本课临时缓存</summary><p>只处理已核验、可重新生成的片段副本。历史成片、交付、未知文件和引用材料不动。</p>
            <label>清理范围 <select v-model="revokedVoice"><option :value="false">临时视频副本</option><option :value="true">本次已撤权的语音副本</option></select></label>
            <p v-if="revokedVoice">仅处理仍能证明已撤权且属于本课的缓存副本。旧版、无法证明来源与已导出的内容保留；撤权禁用立即生效，不依赖清理。</p>
            <label>保留期 <select v-model.number="retention"><option :value="null">未设置，不清理</option><option :value="7">7 天</option><option :value="30">30 天</option><option :value="90">90 天</option></select></label>
            <button type="button" :disabled="!retention||cleanupBusy||prod.isActiveJob||editor.hasUnsavedChanges" @click="handleCleanup(false)">预览可清理范围</button>
            <button v-if="cleanupTicket" type="button" :disabled="cleanupBusy" @click="handleCleanup(true)">清理已预览的缓存</button><p role="status">{{ cleanupNote }}</p>
          </details>
          <section v-if="mayReviewSpeech" class="speech-review-panel" aria-label="正式疑音人工复听" style="border-top:1px solid var(--line,#dce3eb);padding:14px 0">
            <button type="button" class="btn-secondary" :disabled="speechBusy" @click="refreshSpeech">查看正式疑音复听</button>
            <p v-if="speechMessage" role="status">{{ speechMessage }}</p>
            <div v-for="item in speechItems" :key="item.review_id+item.segment_id" style="margin:12px 0">
              <strong>第 {{ item.page }} 页 · {{ item.unit_id }} / {{ item.segment_id }}</strong>
              <p>原稿：{{ item.source }}</p><p>实际送读：{{ item.spoken }}</p><p>机器原转写：{{ item.recognized }}</p>
              <p>{{ item.machine_reason }}；{{ item.decision==='diagnostic'?'仅诊断，禁止签收':item.decision==='pending'?'待人工复听':item.decision==='accepted'?'人工接受（非机器通过）':'人工拒绝' }}<span v-if="item.reviewer"> · {{ item.reviewer }}</span></p>
              <details><summary>查看原始证据身份</summary><p>原始 WAV SHA-256：<code style="overflow-wrap:anywhere">{{ item.wav_sha }}</code></p><p>句级 SRT SHA-256：<code style="overflow-wrap:anywhere">{{ item.srt_sha }}</code></p><p>原机器回执 SHA-256：<code style="overflow-wrap:anywhere">{{ item.machine_receipt_sha }}</code></p></details>
              <button v-if="item.decision==='pending'||item.decision==='diagnostic'" type="button" class="btn-secondary" :disabled="speechBusy" @click="loadSpeech(item)">加载原始正式句音频</button>
            </div>
            <div v-if="speechPlayback">
              <p>正式失败 WAV · {{ speechPlayback.item.seconds.toFixed(2) }} 秒</p>
              <audio :key="speechPlayback.ticket" :src="speechPlayback.audio_data_url" controls preload="metadata" aria-label="原始正式疑音"  :data-ticket="speechPlayback.ticket" @ended="checkPlayed" @timeupdate="checkPlayed" @pause="checkPlayed" @seeked="checkPlayed" @volumechange="checkPlayed" @ratechange="checkPlayed" @error="checkPlayed" @play="speechConfirmed=false" />
              <p v-if="speechPlayback.item.decision==='diagnostic'">仅诊断，不得作为已核对或交付凭证。十分钟内可回放，请修订原稿或读法后重新保存制作。</p>
              <button v-if="speechPlayback.item.decision==='diagnostic'" type="button" class="btn-secondary" @click="discardDiagnostic">删除本次诊断音频</button>
              <template v-else><label><input type="checkbox" v-model="speechConfirmed" :disabled="!speechHeard||speechBusy" /> 我已完整复听此原始正式句，并结合原稿与课程上下文确认实际读法。同音字不能只靠听觉区分；此判定不代表机器或全课通过。</label>
              <div class="control-row">
                <button type="button" class="btn-primary" :disabled="speechBusy||!speechHeard||!speechConfirmed" @click="markSpeech(true)">接受此句（人工）</button>
                <button type="button" class="btn-secondary" :disabled="speechBusy||!speechHeard||!speechConfirmed" @click="markSpeech(false)">拒绝此句</button>
              </div></template>
            </div>
            <button v-if="speechItems.length&&speechItems.every(x=>x.decision==='accepted')&&prod.canStartNative" type="button" class="btn-primary" :disabled="speechBusy" @click="prod.startBackendJob()">从已复核断点续做</button>
          </section>


          <p v-if="prod.lastPreservedNote" class="preserved-box" role="status">{{ prod.lastPreservedNote }}</p>
          <button v-if="prod.nativeSucceeded && prod.lastPreservedNote?.includes('检查点未保存')" type="button" class="btn-secondary" :disabled="prod.nativeBusy" @click="prod.retryCheckpoint()">补存当前候选</button>
          <p v-if="prod.nativeBusy" class="status-note" role="status">正在等待本机核验回执…</p>
          <div v-if="prod.lastBackendError" class="backend-alert" role="alert">
            <span>{{ prod.lastBackendError }}</span>
            <button v-if="errorUnitId" type="button" class="alert-jump-btn" @click="jumpToUnit(errorUnitId)">跳转修改 {{ errorUnitId }}</button>
          </div>
          <p v-if="!session.canProduceVoice" class="muted">{{ session.productionPermissionHint }}。选声不会改变讲稿；旧片回放不代表允许重新制作。</p>
          <p v-if="prod.canReview" class="ok-note">机检通过仅表示候选符合机器检查条件，须进行完整人工复核才可导出。</p>
          <div v-if="prod.showCloseGuard" role="alert" class="backend-alert">
            <span>尚未确认原任务结束，不能离开。请核取任务状态，或取消后等待终态。</span>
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
              <h2 class="panel-title">全课语段（{{ reelCounts.all }}）</h2>
              <p class="panel-sub">选择语段查看原句；可按状态突出显示，其他语段仍可选择。</p>
            </div>
            <div class="reel-filters" role="group" aria-label="按状态突出显示语段">
              <button type="button" class="flt-btn" :class="{ active: reelFilter === 'all' }" :aria-pressed="reelFilter === 'all'" @click="reelFilter = 'all'">全部 {{ reelCounts.all }}</button>
              <button type="button" class="flt-btn" :class="{ active: reelFilter === 'running' }" :aria-pressed="reelFilter === 'running'" @click="reelFilter = 'running'">处理中 {{ reelCounts.running }}</button>
              <button type="button" class="flt-btn" :class="{ active: reelFilter === 'done' }" :aria-pressed="reelFilter === 'done'" @click="reelFilter = 'done'">完成 {{ reelCounts.done }}</button>
              <button type="button" class="flt-btn" :class="{ active: reelFilter === 'error' }" :aria-pressed="reelFilter === 'error'" @click="reelFilter = 'error'">需处理 {{ reelCounts.error }}</button>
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
              :aria-pressed="inspectedItem?.unit.id === item.unit.id"
              :title="`第 ${item.unit.page} 页 · ${item.unit.id}（${item.unit.reference}）`"
              @click="selectedUnitId = item.unit.id"
            >
              <span class="cell-id">{{ item.shortId }}</span>
              <span class="cell-page">第{{ item.unit.page }}页</span><span class="cell-state">{{ unitStateText[item.status] }}</span>
            </button>
          </div>
          <p v-else class="muted">当前项目暂无语段。</p>

          <div class="reel-legend">
            <span><i class="lg-dot is-done" />已完成</span>
            <span><i class="lg-dot is-running" />处理中</span>
            <span><i class="lg-dot is-queued" />排队中</span>
            <span><i class="lg-dot is-error" />需处理</span>

          </div>

          <div v-if="inspectedItem" class="unit-inspector">
            <div class="inspector-main">
              <div class="inspector-meta tabular-nums">
                <strong>P{{ inspectedItem.unit.page }} · {{ inspectedItem.unit.id }}</strong>
                <span class="insp-status" :class="`is-${inspectedItem.status}`">
                  {{ unitStateText[inspectedItem.status] }}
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
            <span role="status">{{ exportNote }}</span>
            <button v-if="prod.activeJobId" type="button" class="btn-secondary compact" :disabled="diagnosticBusy" @click="saveDiagnostic">导出脱敏诊断包</button>
            <button type="button" class="btn-secondary compact" @click="copyDiagnostics">
              {{ copiedTip ? '已复制摘要' : '复制诊断摘要' }}
            </button>
          </div>
          <div v-if="logsOpen" class="log-body" :class="{ 'is-empty': safeEventLog.length === 0 }">
            <div v-if="safeEventLog.length === 0" class="log-empty">
              暂无已接收的本机任务事件。点击「开始全课制作」后，此处将显示实际制作记录。
            </div>
            <div v-for="ev in safeEventLog.slice(-200)" :key="ev.seq" class="log-row tabular-nums">
              <span class="log-dot" :class="formatLogStatusClass(ev.status)" />
              <div class="log-content">
                <span class="log-seq">#{{ String(ev.seq).padStart(2, '0') }}</span>
                <span class="log-stage" :class="formatLogStatusClass(ev.status)">{{ displayLogStage(ev.stage) }} · {{ displayStatus(ev.status) }}</span>
                <span v-if="ev.unit_id" class="log-unit">{{ ev.unit_id }}</span>
                <span class="log-msg">{{ eventTitle(ev.event) }}</span>
              </div>
            </div>
          </div>
          <div class="log-foot">
            <span>仅列出本机收到的任务记录</span>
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

.sunny-console { flex:1 0 auto; display:flex; flex-direction:column; gap:16px; padding:2px; }

.glass-panel { background:var(--surface-panel); border:1px solid var(--border-subtle); }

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
  border-radius:4px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
  color: var(--text-secondary);
  display: grid;
  gap: 7px;
}

.pipe-node.is-done { border-inline-start:3px solid var(--status-ok); color:var(--status-ok); }
.pipe-node.is-active { border-inline-start:3px solid var(--status-running); color:var(--status-running); }
.pipe-node.is-blocked { border-inline-start:3px solid var(--status-block); color:var(--status-block); }

.pipe-node-top {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  font-size: 12px;
  font-weight: 700;
}

.pipe-badge { font-weight:600; font-size:12px; color:inherit; }

.pipe-node.is-done .pipe-badge { color:inherit; }
.pipe-node.is-active .pipe-badge { color:inherit; }
.pipe-node.is-blocked .pipe-badge { color:inherit; }

.pipe-bar-track {
  height: 5px;
  border-radius: 999px;
  background: var(--surface-track);
  overflow: hidden;
}

.pipe-bar-fill {
  height: 100%;
  width: 100%;
  background: var(--surface-track);
}
.pipe-node.is-done .pipe-bar-fill { background: #10b981; }
.pipe-node.is-blocked .pipe-bar-fill { background: #f43f5e; }
.pipe-node.is-active .pipe-bar-fill {
  background:var(--surface-track);
  background-size: 200% 100%;
  animation: pipeShift 1.5s linear infinite;
}

@keyframes pipeShift {
  from { background-position: 0% 0%; }
  to { background-position: 200% 0%; }
}

.pipe-sub { font-size:12px; color:var(--text-secondary); }

/* Pre-flight Lamps & Conflict Bridge */
.preflight-section { display: grid; gap: 12px; }

.preflight-lamps {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
}

.lamp-card {
  padding: 10px 12px;
  border-radius:4px;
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
.lamp-dot.is-ok { background: #10b981;  }
.lamp-dot.is-bad { background: #e11d48;  }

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
  color:var(--status-ok);
  white-space: nowrap;
}
.lamp-card.is-bad .lamp-val { color:var(--status-block); font-weight: 700; }

.conflict-bridge {
  padding: 16px 18px;
  border-radius:4px;
  background:var(--surface-track);
  border: 1px solid #fda4af;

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
  color:var(--status-block);
  font-size: 14px;
}

.conflict-tag {
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 700;
  background: #ffe4e6;
  color:var(--status-block);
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
  border-radius:4px;
  background: #ffffff;
  border: 1px solid #fda4af;
  color:var(--status-block);
  font-weight: 600;
  text-decoration: line-through;
}
.map-arrow { color:var(--text-secondary); font-weight: 700; }
.map-ok {
  padding: 3px 10px;
  border-radius:4px;
  background: #ecfdf5;
  border: 1px solid #6ee7b7;
  color:var(--status-ok);
  font-weight: 600;
}

.conflict-desc {
  margin: 0;
  font-size: 12px;
  color:var(--status-block);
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
  border-radius:4px;
  background: #e11d48;
  color:var(--accent-primary-ink);
  font-size: 12px;
  font-weight: 700;

}
.btn-fix-rose:hover:not(:disabled) { background: #be123c; }
.btn-fix-rose.compact { min-height: 32px; padding: 0 10px; }

.btn-outline-rose {
  min-height: 38px;
  padding: 0 12px;
  border-radius:4px;
  border: 1px solid #fda4af;
  background: #fff;
  color:var(--status-block);
  font-size: 12px;
  font-weight: 600;
}
.btn-outline-rose:hover:not(:disabled) { background: #fff1f2; }

.alert-jump-btn {
  padding: 3px 9px;
  border-radius: 6px;
  border: 1px solid #f59e0b;
  background: #fff;
  color:var(--text-secondary);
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
  border-radius:4px;
  border: 1px solid var(--border-subtle);
  background: #fff;
  color: var(--text-secondary);
  font-size: 12px;
  font-weight: 500;
}

.flt-btn.active { background:var(--accent-soft); border-color:var(--accent-primary); color:var(--accent-primary-hover); font-weight:700; }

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
  border-radius:4px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
  color:var(--text-secondary);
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
.reel-cell.is-done { background:var(--surface-panel); border-color:var(--status-ok); color:var(--status-ok); }
.reel-cell.is-running { background:var(--surface-panel); border-color:var(--status-running); color:var(--status-running); }
.reel-cell.is-error { background:var(--surface-panel); border-color:var(--status-block); color:var(--status-block); }
.reel-cell.selected { outline:2px solid var(--accent-primary); outline-offset:-2px; background:var(--accent-soft); }
.reel-cell.dimmed { background:var(--surface-track); border-style:dashed; border-color:var(--border-control); color:var(--text-secondary); }

.cell-id { font-weight: 700; line-height: 1.1; }
.cell-state, .cell-page { font-size: 12px; line-height: 1.1; }

.reel-legend {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 14px;
  margin-top: auto;
  padding-top: 8px;
  border-top: 1px solid var(--border-subtle);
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
.lg-dot.is-queued { background: var(--surface-track); border: 1px solid var(--border-subtle); }
.lg-dot.is-error { background: #f43f5e; }
.lg-tip { margin-left: auto; font-size: 11px; }

.unit-inspector {
  padding: 12px;
  border-radius:4px;
  background: var(--surface-track);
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
.insp-status.is-done { color:var(--status-ok); }
.insp-status.is-running { color:var(--text-secondary); }
.insp-status.is-error { color:var(--status-block); }
.insp-status.is-queued { color: var(--text-secondary); }
.insp-extra { color: var(--text-secondary); }

.inspector-text {
  color:var(--text-secondary);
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
  border-bottom: 1px solid var(--border-subtle);
  background: var(--surface-track);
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
  color:var(--text-secondary);
  transition: transform 150ms ease;
}
.log-chevron.closed { transform: rotate(-90deg); }

.log-badge {
  padding: 1px 7px;
  border-radius: 999px;
  background: var(--surface-track);
  border: 1px solid #bae6fd;
  color:var(--text-secondary);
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
  background:var(--surface-track);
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
  border-radius:4px;
  background: #fff;
  border: 1px solid var(--border-subtle);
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

.log-seq { color:var(--text-secondary); }
.log-stage {
  padding: 1px 6px;
  border-radius: 5px;
  font-size: 11px;
  font-weight: 700;
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
  color:var(--text-secondary);
}
.log-stage.is-ok { background: #d1fae5; border-color: #6ee7b7; color:var(--status-ok); }
.log-stage.is-err { background: #ffe4e6; border-color: #fda4af; color:var(--status-block); }
.log-unit { color:var(--text-secondary); font-weight: 700; }
.log-msg { color:var(--text-secondary); }

.log-foot {
  padding: 9px 14px;
  border-top: 1px solid var(--border-subtle);
  background: var(--surface-track);
  font-size: 12px;
  color: var(--text-secondary);
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}
.log-safe { color:var(--status-ok); font-weight: 600; }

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
.sunny-console button:focus-visible { outline:2px solid var(--focus-ring); outline-offset:2px; }
.sunny-console .progress-fill, .sunny-console .btn-primary, .sunny-console .btn-fix-rose { background:var(--accent-primary); color:white; box-shadow:none; }
.sunny-console .btn-outline-rose { color:var(--status-block); background:var(--surface-panel); }
.sunny-console .reel-cell.selected { background:var(--accent-soft); }
.sunny-console .pipe-node-top { flex-wrap:wrap; }
</style>
