import { defineStore } from 'pinia';
import { ref } from 'vue';
import { isTauriRuntime, listProjects, openProject, probeRuntime } from '../ipc/client';
import type {
  CourseStage,
  IpcErrorBody,
  JobEvent,
  ProjectSummary,
  RuntimeProbeResult,
} from '../ipc/types';

export interface JobStreamState {
  jobId: string;
  projectId: string;
  revision: number;
  lastSeq: number;
  status: string;
  stage: string;
  done: number;
  total: number | null;
  needsGapRecovery: boolean;
}

export const useStudioStore = defineStore('studio', () => {
  const activeStep = ref<CourseStage>('intake');
  const runtimeMode = ref<'tauri_webview' | 'browser_preview'>(
    isTauriRuntime() ? 'tauri_webview' : 'browser_preview'
  );
  const probe = ref<RuntimeProbeResult | null>(null);
  const projects = ref<ProjectSummary[]>([]);
  const lastError = ref<IpcErrorBody | null>(null);
  const jobStreams = ref<Record<string, JobStreamState>>({});

  const opening = ref(false);
  const openError = ref('');
  let listGeneration = 0;

  function rememberProject(project: ProjectSummary) {
    listGeneration++;
    projects.value = [project, ...projects.value.filter((p) => p.id !== project.id)];
  }

  async function loadProject(id: string) {
    if (opening.value) return null;
    opening.value = true;
    openError.value = '';
    try {
      const res = await openProject(id);
      if (!res.ok) {
        openError.value = res.error.message;
        return null;
      }
      const { project, draft } = res.data;
      if (project.id !== id || project.archived_at || !res.revision || project.active_rev !== res.revision ||
          !res.draft_seq || !Number.isSafeInteger(res.draft_seq) || res.draft_seq < 1 ||
          project.source_sha !== draft.source_sha256 || draft.schema_version !== 1 || !draft.units.length) {
        openError.value = '项目、版本、来源或讲稿校验失败，未载入。';
        return null;
      }
      rememberProject(project);
      return { data: res.data, seq: res.draft_seq };
    } catch (err) {
      openError.value = `无法读取项目：${String(err)}`;
      return null;
    } finally {
      opening.value = false;
    }
  }

  async function refreshDiagnostics(options?: {
    simulate_missing_office?: boolean;
    simulate_missing_runtime?: boolean;
  }) {
    lastError.value = null;
    try {
      const res = await probeRuntime(options);
      if (res.ok) probe.value = res.data;
      else lastError.value = res.error;
    } catch (err) {
      openError.value = `无法连接桌面服务：${String(err)}`;
    }
  }

  async function refreshProjects() {
    const ticket = ++listGeneration;
    try {
      const res = await listProjects();
      if (ticket !== listGeneration) return;
      if (res.ok) projects.value = res.data;
      else lastError.value = res.error;
    } catch (err) {
      if (ticket === listGeneration) openError.value = `读取项目库失败：${String(err)}`;
    }
  }

  /**
   * Apply an incoming `studio://job` event with strict revision isolation,
   * duplicate/out-of-order rejection, and gap detection.
   */
  function ingestJobEvent(ev: JobEvent, activeProjectId?: string, activeRevision?: number): boolean {
    if (activeProjectId && ev.project_id !== activeProjectId) {
      return false;
    }
    if (activeRevision !== undefined && ev.revision !== activeRevision) {
      return false;
    }
    const existing = jobStreams.value[ev.job_id];
    if (existing && ev.seq <= existing.lastSeq) {
      return false;
    }
    const gap = existing ? ev.seq > existing.lastSeq + 1 : ev.seq > 1;
    jobStreams.value[ev.job_id] = {
      jobId: ev.job_id,
      projectId: ev.project_id,
      revision: ev.revision,
      lastSeq: ev.seq,
      status: ev.status,
      stage: ev.stage,
      done: ev.done,
      total: ev.total,
      needsGapRecovery: gap,
    };
    return true;
  }

  return {
    activeStep,
    runtimeMode,
    probe,
    projects,
    rememberProject,
    loadProject,
    opening,
    openError,
    lastError,
    jobStreams,
    refreshDiagnostics,
    refreshProjects,
    ingestJobEvent,
  };
});
