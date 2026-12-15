import { defineStore } from 'pinia';
import { ref } from 'vue';
import { isTauriRuntime, listProjects, probeRuntime } from '../ipc/client';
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

  async function refreshDiagnostics(options?: {
    simulate_missing_office?: boolean;
    simulate_missing_runtime?: boolean;
  }) {
    lastError.value = null;
    const res = await probeRuntime(options);
    if (res.ok) {
      probe.value = res.data;
    } else {
      lastError.value = res.error;
    }
  }

  async function refreshProjects() {
    const res = await listProjects();
    if (res.ok) {
      projects.value = res.data;
    } else {
      lastError.value = res.error;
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
    lastError,
    jobStreams,
    refreshDiagnostics,
    refreshProjects,
    ingestJobEvent,
  };
});
