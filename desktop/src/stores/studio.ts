import { defineStore } from 'pinia';
import { computed,ref,reactive } from 'vue';
import { isTauriRuntime, listProjects, openProject, probeRuntime, setProjectArchived } from '../ipc/client';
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
  const listView=reactive({home:{query:'',archived:false,selected:'',top:0,restore:false},library:{query:'',archived:false,selected:'',top:0,restore:false}});
  const listError=ref('');
  const activeStep = ref<CourseStage>('intake');
  const runtimeMode = ref<'tauri_webview' | 'browser_preview'>(
    isTauriRuntime() ? 'tauri_webview' : 'browser_preview'
  );
  const probe = ref<RuntimeProbeResult | null>(null);
  const libraryRows = ref<ProjectSummary[]>([]);
  const projects = computed(() => libraryRows.value.filter((p) => !p.archived_at));
  const updatingArchive = ref(false);
  const archiveNotice = ref('');
  const lastError = ref<IpcErrorBody | null>(null);
  const jobStreams = ref<Record<string, JobStreamState>>({});

  const opening = ref(false);
  const openError = ref('');
  let listGeneration = 0;

  function rememberProject(project: ProjectSummary) {
    listGeneration++;
    libraryRows.value = [project, ...libraryRows.value.filter((p) => p.id !== project.id)];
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
    listError.value='';
    try {
      const res = await listProjects(true);
      if (ticket !== listGeneration) return;
      if (res.ok) libraryRows.value = res.data;
      else listError.value = res.error.message;
    } catch (err) {
      if (ticket === listGeneration) listError.value = `读取项目库失败：${String(err)}`;
    }
  }

  async function changeArchive(row: ProjectSummary, archive: boolean) {
    if (updatingArchive.value || opening.value || probe.value?.read_only_store) return false;
    updatingArchive.value = true;
    archiveNotice.value = '';
    openError.value = '';
    try {
      const res = await setProjectArchived(row, archive);
      if (!res.ok) {
        openError.value = res.error.message;
        if (res.error.code === 'LIBRARY_CONFLICT') await refreshProjects();
        return false;
      }
      archiveNotice.value = archive ? `已归档「${row.title}」。课程文件保留，可在「显示已归档」中恢复。` : `已恢复「${row.title}」到最近项目。`;
      rememberProject({ ...row, updated_at: res.data, archived_at: archive ? res.data : null });
      return true;
    } catch {
      openError.value = '无法确认归档状态，请刷新项目库后重试。';
      await refreshProjects();
      return false;
    } finally {
      updatingArchive.value = false;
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
    listView, listError, activeStep,
    runtimeMode,
    probe,
    projects,
    libraryRows,
    updatingArchive,
    changeArchive,
    archiveNotice,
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
