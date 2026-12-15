import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import {
  createDemoReviewIssues,
  createDemoReviewScenes,
  type DemoReviewIssue,
  type DemoReviewScene,
} from '../fixtures/demoCourse';
import {
  deliverExportBundle,
  fetchJobEvents,
  runMachineQc,
  startJob,
  type BackendCollisionPolicy,
  type QcReportResult,
} from '../ipc/client';

export type ProductionRunState =
  | 'idle'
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
  const activeJobId = ref<string | null>(null);
  const state = ref<ProductionRunState>('idle');
  const currentStage = ref('准备任务');
  const currentUnitLabel = ref('等待启动');
  const nextUnitLabel = ref('第 1 页 · u-01');
  const doneCount = ref(0);
  const totalCount = ref<number | null>(10);
  const requiredFreeGb = ref(2.4);
  const backgroundMode = ref(false);
  const showCloseGuard = ref(false);
  const failures = ref<ProductionFailureItem[]>([]);
  const lastPreservedNote = ref<string | null>(null);
  const lastSeq = ref(0);
  const lastBackendError = ref<string | null>(null);

  // Review state (ZK-08)
  const issues = ref<DemoReviewIssue[]>(createDemoReviewIssues());
  const scenes = ref<DemoReviewScene[]>(createDemoReviewScenes());
  const activeReviewSeekMs = ref<number | null>(null);
  const staleReportInvalidated = ref(false);
  const lastQcReport = ref<QcReportResult | null>(null);

  // Export state (ZK-08)
  const duplicateFileDetected = ref(true);
  const collisionStrategy = ref<'new_version' | 'rename' | 'overwrite'>('new_version');
  const exportCompleted = ref(false);
  const exportedFileName = ref('工业现场安全巡检_v2.mp4（M1 模拟清单）');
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

  const canExport = computed(
    () =>
      unresolvedBlockingCount.value === 0 &&
      scenes.value.length > 0 &&
      reviewedSceneCount.value === scenes.value.length &&
      !staleReportInvalidated.value
  );

  async function startBackendJob(projectId: string, kind: string): Promise<boolean> {
    lastBackendError.value = null;
    const epoch = projectEpoch;
    const res = await startJob(projectId, kind);
    if (epoch !== projectEpoch) return false;
    if (!res.ok) {
      lastBackendError.value = res.error.message;
      return false;
    }
    activeJobId.value = res.data.job_id;
    lastSeq.value = res.data.last_seq;
    state.value = 'running';
    currentStage.value = `后台任务运行中（${res.data.kind}）`;

    const eventsRes = await fetchJobEvents(res.data.job_id, 0);
    if (epoch !== projectEpoch) return false;
    if (eventsRes.ok && eventsRes.data.length > 0) {
      const latest = eventsRes.data[eventsRes.data.length - 1];
      if (latest) {
        lastSeq.value = latest.seq;
        currentUnitLabel.value = `${latest.stage} · ${latest.status}`;
      }
    }
    return true;
  }

  async function runBackendMachineQc(payload: {
    expected_plan_sha256: string;
    actual_plan_sha256: string;
    video_decodable: boolean;
    black_frame_at_ms: number | null;
    expected_unit_ids: string[];
    present_wav_unit_ids: string[];
    srt_content: string;
  }): Promise<boolean> {
    lastBackendError.value = null;
    const epoch = projectEpoch;
    const res = await runMachineQc(payload);
    if (epoch !== projectEpoch) return false;
    if (!res.ok) {
      lastQcReport.value = null;
      lastBackendError.value = res.error.message;
      return false;
    }
    lastQcReport.value = res.data;
    return res.data.passed;
  }

  async function runBackendExport(payload: {
    bundleName: string;
    sourceFiles: Array<[string, string]>;
    outputParentDir: string;
    mediaBundleSha256: string;
    reviewer: string;
  }): Promise<boolean> {
    if (!canExport.value) {
      lastBackendError.value = '尚未完成全部主审场景，禁止导出';
      return false;
    }
    lastBackendError.value = null;
    const policy: BackendCollisionPolicy =
      collisionStrategy.value === 'overwrite' ? 'Overwrite' : 'NewVersion';
    const epoch = projectEpoch;
    const res = await deliverExportBundle({
      bundle_name: payload.bundleName,
      source_files: payload.sourceFiles,
      output_parent_dir: payload.outputParentDir,
      collision_policy: policy,
      current_media_bundle_sha256: payload.mediaBundleSha256,
      primary_review: {
        reviewer: payload.reviewer,
        approved: true,
        reviewed_scene_count: reviewedSceneCount.value,
        total_scene_count: scenes.value.length,
        media_bundle_sha256: payload.mediaBundleSha256,
      },
    });
    if (epoch !== projectEpoch) return false;
    if (!res.ok) {
      lastBackendError.value = res.error.message;
      return false;
    }
    exportCompleted.value = true;
    lastExportTargetDir.value = res.data.target_dir;
    exportedFileName.value = res.data.target_dir;
    return true;
  }

  function startSimulation(options?: { unknownTotal?: boolean }) {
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
    if (state.value !== 'running') return;
    state.value = 'pausing';
    currentStage.value = '本段完成后暂停';
  }

  function finishSafePause() {
    if (state.value === 'pausing') {
      state.value = 'paused';
      currentStage.value = '已在安全边界暂停';
      lastPreservedNote.value = `已保留前 ${doneCount.value} 段成果，恢复后从下一段继续。`;
    }
  }

  function resumeProduction() {
    if (state.value === 'paused' || state.value === 'interrupted' || state.value === 'low_disk') {
      state.value = 'running';
      currentStage.value = '已从断点恢复（M1 模拟）';
      lastSeq.value += 1;
    }
  }

  function simulateInterruption() {
    state.value = 'interrupted';
    currentStage.value = '任务意外中断，可从断点恢复';
    failures.value.push({
      id: `fail-${Date.now()}`,
      page: Math.max(1, Math.min(8, doneCount.value + 1)),
      unitId: `u-0${Math.max(1, Math.min(9, doneCount.value + 1))}`,
      reason: '子进程在渲染阶段异常退出（M1 故障演练）',
      logAnchor: 'logs/job-sim-001.log#L48',
    });
    lastPreservedNote.value = `已完成的前 ${doneCount.value} 段已安全落盘，无需从头重跑。`;
  }

  function simulateLowDisk() {
    state.value = 'low_disk';
    currentStage.value = `空间不足：还需约 ${requiredFreeGb.value.toFixed(1)} GB，可从本段继续`;
    lastPreservedNote.value = `已保留前 ${doneCount.value} 段产物，释放空间或更换工作目录后可继续。`;
  }

  function cancelKeepCompleted() {
    state.value = 'cancelled';
    currentStage.value = '已取消后续任务';
    lastPreservedNote.value = `已保留前 ${doneCount.value} 段已完成内容，未删除任何已有文件。`;
    showCloseGuard.value = false;
  }

  function stayInBackground() {
    backgroundMode.value = true;
    showCloseGuard.value = false;
  }

  function reopenFromBackground() {
    backgroundMode.value = false;
  }

  function selectIssueForReview(issue: DemoReviewIssue) {
    // Jump to [t - 2000ms, t + 2000ms] window (UI.md)
    activeReviewSeekMs.value = Math.max(0, issue.timestampMs - 2000);
  }

  function resolveIssue(issueId: string, resolution: 'redub' | 'edit_script' | 'confirmed_ok') {
    const item = issues.value.find((i) => i.id === issueId);
    if (!item) return;
    // Hard failure can NEVER be bypassed as "confirmed_ok" (UI.md / ZK-08)
    if (item.hardFailure && resolution === 'confirmed_ok') {
      return;
    }
    item.resolved = true;
    item.resolution = resolution;
  }

  function toggleSceneReviewed(sceneId: string) {
    const sc = scenes.value.find((s) => s.id === sceneId);
    if (!sc) return;
    sc.reviewed = !sc.reviewed;
    if (sc.reviewed) {
      sc.stale = false;
    }
    if (scenes.value.every((s) => !s.stale)) {
      staleReportInvalidated.value = false;
    }
  }

  function simulateStaleReportInvalidation() {
    staleReportInvalidated.value = true;
    for (const sc of scenes.value) {
      if (sc.page >= 4) {
        sc.stale = true;
        sc.reviewed = false;
      }
    }
  }

  function runSimulatedExport() {
    if (!canExport.value) return;
    exportCompleted.value = true;
    exportedFileName.value =
      collisionStrategy.value === 'new_version'
        ? '工业现场安全巡检_v2.mp4（M1 模拟清单）'
        : collisionStrategy.value === 'rename'
          ? '工业现场安全巡检_修订版.mp4（M1 模拟清单）'
          : '工业现场安全巡检.mp4（M1 模拟清单）';
  }

  function resetForProject(demo: boolean) {
    projectEpoch++;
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
    lastQcReport.value = null;
    issues.value = demo ? createDemoReviewIssues() : [];
    scenes.value = demo ? createDemoReviewScenes() : [];
    staleReportInvalidated.value = exportCompleted.value = false;
    duplicateFileDetected.value = demo;
    collisionStrategy.value = 'new_version';
    exportedFileName.value = demo ? '工业现场安全巡检_v2.mp4（M1 模拟清单）' : '';
    lastExportTargetDir.value = null;
  }

  function resetReviewAndExport() {
    issues.value = createDemoReviewIssues();
    scenes.value = createDemoReviewScenes();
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
    lastQcReport,
    unresolvedBlockingCount,
    reviewedSceneCount,
    canExport,
    duplicateFileDetected,
    collisionStrategy,
    exportCompleted,
    exportedFileName,
    lastExportTargetDir,
    isActiveJob,
    startBackendJob,
    runBackendMachineQc,
    runBackendExport,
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
    resolveIssue,
    toggleSceneReviewed,
    simulateStaleReportInvalidation,
    runSimulatedExport,
    resetForProject,
    resetReviewAndExport,
  };
});
