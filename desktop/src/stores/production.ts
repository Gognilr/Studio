import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import { useEditorStore } from './editor';
import { useImportSessionStore } from './session';
import {
  createDemoReviewIssues,
  createDemoReviewScenes,
  type DemoReviewIssue,
  type DemoReviewScene,
} from '../fixtures/demoCourse';
import {
  fetchJobEvents,
  startJob,
  type ProductionLock,
} from '../ipc/client';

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
  const exportCompleted = ref(false);
  const exportedFileName = ref('');
  const lastExportTargetDir = ref<string | null>(null);

  const isActiveJob = computed(
    () => state.value === 'running' || state.value === 'pausing'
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
  const canReview = computed(() => isDemo.value && state.value === 'completed');
  const canPreviewDemo = computed(
    () => canReview.value && demoRechecked.value && !staleReportInvalidated.value &&
      unresolvedBlockingCount.value === 0 && scenes.value.length > 0 &&
      new Set(scenes.value.map((s) => s.id)).size === scenes.value.length &&
      reviewedSceneCount.value === scenes.value.length
  );

  async function startBackendJob(): Promise<boolean> {
    if (session.demoMode || demoProject.value || state.value === 'checking') return false;
    const epoch = projectEpoch;
    lastBackendError.value = lastPreservedNote.value = activeJobId.value = null;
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
      if (editor.readOnly || session.sourceMissing || !editor.units.length || editor.unreviewedCount > 0) {
        return block('请先恢复课件来源并核对全部讲稿。');
      }
      if (editor.hasUnsavedChanges && !await editor.saveCurrentDraft()) {
        return block('当前讲稿尚未保存，未启动制作。');
      }
      if (epoch !== projectEpoch) return false;
      const lock: ProductionLock = {
        project_id: editor.projectId, base_revision: editor.activeRevision, draft_seq: editor.draftSeq,
      };
      if (!lock.project_id || !lock.base_revision || !lock.draft_seq || editor.hasUnsavedChanges) {
        return block('尚无已保存的项目版本，未启动制作。');
      }
      const current = () => epoch === projectEpoch && !session.demoMode &&
        lock.project_id === editor.projectId && lock.base_revision === editor.activeRevision &&
        lock.draft_seq === editor.draftSeq && !editor.hasUnsavedChanges;
      const started = await startJob(lock, 'full_render');
      if (!current()) return block('讲稿版本已变化，请重新检查。');
      if (!started.ok) return block(started.error.message);
      const job = started.data;
      if (started.revision !== lock.base_revision || started.draft_seq !== lock.draft_seq ||
          job.project_id !== lock.project_id || job.revision !== lock.base_revision ||
          job.kind !== 'full_render' || !job.job_id || !Number.isSafeInteger(job.last_seq) || job.last_seq < 1) {
        return block('未收到当前项目的任务回执。');
      }
      activeJobId.value = job.job_id;
      const events = await fetchJobEvents(lock, job.job_id, 0);
      if (!current()) return block('讲稿版本已变化，请重新检查。');
      if (!events.ok) return block(events.error.message);
      const last = events.data[events.data.length - 1];
      if (!last || events.revision !== lock.base_revision || events.draft_seq !== lock.draft_seq ||
          events.data.length !== job.last_seq || last.status !== job.state ||
          events.data.some((ev, i) => ev.v !== 1 || ev.job_id !== job.job_id ||
            ev.project_id !== lock.project_id || ev.revision !== lock.base_revision || ev.seq !== i + 1 ||
            !Number.isSafeInteger(ev.done) || ev.done < 0 ||
            (ev.total !== null && (!Number.isSafeInteger(ev.total) || ev.total < ev.done)))) {
        return block('制作事件缺失或不属于当前项目。');
      }
      lastSeq.value = last.seq;
      doneCount.value = last.done;
      totalCount.value = last.total;
      // Neither an old "succeeded" row nor a queued snapshot is a verified MP4.
      if (job.state === 'blocked' && job.error_code === 'FULL_RENDER_UNAVAILABLE' &&
          last.event === job.error_code && last.stage === 'preflight' && last.done === 0 &&
          last.total === editor.units.length) {
        lastPreservedNote.value = `已核验本机讲稿版本 ${job.revision}（草稿 #${lock.draft_seq}），共 ${last.total} 段。任务记录 #${last.seq}。`;
        return block('全课渲染尚未接入，未生成视频、字幕或复核回执。可以返回继续编辑讲稿。');
      }
      return block('未收到可核验的全课成片、字幕和场景回执，不能进入复核。');
    } catch {
      return block('本机制作服务未响应，未确认任何成片。');
    }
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
    if (canReview.value) activeReviewSeekMs.value = Math.max(0, issue.timestampMs - 2000);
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
    if (!canReview.value) return;
    const item = issues.value.find((i) => i.id === issueId);
    if (!item) return;
    item.resolved = false;
    item.resolution = action;
    invalidateDemoReview();
  }

  function confirmOriginal(issueId: string) {
    if (!canReview.value) return;
    const item = issues.value.find((i) => i.id === issueId);
    if (!item || item.hardFailure || item.resolution === 'redub' || item.resolution === 'edit_script') return;
    item.resolved = true;
    item.resolution = 'confirmed_ok';
  }

  // Explicitly a demo-only replacement render. Never sets native QC, approval,
  // export or file state, and never carries scene checks to a new candidate.
  function simulateRepairAndRecheck() {
    if (!canReview.value) return;
    invalidateDemoReview();
    for (const issue of issues.value) {
      if (issue.hardFailure || issue.resolution) issue.resolved = true;
    }
    for (const sc of scenes.value) sc.stale = false;
    staleReportInvalidated.value = false;
    demoRechecked.value = true;
  }

  function toggleSceneReviewed(sceneId: string) {
    if (!canReview.value || staleReportInvalidated.value || !demoRechecked.value) return;
    const sc = scenes.value.find((s) => s.id === sceneId);
    if (!sc || sc.stale) return;
    sc.reviewed = !sc.reviewed;
    demoExportCompleted.value = false;
  }

  function simulateStaleReportInvalidation() {
    if (canReview.value) invalidateDemoReview();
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
    projectEpoch++;
    demoProject.value = demo;
    activeJobId.value = null;
    state.value = 'idle';
    currentStage.value = '准备任务';
    currentUnitLabel.value = '等待启动';
    nextUnitLabel.value = demo ? '第 1 页 · u-01' : '尚未排队';
    totalCount.value = demo ? 10 : null;
    doneCount.value = lastSeq.value = 0;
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
    canPreviewDemo,
    duplicateFileDetected,
    collisionStrategy,
    exportCompleted,
    exportedFileName,
    lastExportTargetDir,
    isActiveJob,
    startBackendJob,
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
