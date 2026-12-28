import { acceptHMRUpdate, defineStore } from 'pinia';
import { computed, ref, watch } from 'vue';
import { useEditorStore } from './editor';
import { useImportSessionStore } from './session';
import {
  createDemoReviewIssues,
  createDemoReviewScenes,
  type DemoReviewIssue,
  type DemoReviewScene,
} from '../fixtures/demoCourse';
import {
  fetchOwnedJobStatus, priorProductionTimings, retryProductionCheckpoint, fetchJobEvents, controlJob, runMachineQc, fetchMediaReview, openMediaCandidate, submitMediaReview, retryExportHistory, pickExportDir, deliverExportBundle,
  type MediaReviewInfo, type ExportDeliverResult,
  startJob, reconcileStart,
  type ProductionLock, type JobSnapshotResult,
} from '../ipc/client';
import type { JobEvent } from '../ipc/types';
import { usePreviewAudioStore } from './previewAudio';
import {matchesPublication,registered,signedInventory} from '../deliveryReceipt';
import {fetchProjectDeliveryHistory} from '../ipc/client';
import {contiguous} from '../productionMetrics';

export type ProductionRunState =
  | 'idle'
  | 'checking'
  | 'blocked'
  | 'running'
  | 'pausing'
  | 'paused'
  | 'interrupted'
  | 'low_disk'
  | 'cancelled'
  | 'completed';

export interface ProductionFailureItem {
  id: string;
  page: number;
  unitId: string;
  reason: string;
  logAnchor: string;
}

export const useProductionStore = defineStore('production', () => {
  let projectEpoch = 0;
  const session = useImportSessionStore();
  const editor = useEditorStore();
  const demoProject = ref(false);
  const isDemo = computed(() => demoProject.value && session.demoMode);
  const activeJobId = ref<string | null>(null);
  const state = ref<ProductionRunState>('idle');
  const currentStage = ref('准备任务');
  const currentUnitLabel = ref('等待启动');
  const nextUnitLabel = ref('尚未排队');
  const doneCount = ref(0);
  const totalCount = ref<number | null>(null);
  const requiredFreeGb = ref(2.4);
  const backgroundMode = ref(false);
  const showCloseGuard = ref(false);
  const failures = ref<ProductionFailureItem[]>([]);
  const lastPreservedNote = ref<string | null>(null);
  const lastSeq = ref(0);
  const lastBackendError = ref<string | null>(null);
  const eventLog = ref<JobEvent[]>([]);
  let historyRequestedFor:string|null=null;
  const priorTimings = ref<Record<string,number[]>>({});
  async function loadTimings(epoch:number,lock:ProductionLock,job:string){
    try{const r=await priorProductionTimings(lock,job);
      if(!current(epoch,job) || !r.ok || !validAck(r,lock))return;
      const result:Record<string,number[]>={};
      for(const k of ['unit_computed','unit_reused']){
        const a=r.data?.[k];if(Array.isArray(a))result[k]=a.filter(n=>Number.isSafeInteger(n)&&n>0).slice(-20);
      }
      priorTimings.value=result;
    }catch{/* Missing history never blocks a real run nor supplies an estimate. */}
  }
  const currentStageKey = ref<'preflight' | 'voice' | 'render' | 'mux' | 'qc' | 'completion'>('preflight');
  const startedAtMs = ref<number | null>(null);

  // Review state (ZK-08)
  const issues = ref<DemoReviewIssue[]>([]);
  const scenes = ref<DemoReviewScene[]>([]);
  const activeReviewSeekMs = ref<number | null>(null);
  const staleReportInvalidated = ref(false);
  const demoRechecked = ref(false);
  const demoExportCompleted = ref(false);

  // Export state (ZK-08)
  const duplicateFileDetected = ref(false);
  const collisionStrategy = ref<'new_version' | 'rename' | 'overwrite'>('new_version');
  const exportUnconfirmed = ref(false);
  const exportCompleted = ref(false);
  const exportedFileName = ref('');
  const lastExportTargetDir = ref<string | null>(null);

  const nativeLock = ref<ProductionLock | null>(null);
  const nativeReceipt = ref<MediaReviewInfo | null>(null);
  const exportPlan=ref<{token:string;target:string;job:string;qc:string;name:string}|null>(null);
  const nativeSceneChecks = ref<string[]>([]);
  const candidateOpened = ref(false);
  const nativeBusy = ref(false);
  const nativeSucceeded = ref(false);
  const nativeTerminal = ref(false);
  let lastNativeStatus = 'queued';
  const nativeControlPending = ref(false);
  const nativeExport = ref<ExportDeliverResult | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let pollingEpoch: number | null = null;
  const startPending = ref(false);
  const materialChanged = ref(false);
  const speakerAtStart = ref('');
  const voiceKey = () => JSON.stringify([session.selectedSpeaker?.id ?? null, session.selectedSpeaker?.speakerRev ?? null]);
  type StartIntent = {id:string;lock:ProductionLock;voice:string;stale:boolean};
  const intent=ref<StartIntent|null>(null);
  const otherOwner=ref<{lock:ProductionLock;job:string}|null>(null);
  const startKey=(i:StartIntent)=>'studio:production-start:v1:'+i.lock.project_id+':'+i.id;
  function persistIntent(i:StartIntent){localStorage.setItem(startKey(i),JSON.stringify(i));}
  function retireIntent(){
    const i=intent.value;if(i){try{localStorage.removeItem(startKey(i));}catch{/* Reopen rechecks the durable receipt. */}}
    intent.value=null;otherOwner.value=null;
  }
  watch(nativeTerminal,terminal=>{if(terminal)retireIntent();},{flush:'sync'});
  const unresolvedJob = computed(() => !!nativeLock.value && (!!activeJobId.value || !!intent.value) && !nativeTerminal.value);
  let initialSnapshot: JobSnapshotResult | undefined;
  const currentLock = computed(() => !materialChanged.value && voiceKey() === speakerAtStart.value && !!nativeLock.value && !session.demoMode &&
    !demoProject.value && !editor.hasUnsavedChanges && !editor.readOnly && !session.sourceMissing &&
    nativeLock.value.project_id === editor.projectId &&
    nativeLock.value.base_revision === editor.activeRevision && nativeLock.value.draft_seq === editor.draftSeq);
  function current(epoch: number, jobId?: string) {
    return epoch === projectEpoch && currentLock.value && (!jobId || activeJobId.value === jobId);
  }
  function validAck(reply: {revision?: number | null; draft_seq?: number | null}, lock: ProductionLock) {
    return reply.revision === lock.base_revision && reply.draft_seq === lock.draft_seq;
  }
  function invalidateNativeReview() {
    exportUnconfirmed.value=false;
    nativeReceipt.value = null;
    nativeSceneChecks.value = [];exportPlan.value=null;
    candidateOpened.value = false;
    nativeExport.value = null;
    exportCompleted.value = false;
    lastExportTargetDir.value = null;
  }
  const canAdoptNative = computed(() => !isDemo.value && !isActiveJob.value && (!activeJobId.value || nativeTerminal.value));
  const canStartNative = computed(() => canAdoptNative.value && session.canProduceVoice);
  function stopPolling() { if (timer !== undefined) clearTimeout(timer); timer = undefined; }
  watch(currentLock, (valid) => {
    if (!valid && nativeLock.value) {
      materialChanged.value = true;
      if(intent.value){intent.value.stale=true;try{persistIntent(intent.value);}catch{/* In-memory owner stays fenced. */}}
      stopPolling();
      invalidateNativeReview();
      nativeSucceeded.value = false;
      state.value = 'blocked';
      lastBackendError.value = '制作材料或讲师已改变，原任务不能用于签收。请核取原任务状态，或取消并等待终态。';
    }
  }, { flush: 'sync' });

  const isActiveJob = computed(
    () => state.value === 'running' || state.value === 'pausing' || (!isDemo.value && (startPending.value || unresolvedJob.value || ['checking','paused','interrupted','low_disk'].includes(state.value) || nativeBusy.value || nativeControlPending.value))
  );

  const sortedIssues = computed(() => {
    const order = { blocking: 0, audio: 1, visual: 2 } as const;
    return [...issues.value].sort((a, b) => order[a.severity] - order[b.severity]);
  });

  const unresolvedBlockingCount = computed(
    () => issues.value.filter((i) => i.hardFailure && !i.resolved).length
  );

  const reviewedSceneCount = computed(
    () => scenes.value.filter((s) => s.reviewed && !s.stale).length
  );

  // Simulation unlocks only a preview. The native renderer must issue an actual
  // scene manifest before any real project can enter review or claim a delivery.
  const canReview = computed(() => state.value === 'completed' && (isDemo.value || (currentLock.value && nativeSucceeded.value && !!nativeReceipt.value)));
  const canExportNative = computed(() => session.canDeliverVoice && !isDemo.value && canReview.value && signedInventory(nativeReceipt.value));
  const canSubmitNative = computed(() => session.canDeliverVoice && !isDemo.value && canReview.value && candidateOpened.value &&
    !!nativeReceipt.value && nativeSceneChecks.value.length === nativeReceipt.value.scene_ids.length &&
    nativeReceipt.value.scene_ids.every((id,i) => nativeSceneChecks.value[i] === id));
  const canPreviewDemo = computed(
    () => isDemo.value && canReview.value && demoRechecked.value && !staleReportInvalidated.value &&
      unresolvedBlockingCount.value === 0 && scenes.value.length > 0 &&
      new Set(scenes.value.map((s) => s.id)).size === scenes.value.length &&
      reviewedSceneCount.value === scenes.value.length
  );

  function schedulePoll(epoch: number, jobId: string) {
    stopPolling();
    timer = setTimeout(() => void pollJob(epoch, jobId), 1000);
  }

  async function pollJob(epoch: number, jobId: string, snapshot?: { last_seq: number; state: string; error_code: string | null }): Promise<boolean> {
    if (!current(epoch, jobId) || pollingEpoch === epoch) return false;
    pollingEpoch = epoch;
    const lock = nativeLock.value!;
    try {
      const expected = snapshot ?? initialSnapshot;
      const events = await fetchJobEvents(lock, jobId, lastSeq.value);
      if (!current(epoch, jobId)) return false;
      if (!events.ok) throw new Error(events.error.message);
      if(!validAck(events,lock)||!Array.isArray(events.data))throw new Error('本次事件回执与任务版本不一致。');
      let batch=contiguous(eventLog.value,events.data,jobId,lock.project_id,lock.base_revision);
      if(batch===null){
        // One bounded requery of the durable prefix; never infer the missing event or set success.
        const repair=await fetchJobEvents(lock,jobId,lastSeq.value);
        if(!current(epoch,jobId))return false;
        batch=repair.ok&&validAck(repair,lock)&&Array.isArray(repair.data)?contiguous(eventLog.value,repair.data,jobId,lock.project_id,lock.base_revision):null;
      }
      if(batch===null)throw new Error('事件补查仍不完整；旧进度已保留，请重新核取任务事件。');
      // The worker may append events between the start response and first poll.
      if (!validAck(events, lock) || !Array.isArray(batch) ||
          batch.some((ev, i) => ev.v !== 1 || ev.job_id !== jobId ||
            ev.project_id !== lock.project_id || ev.revision !== lock.base_revision || ev.seq !== lastSeq.value + i + 1 ||
            !Number.isSafeInteger(ev.done) || ev.done < 0 ||
            (ev.total !== null && (!Number.isSafeInteger(ev.total) || ev.total < ev.done))) ||
          (expected && (batch.length < expected.last_seq || batch[expected.last_seq - 1]?.status !== expected.state))) {
        throw new Error('制作事件缺失或不属于当前项目。');
      }
      initialSnapshot = undefined;
      const last = batch.at(-1);
      if (last) {
        eventLog.value.push(...batch);
        if(historyRequestedFor!==jobId && batch.some(e=>e.stage==='render' && (e.event==='unit_computed'||e.event==='unit_reused'))){
          historyRequestedFor=jobId;void loadTimings(epoch,lock,jobId);
        }
        lastSeq.value = last.seq;
        doneCount.value = last.done;
        totalCount.value = last.total;
        currentUnitLabel.value = last.unit_id ?? '—';
        const validStages = ['preflight', 'voice', 'render', 'mux', 'qc', 'completion'] as const;
        if (validStages.includes(last.stage as typeof validStages[number])) {
          currentStageKey.value = last.stage as typeof validStages[number];
        }
        const stageLabels: Record<string,string> = { preflight: '准备制作条件', voice: '离线语音合成', render: '音画制作', mux: '章节与全课封装', qc: '机器检查', completion: '制作结果' };
        currentStage.value = stageLabels[last.stage] ?? last.stage;
        lastBackendError.value = null;
        lastNativeStatus = last.status;
        switch (last.status) {
          case 'queued': case 'running':
            if (startedAtMs.value === null) startedAtMs.value = Date.now();
            state.value = 'running';
            break;
          case 'paused': case 'pausing': case 'interrupted': case 'low_disk':
            state.value = last.status; break;
          case 'cancelled': nativeTerminal.value = true; state.value = 'cancelled'; lastPreservedNote.value='原任务已确认取消。'; break;
          case 'failed': case 'blocked':
            nativeTerminal.value = true;
            state.value = 'blocked';
            const failureMessages:Record<string,string> = {
              PRODUCTION_INTERRUPTED:'上次制作已中断，原任务不会继续；重新制作将核验可复用的段，不继承签收。',
              SPEECH_REVIEW_REQUIRED:'本段存在正式疑音；请打开复听面板核对原始音频。',
              VOICE_AUTHORIZATION_REQUIRED:'当前讲师授权不能用于制作，请检查授权用途和有效期。',
              DISK_SPACE_UNAVAILABLE:'实际磁盘空间不足或无法核取；请检查空间后重新制作。',
              MEDIA_TOOL_TIMEOUT:'本机媒体工具超时，本任务已停止；请检查资源后重试。',
              MACHINE_CHECK_FAILED:'机检未通过，未产生可签收的成片。',
              MEDIA_TOOL_OUTPUT_LIMIT:'本机工具输出超限，未确认成片；请缩短单段或减小素材后重试。',
              MEDIA_TOOL_NONZERO:'本机工具返回非零退出，当前阶段失败；请检查对应运行组件。',
              MEDIA_TOOL_LAUNCH_FAILED:'本机工具未能启动，未确认成片；请检查本机运行组件。',
              MEDIA_TOOL_IO_FAILED:'本机工具或管道读写失败，未确认成片；请检查本机目录与资源。',
              MEDIA_TOOL_RECEIPT_MISSING:'本机工具未生成当前回执，未确认成片。',
              MEDIA_TOOL_BUSY:'本机工具正忙，请稍后重试。',
              PRODUCTION_STEP_FAILED:'当前阶段未完成，未签发成片。请检查本段及本机工具后重试。',
            };
            lastBackendError.value = last.event === 'FULL_RENDER_UNAVAILABLE'
              ? '全课渲染尚未接入，未生成视频、字幕或复核回执。'
              : failureMessages[last.event] ?? '本机制作失败，未签发成片。';
            return false;
          case 'succeeded':
            lastPreservedNote.value = last.event === 'ready_session_only_checkpoint_failed'
              ? '本次候选可复核，但本机检查点未保存，关闭后不能保证找回。'
              : last.event === 'ready_for_primary_review' ? '候选已保存，重开将重新核验；人工签收不会继承。' : null;
            nativeTerminal.value = nativeSucceeded.value = true;
            state.value = 'blocked';
            return await verifyNativeCandidate(epoch, jobId);
          default: throw new Error(`未知任务状态：${last.status}`);
        }
      }
      if (!last && !nativeTerminal.value && state.value === 'blocked') {
        state.value = lastNativeStatus === 'queued' ? 'running' : lastNativeStatus as ProductionRunState;
        lastBackendError.value = null;
      }
      if (['running','pausing','paused','interrupted','low_disk'].includes(state.value)) schedulePoll(epoch, jobId);
      return true;
    } catch (e) {
      if (current(epoch, jobId)) {
        state.value = 'blocked';
        lastBackendError.value = '暂时无法确认原任务状态，未启动新任务。' + (e instanceof Error ? e.message : '请重新核取任务事件。');
      }
      return false;
    } finally { if (pollingEpoch === epoch) pollingEpoch = null; }
  }

  async function startBackendJob(): Promise<boolean> {
    if (session.demoMode || demoProject.value || !canStartNative.value) return false;
    const epoch = ++projectEpoch;
    stopPolling();
    nativeLock.value = null;
    materialChanged.value = false; initialSnapshot = undefined;
    invalidateNativeReview();
    nativeTerminal.value = nativeSucceeded.value = false;
    lastNativeStatus = 'queued';
    lastBackendError.value = lastPreservedNote.value = activeJobId.value = null;
    eventLog.value = [];priorTimings.value={};historyRequestedFor=null;
    currentStageKey.value = 'preflight';
    startedAtMs.value = Date.now();
    doneCount.value = lastSeq.value = 0;
    totalCount.value = null;
    state.value = 'checking';
    currentStage.value = '正在核对本机项目与讲稿版本';
    const block = (reason: string) => {
      if (epoch === projectEpoch) {
        state.value = 'blocked';
        currentStage.value = '暂不能制作全课';
        lastBackendError.value = reason;
      }
      return false;
    };
    try {
      const preview=usePreviewAudioStore();
      if(preview.isSynthesizing && !await preview.waitForRelease('全课制作'))return block('已取消本次等待，未启动全课。');
      if(epoch!==projectEpoch)return false;
      editor.isPlaying=false;
      if (editor.readOnly || session.sourceMissing || !editor.units.length || editor.unreviewedCount > 0) {
        return block('请先恢复课件来源并核对全部讲稿。');
      }
      if (editor.hasUnsavedChanges && !await editor.saveCurrentDraft()) {
        return block('当前讲稿尚未保存，未启动制作。');
      }
      if (epoch !== projectEpoch) return false;
      const lock: ProductionLock = { project_id: editor.projectId, base_revision: editor.activeRevision, draft_seq: editor.draftSeq };
      if (!lock.project_id || !lock.base_revision || !lock.draft_seq || editor.hasUnsavedChanges) {
        return block('尚无已保存的项目版本，未启动制作。');
      }
      if (!session.canProduceVoice) return block(session.productionPermissionHint);
      speakerAtStart.value = voiceKey();
      nativeLock.value = lock;
      // Write before dispatch: no storage means no side effect; no speech or media
      // is kept here. An OS restart can recover even an acknowledgement lost before its ID.
      const ticket:StartIntent={id:crypto.randomUUID(),lock:{...lock},voice:voiceKey(),stale:false};
      try{persistIntent(ticket);}catch{return block('无法保存启动凭据，未发送制作请求。请检查本机存储。');}
      intent.value=ticket;
      startPending.value = true;
      let deadline:ReturnType<typeof setTimeout>|undefined;
      const started = await Promise.race([startJob(lock,'full_render',ticket.id),new Promise<never>((_,reject)=>{
        deadline=setTimeout(()=>reject(Error('启动回执超时')),10000);
      })]).finally(()=>{if(deadline!==undefined)clearTimeout(deadline);});
      if(intent.value?.id!==ticket.id || activeJobId.value)return false;
      if (epoch !== projectEpoch) return false;
      if (!started.ok) {
        // These codes are explicitly returned before durable registration. Generic
        // storage/transport errors can occur *after* commit: keep their owner.
        if(['REVISION_CONFLICT','UNSUPPORTED_JOB','FULL_RENDER_UNAVAILABLE','START_STORE_READ_ONLY'].includes(started.error.code)){
          retireIntent();return block(started.error.message);
        }
        return block(started.error.message+' 请重新核取启动结果。');
      }
      const job = started.data;
      if (!validAck(started, lock) || job?.start_request_id !== ticket.id || job.project_id !== lock.project_id || job.revision !== lock.base_revision ||
          job.kind !== 'full_render' || !job.job_id || !Number.isSafeInteger(job.last_seq) || job.last_seq < 1) {
        return block('未收到当前项目的任务回执。');
      }
      activeJobId.value = job.job_id; initialSnapshot = job;
      if (!currentLock.value) return false;
      return await pollJob(epoch, job.job_id, job);
    } catch {
      return block('本机制作服务未响应；请重新核取原请求，勿重复开工。');
    } finally { if (epoch===projectEpoch) startPending.value=false; }
  }

  async function restoreBackendJob(lock: ProductionLock, job: JobSnapshotResult): Promise<boolean> {
    if (session.demoMode || demoProject.value || !canAdoptNative.value ||
        editor.hasUnsavedChanges || editor.readOnly || session.sourceMissing || editor.unreviewedCount > 0 ||
        lock.project_id !== editor.projectId || lock.base_revision !== editor.activeRevision || lock.draft_seq !== editor.draftSeq ||
        job.project_id !== lock.project_id || job.revision !== lock.base_revision || job.kind !== 'full_render' ||
        !job.job_id || !Number.isSafeInteger(job.last_seq) || job.last_seq < 1 ||
        !['queued','running','pausing','paused','interrupted','low_disk','succeeded','failed'].includes(job.state)) return false;
    // Never start a new production or trust stale list-stage labels while reopening.
    resetForProject(false);
    const epoch = projectEpoch;
    speakerAtStart.value = voiceKey(); initialSnapshot = job;
    nativeLock.value = { ...lock };
    activeJobId.value = job.job_id;
    state.value = 'checking';
    currentStage.value = '正在恢复当前版本的本机制作任务';
    // Read the entire validated event prefix. Completed jobs re-run native QC
    // to invalidate the old sign-off, then require a fresh independent review.
    await pollJob(epoch, job.job_id, job);
    return current(epoch, job.job_id);
  }

  async function retryCheckpoint() {
    const lock=nativeLock.value, job=activeJobId.value, epoch=projectEpoch;
    if(!lock || !job || !nativeSucceeded.value || nativeBusy.value)return false;
    nativeBusy.value=true;
    try{
      const r=await retryProductionCheckpoint(lock,job);
      if(!current(epoch,job))return false;
      if(!r.ok || !validAck(r,lock) || r.data!==true)throw new Error();
      lastPreservedNote.value='当前候选已补存，重开仍需复核。';return true;
    }catch{if(current(epoch,job))lastPreservedNote.value='本机检查点未保存，请检查磁盘或写权限后重试。';return false;}
    finally{if(epoch===projectEpoch)nativeBusy.value=false;}
  }
  async function verifyNativeCandidate(epoch = projectEpoch, jobId = activeJobId.value ?? ''): Promise<boolean> {
    if (!jobId || !current(epoch, jobId) || !nativeSucceeded.value || nativeBusy.value) return false;
    const lock = nativeLock.value!;
    nativeBusy.value = true;
    invalidateNativeReview();
    try {
      const qc = await runMachineQc(lock, jobId);
      if (!current(epoch, jobId)) return false;
      if (!qc.ok) throw new Error(qc.error.message);
      if (!validAck(qc, lock) || qc.data.passed !== true || qc.data.checked_units !== editor.units.length) {
        throw new Error('机检未通过或未覆盖完整课程，不可进行人工复核。');
      }
      const info = await fetchMediaReview(lock, jobId);
      if (!current(epoch, jobId)) return false;
      if (!info.ok) throw new Error(info.error.message);
      const r = info.data;
      if (!validAck(info, lock) || r.job_id !== jobId || !r.qc_receipt_id ||
          r.reviewed !== false || !Array.isArray(r.scene_ids) || !r.scene_ids.length ||
          r.scene_ids.length !== editor.units.length || r.scene_ids.some((id,i) => id !== editor.units[i]?.id || !id) || new Set(r.scene_ids).size !== r.scene_ids.length) {
        throw new Error('未取得当前成片的机检与场景回执。');
      }
      nativeReceipt.value = r;
      state.value = 'completed';
      currentStage.value = '候选成片机检通过';
      lastBackendError.value = null;
      return true;
    } catch (e) {
      if (current(epoch, jobId)) {
        state.value = 'blocked';
        lastBackendError.value = e instanceof Error ? e.message : '无法验证机检回执。';
      }
      return false;
    } finally { if (epoch === projectEpoch) nativeBusy.value = false; }
  }
  function restoreStartIntent(project:string):boolean {
    if(unresolvedJob.value || !project)return false;
    const prefix='studio:production-start:v1:'+project+':';
    let record:StartIntent|undefined;
    try {
      for(let k=0;k<localStorage.length;k++){
        const key=localStorage.key(k);if(!key?.startsWith(prefix))continue;
        const i=JSON.parse(localStorage.getItem(key)||'null') as StartIntent|null;
        if(i && i.lock.project_id===project && key===startKey(i) && /^[a-zA-Z0-9_-]{1,96}$/.test(i.id) &&
          Number.isSafeInteger(i.lock.base_revision)&&i.lock.base_revision>0&&Number.isSafeInteger(i.lock.draft_seq)&&i.lock.draft_seq>0
          &&typeof i.voice==='string'&&typeof i.stale==='boolean'){record=i;break;}
      }
    }catch{/* Platform still enforces the SQLite single-project claim. */}
    if(!record)return false;
    resetForProject(false); speakerAtStart.value=record.voice; nativeLock.value={...record.lock}; intent.value=record;
    materialChanged.value=record.stale||!currentLock.value;
    state.value='blocked';lastBackendError.value='恢复了原启动凭据，正在核取本机任务。';
    return true;
  }

  async function reconcileIntent(epoch:number,i:StartIntent) {
    if(startPending.value||nativeControlPending.value)return;
    nativeControlPending.value=true;
    try{
      const r=await reconcileStart(i.lock,i.id);
      if(epoch!==projectEpoch||intent.value?.id!==i.id||activeJobId.value)return;
      if(!r.ok || !validAck(r,i.lock)||r.data?.start_request_id!==i.id)throw Error();
      const {disposition,job,owner_draft_seq:seq}=r.data;
      if(disposition==='absent'&&job===null&&seq===null){
        retireIntent();state.value='blocked';lastBackendError.value='本机已确认没有原任务，迟到的请求已封存；可重新制作。';return;
      }
      if(!job||!job.job_id||job.project_id!==i.lock.project_id||job.kind!=='full_render'||
         !Number.isSafeInteger(job.revision)||job.revision<=0||!Number.isSafeInteger(seq)||!seq||seq<1||
         !Number.isSafeInteger(job.last_seq)||job.last_seq<1)throw Error();
      if(disposition==='other'){
        otherOwner.value={lock:{project_id:i.lock.project_id,base_revision:job.revision,draft_seq:seq},job:job.job_id};
        state.value='blocked';lastBackendError.value=`本课原任务（版本 ${job.revision}、稿件 ${seq}）仍在制作；不继承其成片。可请求取消原任务，或稍后重新核取。`;return;
      }
      if(disposition!=='owned'||seq!==i.lock.draft_seq||job.revision!==i.lock.base_revision)throw Error();
      otherOwner.value=null;
      activeJobId.value=job.job_id;initialSnapshot=job;
      if(currentLock.value)await pollJob(epoch,job.job_id,job);
      else if(['succeeded','cancelled','failed','blocked'].includes(job.state)){
        nativeTerminal.value=true;state.value='blocked';lastBackendError.value='旧材料任务已结束，未继承签收。';
      }else {state.value='blocked';lastBackendError.value='找到旧材料的原任务，仅可查询或取消。';}
    }catch{if(epoch===projectEpoch && intent.value?.id===i.id)lastBackendError.value='未核实原启动结果。请重新核取；不会启动第二个任务。';}
    finally{if(epoch===projectEpoch)nativeControlPending.value=false;}
  }

  async function refreshNativeJob() {
    const lock=nativeLock.value, job=activeJobId.value, epoch=projectEpoch;
    if (!job && intent.value && !nativeBusy.value){await reconcileIntent(epoch,intent.value);return;}
    if (!job || !lock || nativeBusy.value || nativeControlPending.value) return;
    stopPolling();
    if (materialChanged.value) {
      if (!unresolvedJob.value) return;
      nativeControlPending.value=true;
      try {
        const res=await fetchOwnedJobStatus(lock,job);
        if(epoch!==projectEpoch || job!==activeJobId.value) return;
        if(!res.ok || !validAck(res,lock) || res.data.job_id!==job || res.data.project_id!==lock.project_id ||
           res.data.revision!==lock.base_revision || res.data.kind!=='full_render' || !Number.isSafeInteger(res.data.last_seq) ||
           res.data.last_seq<Math.max(lastSeq.value,1)) throw Error();
        if(['succeeded','cancelled','failed','blocked'].includes(res.data.state)){
          nativeTerminal.value=true; lastPreservedNote.value=null;
          state.value='blocked';
          lastBackendError.value='已确认原任务结束。材料已改变，请按当前版本重新制作；不继承原签收。';
        } else lastBackendError.value='原任务尚未结束；可取消并重新核取状态。';
      } catch {if(epoch===projectEpoch)lastBackendError.value='无法确认原任务是否结束，请检查资料库空间和写权限后重试；不会启动新任务。';}
      finally {if(epoch===projectEpoch)nativeControlPending.value=false;}
      return;
    }
    if (!currentLock.value) return;
    await pollJob(epoch, job);
  }
  async function requestNativeControl(action: 'pause' | 'resume' | 'cancel') {
    const other=otherOwner.value;
    if (!unresolvedJob.value || (!activeJobId.value && !other) || ((!currentLock.value||other) && action!=='cancel') || nativeControlPending.value) return;
    const epoch = projectEpoch, jobId = other?.job ?? activeJobId.value!, lock = other?.lock ?? nativeLock.value!;
    nativeControlPending.value = true;
    try {
      const res = await controlJob(lock, jobId, action);
      if (epoch!==projectEpoch || (otherOwner.value?.job??activeJobId.value)!==jobId) return;
      if (!res.ok) throw new Error(res.error.message);
      if (!validAck(res, lock) || res.data !== true) throw new Error('操作未获本机任务确认。');
      if (action==='cancel') lastPreservedNote.value='已请求取消，等待原任务终态。';
      if(currentLock.value&&!other)schedulePoll(epoch, jobId);
    } catch (e) {
      if (epoch===projectEpoch && (otherOwner.value?.job??activeJobId.value)===jobId && unresolvedJob.value) {
        stopPolling(); state.value='blocked';
        lastBackendError.value='操作结果未确认，请重新核取原任务状态。'+(e instanceof Error ? e.message : '');
      }
    } finally { if (epoch === projectEpoch) nativeControlPending.value = false; }
  }
  async function playNativeCandidate() {
    if (!canReview.value || isDemo.value || nativeBusy.value || !activeJobId.value) return;
    const epoch = projectEpoch, jobId = activeJobId.value, lock = nativeLock.value!;
    nativeBusy.value = true;
    try {
      const res = await openMediaCandidate(lock, jobId);
      if (!current(epoch, jobId)) return;
      if (!res.ok) throw new Error(res.error.message);
      if (!validAck(res, lock) || res.data !== true) throw new Error('候选成片尚未完整播放，不可签收。');
      candidateOpened.value = true;
      lastBackendError.value = null;
    } catch (e) {
      if (current(epoch, jobId)) lastBackendError.value = e instanceof Error ? e.message : '无法播放成片。';
    } finally { if (epoch === projectEpoch) nativeBusy.value = false; }
  }
  function toggleNativeScene(id: string) {
    if (!canReview.value || isDemo.value || !candidateOpened.value || nativeBusy.value ||
        nativeReceipt.value?.reviewed || !nativeReceipt.value?.scene_ids.includes(id)) return;
    nativeSceneChecks.value = nativeReceipt.value!.scene_ids.filter(x => x === id ? !nativeSceneChecks.value.includes(id) : nativeSceneChecks.value.includes(x));
  }
  async function confirmNativeReview(reviewer: string, listened: boolean, watched: boolean) {
    if (!canSubmitNative.value || nativeBusy.value || !reviewer.trim() || [...reviewer].length > 64 || /[\u0000-\u001f\u007f-\u009f]/u.test(reviewer) || !listened || !watched || !activeJobId.value) return false;
    const epoch = projectEpoch, jobId = activeJobId.value, lock = nativeLock.value!, receipt = nativeReceipt.value!;
    nativeBusy.value = true;
    try {
      const res = await submitMediaReview(lock, { job_id: jobId, qc_receipt_id: receipt.qc_receipt_id,
        reviewed_scene_ids: [...nativeSceneChecks.value], reviewer: reviewer.trim(),
        continuous_listening: listened, continuous_watching: watched });
      if (!current(epoch, jobId)) return false;
      if (!res.ok) throw new Error(res.error.message);
      if (!validAck(res, lock) || res.data !== true) throw new Error('本机未确认主审回执。');
      const info = await fetchMediaReview(lock, jobId);
      if (!current(epoch, jobId)) return false;
      if (!info.ok) throw new Error(info.error.message);
      if (!validAck(info, lock) || info.data.job_id !== jobId || info.data.qc_receipt_id !== receipt.qc_receipt_id ||
          info.data.reviewed !== true || JSON.stringify(info.data.scene_ids) !== JSON.stringify(receipt.scene_ids)) throw new Error('未取得当前候选的主审回执。');
      const cleanReviewer=/[/:\\]/.test(reviewer.trim())?'[REDACTED]':reviewer.trim();
      if(!signedInventory(info.data)||info.data.reviewer!==cleanReviewer||info.data.media_bundle_sha256!==receipt.media_bundle_sha256||
          JSON.stringify(info.data.source_files)!==JSON.stringify(receipt.source_files))throw Error('签收人或签收文件与本次核对不一致。');
      nativeReceipt.value = info.data;
      lastBackendError.value = null;
      return true;
    } catch (e) {
      if (current(epoch, jobId)) lastBackendError.value = e instanceof Error ? e.message : '主审未获确认。';
      return false;
    } finally { if (epoch === projectEpoch) nativeBusy.value = false; }
  }
  function invalidateFailedReceipt(code: string) {
    if (['QC_BLOCKED','FULL_RENDER_UNAVAILABLE','REVISION_CONFLICT','PRIMARY_REVIEW_REQUIRED'].includes(code)) {
      invalidateNativeReview();
      state.value = 'blocked';
      currentStage.value = '成片回执待重新机检';
    }
  }
  async function exportNative(bundleName: string) {
    if (exportUnconfirmed.value || nativeExport.value || !canExportNative.value || nativeBusy.value || !activeJobId.value || !bundleName.trim()) return false;
    const epoch = projectEpoch, jobId = activeJobId.value, lock = nativeLock.value!, receipt = nativeReceipt.value!;
    nativeBusy.value = true;
    nativeExport.value = null;
    exportCompleted.value = false;
    lastExportTargetDir.value = null;
    try {
      const name=bundleName.trim();
      const plan=exportPlan.value;
      if (!plan || plan.name!==name || plan.job!==jobId || plan.qc!==receipt.qc_receipt_id){
        exportPlan.value=null;
        const dir=await pickExportDir(lock,jobId,receipt.qc_receipt_id,name);
        if(!current(epoch,jobId))return false;
        if(!dir.ok){invalidateFailedReceipt(dir.error.code);throw new Error(dir.error.message);}
        if(!validAck(dir,lock)||!dir.data?.token||!dir.data.target)throw new Error('未取得目录预检清单。');
        exportPlan.value={...dir.data,job:jobId,qc:receipt.qc_receipt_id,name};
        lastBackendError.value=null;return false; // explicit second action required before writing.
      }
      exportPlan.value=null;
      exportUnconfirmed.value=true; // After a lost reply do not offer another write.
      const res = await deliverExportBundle(lock, { job_id: jobId, bundle_name: name, output_dir_token: plan.token,
        collision_policy: 'new_version', confirmed_index_sha256: null, qc_receipt_id: receipt.qc_receipt_id });
      if (!current(epoch, jobId)) return false;
      if (!res.ok) { if(["EXPORT_PLAN_EXPIRED","HISTORY_UNAVAILABLE","CANCELLED"].includes(res.error.code))exportUnconfirmed.value=false; invalidateFailedReceipt(res.error.code); throw new Error(res.error.message); }
      if (!validAck(res, lock) || !matchesPublication(res.data,receipt,plan.target,name))
        throw new Error('写出回执与所选目录、签收或文件清单不一致，请先核对实际目录，不要重复导出。');
      exportUnconfirmed.value=false;
      nativeExport.value = {...res.data,history_recorded:false};
      lastExportTargetDir.value = res.data.target_dir;
      if(!res.data.history_recorded)throw Error('文件已写出，历史待补记。不要重新导出。');
      const h=await fetchProjectDeliveryHistory(lock);
      if(!current(epoch,jobId))return false;
      if(!h.ok||!validAck(h,lock)||!registered(res.data,lock,h.data))throw Error('文件已写出，历史记录尚未核实。');
      nativeExport.value=res.data;
      exportCompleted.value = true;
      lastBackendError.value = null;
      return true;
    } catch (e) {
      if (current(epoch, jobId)) lastBackendError.value = e instanceof Error ? e.message : '导出未获确认。';
      return false;
    } finally { if (epoch === projectEpoch) nativeBusy.value = false; }
  }

  async function retryNativeHistory(){
    const job=activeJobId.value,lock=nativeLock.value,epoch=projectEpoch;
    if(nativeBusy.value||!job||!lock||!nativeExport.value||nativeExport.value.history_recorded!==false)return false;
    nativeBusy.value=true;
    try{
      const existing=await fetchProjectDeliveryHistory(lock);
      if(!current(epoch,job))return false;
      if(!existing.ok||!validAck(existing,lock))throw Error('历史读取失败，文件未改动。');
      if(!registered(nativeExport.value!,lock,existing.data)){
      const r=await retryExportHistory(lock,job);
      if(!current(epoch,job))return false;
      if(!r.ok||!validAck(r,lock)||r.data!==true)throw Error('文件不受影响；历史补记仍未成功。');
      const h=await fetchProjectDeliveryHistory(lock);
      if(!current(epoch,job))return false;
      if(!h.ok||!validAck(h,lock)||!registered(nativeExport.value!,lock,h.data))throw Error('未核实历史登记。');
      }
      exportCompleted.value=true;
      nativeExport.value={...nativeExport.value!,history_recorded:true};lastBackendError.value=null;return true;
    }catch(e){if(current(epoch,job))lastBackendError.value=e instanceof Error?e.message:'未能补记';return false;}
    finally{if(epoch===projectEpoch)nativeBusy.value=false;}
  }

  function startSimulation(options?: { unknownTotal?: boolean }) {
    if (!isDemo.value) return;
    resetReviewAndExport();
    state.value = 'running';
    currentStage.value = '离线语音合成与画面渲染（M1 模拟）';
    doneCount.value = 3;
    totalCount.value = options?.unknownTotal ? null : 10;
    currentUnitLabel.value = '第 3 页 · u-04（正在合成语音）';
    nextUnitLabel.value = '第 4 页 · u-05（图表页渲染）';
    lastSeq.value += 1;
    lastPreservedNote.value = null;
    failures.value = [];
  }

  function advanceSimulatedStep() {
    if (!isDemo.value) return;
    if (state.value !== 'running') return;
    doneCount.value += 1;
    lastSeq.value += 1;
    if (totalCount.value !== null && doneCount.value >= totalCount.value) {
      state.value = 'completed';
      currentStage.value = '模拟全课制作完成（未登记真实成片）';
      currentUnitLabel.value = '全部语段已模拟完成';
      nextUnitLabel.value = '进入检查交付';
    } else {
      currentUnitLabel.value = `第 ${Math.min(8, doneCount.value)} 页 · 语段合成中`;
      nextUnitLabel.value = `下一项：第 ${Math.min(8, doneCount.value + 1)} 页`;
    }
  }

  function requestSafePause() {
    if (!isDemo.value) return;
    if (state.value !== 'running') return;
    state.value = 'pausing';
    currentStage.value = '本段完成后暂停';
  }

  function finishSafePause() {
    if (!isDemo.value) return;
    if (state.value === 'pausing') {
      state.value = 'paused';
      currentStage.value = '已在安全边界暂停';
      lastPreservedNote.value = `已暂停示例的前 ${doneCount.value} 段，恢复后从下一段继续。`;
    }
  }

  function resumeProduction() {
    if (!isDemo.value) return;
    if (state.value === 'paused' || state.value === 'interrupted' || state.value === 'low_disk') {
      state.value = 'running';
      currentStage.value = '已从断点恢复（M1 模拟）';
      lastSeq.value += 1;
    }
  }

  function simulateInterruption() {
    if (!isDemo.value) return;
    state.value = 'interrupted';
    currentStage.value = '任务意外中断，可从断点恢复';
    failures.value.push({
      id: `fail-${Date.now()}`,
      page: Math.max(1, Math.min(8, doneCount.value + 1)),
      unitId: `u-0${Math.max(1, Math.min(9, doneCount.value + 1))}`,
      reason: '子进程在渲染阶段异常退出（M1 故障演练）',
      logAnchor: 'logs/job-sim-001.log#L48',
    });
    lastPreservedNote.value = `示例已推进 ${doneCount.value} 段，可演示断点恢复。`;
  }

  function simulateLowDisk() {
    if (!isDemo.value) return;
    state.value = 'low_disk';
    currentStage.value = `空间不足：还需约 ${requiredFreeGb.value.toFixed(1)} GB，可从本段继续`;
    lastPreservedNote.value = `示例进度 ${doneCount.value} 段。真实任务遇到空间不足时应先释放磁盘空间。`;
  }

  function cancelKeepCompleted() {
    if (!isDemo.value) return;
    state.value = 'cancelled';
    currentStage.value = '已取消后续任务';
    lastPreservedNote.value = `已取消示例制作，共推进 ${doneCount.value} 段，未写入任何文件。`;
    showCloseGuard.value = false;
  }

  function stayInBackground() {
    if (!isDemo.value) return;
    backgroundMode.value = true;
    showCloseGuard.value = false;
  }

  function reopenFromBackground() {
    if (!isDemo.value) return;
    backgroundMode.value = false;
  }

  function selectIssueForReview(issue: DemoReviewIssue) {
    if (isDemo.value && canReview.value) activeReviewSeekMs.value = Math.max(0, issue.timestampMs - 2000);
  }

  function invalidateDemoReview() {
    demoRechecked.value = demoExportCompleted.value = false;
    staleReportInvalidated.value = true;
    exportedFileName.value = '';
    for (const sc of scenes.value) {
      sc.stale = true;
      sc.reviewed = false;
    }
  }

  function requestRepair(issueId: string, action: 'redub' | 'edit_script') {
    if (!isDemo.value || !canReview.value) return;
    const item = issues.value.find((i) => i.id === issueId);
    if (!item) return;
    item.resolved = false;
    item.resolution = action;
    invalidateDemoReview();
  }

  function confirmOriginal(issueId: string) {
    if (!isDemo.value || !canReview.value) return;
    const item = issues.value.find((i) => i.id === issueId);
    if (!item || item.hardFailure || item.resolution === 'redub' || item.resolution === 'edit_script') return;
    item.resolved = true;
    item.resolution = 'confirmed_ok';
  }

  // Explicitly a demo-only replacement render. Never sets native QC, approval,
  // export or file state, and never carries scene checks to a new candidate.
  function simulateRepairAndRecheck() {
    if (!isDemo.value || !canReview.value) return;
    invalidateDemoReview();
    for (const issue of issues.value) {
      if (issue.hardFailure || issue.resolution) issue.resolved = true;
    }
    for (const sc of scenes.value) sc.stale = false;
    staleReportInvalidated.value = false;
    demoRechecked.value = true;
  }

  function toggleSceneReviewed(sceneId: string) {
    if (!isDemo.value || !canReview.value || staleReportInvalidated.value || !demoRechecked.value) return;
    const sc = scenes.value.find((s) => s.id === sceneId);
    if (!sc || sc.stale) return;
    sc.reviewed = !sc.reviewed;
    demoExportCompleted.value = false;
  }

  function simulateStaleReportInvalidation() {
    if (isDemo.value && canReview.value) invalidateDemoReview();
  }

  function runSimulatedExport(confirmedOverwrite: boolean) {
    if (!canPreviewDemo.value || (collisionStrategy.value === 'overwrite' && !confirmedOverwrite)) return;
    demoExportCompleted.value = true;
    exportedFileName.value =
      collisionStrategy.value === 'new_version'
        ? '工业现场安全巡检_v2.mp4（模拟清单）'
        : collisionStrategy.value === 'rename'
          ? '工业现场安全巡检_修订版.mp4（模拟清单）'
          : '工业现场安全巡检.mp4（模拟清单）';
  }

  function resetForProject(demo: boolean) {
    if (unresolvedJob.value || startPending.value) return;
    projectEpoch++;
    stopPolling();
    nativeLock.value = null;
    nativeBusy.value = nativeControlPending.value = nativeSucceeded.value = nativeTerminal.value = false;
    invalidateNativeReview();
    materialChanged.value = false; initialSnapshot=undefined;
    demoProject.value = demo;
    activeJobId.value = null;
    state.value = 'idle';
    currentStage.value = '准备任务';
    currentUnitLabel.value = '等待启动';
    nextUnitLabel.value = demo ? '第 1 页 · u-01' : '尚未排队';
    totalCount.value = demo ? 10 : null;
    doneCount.value = lastSeq.value = 0;
    eventLog.value = [];priorTimings.value={};historyRequestedFor=null;
    currentStageKey.value = 'preflight';
    startedAtMs.value = null;
    backgroundMode.value = showCloseGuard.value = false;
    failures.value = [];
    lastPreservedNote.value = lastBackendError.value = null;
    activeReviewSeekMs.value = null;
    demoRechecked.value = demoExportCompleted.value = false;
    issues.value = demo ? createDemoReviewIssues() : [];
    scenes.value = demo ? createDemoReviewScenes() : [];
    staleReportInvalidated.value = exportCompleted.value = false;
    duplicateFileDetected.value = demo;
    collisionStrategy.value = 'new_version';
    exportedFileName.value = '';
    lastExportTargetDir.value = null;
  }

  function resetReviewAndExport() {
    issues.value = isDemo.value ? createDemoReviewIssues() : [];
    scenes.value = isDemo.value ? createDemoReviewScenes() : [];
    demoRechecked.value = demoExportCompleted.value = false;
    exportedFileName.value = '';
    staleReportInvalidated.value = false;
    exportCompleted.value = false;
    lastExportTargetDir.value = null;
  }

  return {
    activeJobId,
    state,
    currentStage,
    currentUnitLabel,
    nextUnitLabel,
    doneCount,
    totalCount,
    requiredFreeGb,
    backgroundMode,
    showCloseGuard,
    failures,
    lastPreservedNote,
    lastSeq,
    lastBackendError,
    eventLog, priorTimings, materialChanged, unresolvedJob,
    currentStageKey,
    startedAtMs,
    issues,
    scenes,
    sortedIssues,
    activeReviewSeekMs,
    staleReportInvalidated,
    isDemo,
    demoRechecked,
    demoExportCompleted,
    unresolvedBlockingCount,
    reviewedSceneCount,
    canReview,
    canStartNative, canExportNative, canSubmitNative, nativeReceipt, nativeSceneChecks, candidateOpened,
    nativeBusy, nativeSucceeded, nativeControlPending, nativeExport,
    retryCheckpoint, refreshNativeJob, requestNativeControl, verifyNativeCandidate, playNativeCandidate,
    toggleNativeScene, confirmNativeReview, exportNative, exportPlan, retryNativeHistory,
    canPreviewDemo,
    duplicateFileDetected,
    collisionStrategy,
    exportUnconfirmed,exportCompleted,
    exportedFileName,
    lastExportTargetDir,
    isActiveJob,
    startBackendJob, restoreBackendJob, restoreStartIntent, otherOwner,
    startSimulation,
    advanceSimulatedStep,
    requestSafePause,
    finishSafePause,
    resumeProduction,
    simulateInterruption,
    simulateLowDisk,
    cancelKeepCompleted,
    stayInBackground,
    reopenFromBackground,
    selectIssueForReview,
    requestRepair,
    confirmOriginal,
    simulateRepairAndRecheck,
    toggleSceneReviewed,
    simulateStaleReportInvalidation,
    runSimulatedExport,
    resetForProject,
    resetReviewAndExport,
  };
});

const hot = (import.meta as unknown as {
  hot?: { accept: (cb?: (newModule: unknown) => void) => void };
}).hot;
if (hot) {
  hot.accept(acceptHMRUpdate(useProductionStore, hot as never));
}
