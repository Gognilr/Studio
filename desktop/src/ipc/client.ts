import { invoke } from '@tauri-apps/api/core';
import { scopeSha, serviceHost, type OutboundScopeRequest } from './scope';
import {
  IPC_PROTOCOL_VERSION,
  type DraftCourse,
  type IpcRequest,
  type IpcResponse,
  type JobEvent,
  type JobSnapshot,
  type ProjectSummary,
  type ProjectWorkspace,
  type RuntimeProbeResult,
} from './types';

export type JobSnapshotResult = JobSnapshot;

export interface DeckSnapshotResult {
  original_name: string;
  snapshot_path: string;
  sha256: string;
  bytes: number;
}

export interface ParsedSlideResult {
  page: number;
  slide_id?: number;
  title: string;
  body_text: string;
  source_notes: string;
  has_chart: boolean;
  has_staticized_animation: boolean;
  missing_image: boolean;
  image_data_url?: string | null;
}

export interface ParsedDeckResult {
  snapshot: DeckSnapshotResult;
  page_count: number;
  slides: ParsedSlideResult[];
}

export interface LegacySpeakerInputPayload {
  id: string;
  display_name: string;
  external_authorized_flag: boolean;
  reference_text: string;
  reference_audio_bytes: number[];
}

export interface VerifiedSpeakerProfileResult {
  id: string;
  display_name: string;
  speaker_rev: number;
  operator_attested_by: string;
  reference_text: string;
  reference_audio_sha256: string;
  reference_duration_ms: number;
  revoked: boolean;
}

export interface ScopeGrantResult {
  preview_only: true;
  scope_sha: string;
  provider: string;
  model: string;
  revoked: boolean;
}

export interface CredentialRecordResult {
  profile_id: string;
  bound_host: string;
  masked_hint: string;
  key_fingerprint: string;
}

export interface ManualImportResult {
  course: DraftCourse;
  missing_pages: number[];
}

export interface FrozenCourseBindingResult {
  course_plan_sha256: string;
  reviewer: string;
  reviewed_page_count: number;
}

export interface SampleManifestResult {
  course_title: string;
  selected_unit_ids: string[];
  includes_opening: boolean;
  includes_hard_terms: boolean;
  includes_qa_pair: boolean;
}

export interface QcReportResult {
  passed: boolean;
  next_state: string;
  checked_units: number;
}

export type BackendCollisionPolicy = 'new_version' | 'overwrite';

export interface ProductionLock {
  project_id: string;
  base_revision: number;
  draft_seq: number;
}

export interface ExportDeliverResult {
  history_recorded?: boolean;
  target_dir: string;
  index: {
    bundle_name: string;
    exported_at: string;
    reviewer: string;
    media_bundle_sha256: string;
    files: Array<{
      relative_path: string;
      sha256: string;
      bytes: number;
    }>;
  };
}

export interface SpeakerBinding {
  speaker_id: string;
  speaker_rev: number;
}

export interface SynthesizePreviewResult extends SpeakerBinding {
  alignment_status?: 'audition_only';
  needs_review: boolean;
  unit_id: string;
  page: number;
  audio_data_url: string;
  duration_ms: number;
  engine: string;
}

export interface AudioExportReceiptResult extends SpeakerBinding {
  script_sha256: string;
  mp3_sha256: string;
  unit_count: number;
  output_dir: string;
  audio_sha256: string;
  duration_ms: number;
  script_chars: number;
  verified: boolean;
}

export interface LegacyInspectionResult {
  format: string;
  title: string;
  status: 'ready_for_read_only_copy' | 'read_only_lossy_warning' | 'unrecognized';
  source_sha256: string | null;
  pptx_sha256: string | null;
  receipt_state: string;
  unit_count: number;
  page_count: number;
  review_bound: boolean;
  explanation: string;
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

function makeRequest<T>(
  body: T,
  meta?: { project_id?: string; base_revision?: number; draft_seq?: number }
): IpcRequest<T> {
  const reqId =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `req-${Date.now()}-${Math.random().toString(16).slice(2)}`;
  return {
    v: IPC_PROTOCOL_VERSION,
    request_id: reqId,
    ...(meta?.project_id ? { project_id: meta.project_id } : {}),
    ...(meta?.base_revision !== undefined ? { base_revision: meta.base_revision } : {}),
    ...(meta?.draft_seq !== undefined ? { draft_seq: meta.draft_seq } : {}),
    body,
  };
}

export async function probeRuntime(options?: {
  simulate_missing_office?: boolean;
  simulate_missing_runtime?: boolean;
}): Promise<IpcResponse<RuntimeProbeResult>> {
  const body = {
    simulate_missing_office: Boolean(options?.simulate_missing_office),
    simulate_missing_runtime: Boolean(options?.simulate_missing_runtime),
  };

  if (isTauriRuntime()) {
    return invoke<IpcResponse<RuntimeProbeResult>>('runtime_probe', {
      req: makeRequest(body),
    });
  }

  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      app_version: '0.1.0-browser-preview',
      os: 'browser',
      arch: 'web',
      read_only_store: false,
      capabilities: [
        {
          id: 'webview2',
          label: '桌面原生 WebView2 容器',
          level: 'required',
          status: 'degraded',
          detail: '当前在纯浏览器预览模式运行（非 Tauri WebView2）。',
          repair_hint: '在 Windows 终端执行 cargo tauri dev 启动真实桌面窗口。',
        },
        {
          id: 'office_com',
          label: 'PowerPoint 高保真自动导页',
          level: 'degradable',
          status: body.simulate_missing_office ? 'missing' : 'not_probed',
          detail: body.simulate_missing_office
            ? '已模拟缺少 Office，可改用逐页 PNG 导入。'
            : '浏览器模式不探测本机 Office COM。',
          repair_hint: '安装 PowerPoint 或导入逐页 1920x1080 PNG。',
        },
        {
          id: 'bundled_python',
          label: '私有离线 Python 与声音模型',
          level: 'degradable',
          status: body.simulate_missing_runtime ? 'missing' : 'not_probed',
          detail: body.simulate_missing_runtime
            ? '已模拟缺少离线模型包，可继续编辑讲稿。'
            : '浏览器模式不探测本机离线引擎。',
          repair_hint: '运行 scripts/doctor.ps1 与 scripts/verify_runtime.py。',
        },
      ],
    },
  };
}

export async function listProjects(includeArchived = false): Promise<IpcResponse<ProjectSummary[]>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<ProjectSummary[]>>('project_list', { includeArchived });
  }
  return { ok: true, data: [], revision: null, draft_seq: null };
}

export async function setProjectArchived(row: ProjectSummary, archived: boolean): Promise<IpcResponse<string>> {
  if (!isTauriRuntime()) return noProjectStore();
  return invoke<IpcResponse<string>>('project_set_archived', {
    req: makeRequest({ archived, expected_update: row.updated_at }, { project_id: row.id }),
  });
}

export interface OpenProjectResult {
  project: ProjectSummary;
  draft: DraftCourse;
  read_only: boolean;
  workspace: ProjectWorkspace | null;
  deck: ParsedDeckResult | null;
}

function noProjectStore(): IpcResponse<never> {
  return {
    ok: false,
    error: {
      code: 'NO_PROJECT_STORE',
      stage: 'project',
      retryable: false,
      page: null,
      unit_id: null,
      message: '浏览器预览未连接本机项目库，无法读取或保存项目。',
      action: '请在桌面端打开。',
      trace_id: 'browser-preview',
    },
  };
}

export async function openProject(projectId: string): Promise<IpcResponse<OpenProjectResult>> {
  if (!isTauriRuntime()) return noProjectStore();
  return invoke<IpcResponse<OpenProjectResult>>('project_open', {
    req: makeRequest({}, { project_id: projectId }),
  });
}

export async function saveProjectWorkspace(
  projectId: string,
  revision: number,
  draftSeq: number,
  workspace: ProjectWorkspace
): Promise<IpcResponse<number>> {
  if (!isTauriRuntime()) return noProjectStore();
  return invoke<IpcResponse<number>>('project_save_workspace', {
    req: makeRequest(workspace, { project_id: projectId, base_revision: revision, draft_seq: draftSeq }),
  });
}

export async function createProject(payload: {
  title: string;
  source_sha256: string;
  draft: DraftCourse;
}): Promise<IpcResponse<ProjectSummary>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<ProjectSummary>>('project_create', {
      req: makeRequest(payload),
    });
  }
  return noProjectStore();
}

export async function saveDraft(
  projectId: string,
  baseRevision: number,
  draftSeq: number,
  draft: DraftCourse
): Promise<IpcResponse<number>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<number>>('draft_save', {
      req: makeRequest(
        { draft },
        { project_id: projectId, base_revision: baseRevision, draft_seq: draftSeq }
      ),
    });
  }
  return noProjectStore();
}

export async function startJob(
  lock: ProductionLock,
  kind: 'full_render'
): Promise<IpcResponse<JobSnapshotResult>> {
  if (!isTauriRuntime()) return noProjectStore();
  return invoke<IpcResponse<JobSnapshotResult>>('job_start', {
    req: makeRequest({ kind }, lock),
  });
}

export async function fetchJobEvents(
  lock: ProductionLock,
  jobId: string,
  afterSeq: number
): Promise<IpcResponse<JobEvent[]>> {
  if (!isTauriRuntime()) return noProjectStore();
  return invoke<IpcResponse<JobEvent[]>>('job_events', {
    req: makeRequest({ job_id: jobId, after_seq: afterSeq }, lock),
  });
}

export async function snapshotDeck(
  sourcePath: string,
  projectSlug: string
): Promise<IpcResponse<DeckSnapshotResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<DeckSnapshotResult>>('deck_snapshot', {
      req: makeRequest({ source_path: sourcePath, project_slug: projectSlug }),
    });
  }
  const fileName = sourcePath.split(/[\\/]/).pop() || 'course.pptx';
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      original_name: fileName,
      snapshot_path: `preview://decks/${projectSlug}/${fileName}`,
      sha256: `preview-deck-sha-${fileName.length}`,
      bytes: 102400,
    },
  };
}

export async function importDeckBytes(
  fileName: string,
  bytesBase64: string,
  projectSlug: string
): Promise<IpcResponse<ParsedDeckResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<ParsedDeckResult>>('deck_import_bytes', {
      req: makeRequest({
        file_name: fileName,
        bytes_base64: bytesBase64,
        project_slug: projectSlug,
      }),
    });
  }
  return noProjectStore();
}

interface SlideImageReceipt {
  page: number;
  slide_id: number;
  source_sha256: string;
  sha256: string;
  width: number;
  height: number;
  aspect_mismatch: boolean;
}

export async function stageDeckImage(input: {
  source_slug: string;
  source_sha256: string;
  page: number;
  slide_id: number;
  bytes_base64: string;
}): Promise<IpcResponse<SlideImageReceipt>> {
  if (!isTauriRuntime()) return noProjectStore();
  return invoke<IpcResponse<SlideImageReceipt>>('deck_stage_image', { req: makeRequest(input) });
}

export async function listSpeakers(): Promise<IpcResponse<VerifiedSpeakerProfileResult[]>> {
  if (!isTauriRuntime()) {
    return { ok: true, revision: null, draft_seq: null, data: [] };
  }
  try {
    return await invoke<IpcResponse<VerifiedSpeakerProfileResult[]>>('speaker_list');
  } catch {
    return { ok: true, revision: null, draft_seq: null, data: [] };
  }
}

async function voiceCommand<T>(command: string, payload: unknown): Promise<IpcResponse<T>> {
  const desktop = isTauriRuntime();
  if (desktop) {
    try {
      return await invoke<IpcResponse<T>>(command, { req: makeRequest(payload) });
    } catch {
      // A rejected command is never a browser preview or a successful receipt.
    }
  }
  return {
    ok: false,
    error: {
      code: desktop ? 'VOICE_IPC_REJECTED' : 'DESKTOP_REQUIRED',
      stage: 'voice', retryable: desktop, page: null, unit_id: null,
      message: desktop ? '本机配音请求未完成，请检查桌面端版本和离线组件。' : '浏览器预览不支持授权或合成，请使用本机桌面端。',
      action: '在桌面端检查离线组件', trace_id: desktop ? 'voice-ipc' : 'browser-preview',
    },
  };
}

export async function importSpeaker(payload: {
  input: LegacySpeakerInputPayload;
  operator_confirmed: boolean;
  operator_name: string;
}): Promise<IpcResponse<VerifiedSpeakerProfileResult>> {
  return voiceCommand('speaker_import', payload);
}

export async function revokeSpeaker(speakerId: string): Promise<IpcResponse<number>> {
  return voiceCommand('speaker_revoke', { speaker_id: speakerId });
}

export async function storeModelKey(
  profileId: string,
  baseUrl: string,
  rawSecret: string
): Promise<IpcResponse<CredentialRecordResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<CredentialRecordResult>>('model_store_key', {
      req: makeRequest({ profile_id: profileId, base_url: baseUrl, raw_secret: rawSecret }),
    });
  }
  const host = serviceHost(baseUrl);
  if (!host || !rawSecret.trim()) {
    return {
      ok: false,
      error: {
        code: 'CREDENTIAL_STORE_FAILED',
        stage: null,
        retryable: false,
        page: null,
        unit_id: null,
        message: '仅允许 HTTPS 服务端点',
        action: '请检查 Base URL',
        trace_id: 'browser-preview',
      },
    };
  }
  const tail = rawSecret.trim().length > 4 ? rawSecret.trim().slice(-4) : '****';
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      profile_id: profileId,
      bound_host: host,
      masked_hint: `****${tail}`,
      key_fingerprint: 'browser-preview-fp',
    },
  };
}

export async function authorizeOutboundScope(
  payload: OutboundScopeRequest
): Promise<IpcResponse<ScopeGrantResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<ScopeGrantResult>>('model_authorize_scope', {
      req: makeRequest(payload),
    });
  }
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      preview_only: true,
      scope_sha: await scopeSha(payload),
      provider: payload.provider,
      model: payload.model,
      revoked: false,
    },
  };
}

export async function importMarkdownScript(payload: {
  title: string;
  audience: string;
  source_sha256: string;
  deck_page_count: number;
  markdown: string;
}): Promise<IpcResponse<ManualImportResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<ManualImportResult>>('director_import_markdown', {
      req: makeRequest(payload),
    });
  }
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      course: {
        schema_version: 1,
        title: payload.title,
        audience: payload.audience,
        source_sha256: payload.source_sha256,
        page_count: Math.max(1, payload.deck_page_count),
        chapters: [{ id: 1, title: '第一章' }],
        core_items: [{ id: 'c-01', page: 1, text: '核心要点' }],
        critical_phrases: [],
        protected_terms: [],
        units: [
          {
            id: 'u-01',
            page: 1,
            chapter: 1,
            kind: 'lecture',
            narration: payload.markdown.trim() || '预览导入讲稿',
            core_ids: ['c-01'],
            reference: 'neutral',
            speed: 1.0,
            temperature: 0.7,
            pause_after_ms: 400,
            thinking_ms: 0,
            seed: 42,
            locked: false,
          },
        ],
      },
      missing_pages: [],
    },
  };
}

export async function freezeCourse(payload: {
  course: DraftCourse;
  reviewer: string;
  reviewed_pages: number[];
}): Promise<IpcResponse<FrozenCourseBindingResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<FrozenCourseBindingResult>>('director_freeze_course', {
      req: makeRequest(payload),
    });
  }
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      course_plan_sha256: `preview-plan-sha-${payload.reviewed_pages.length}`,
      reviewer: payload.reviewer,
      reviewed_page_count: payload.reviewed_pages.length,
    },
  };
}

export async function selectSampleManifest(
  course: DraftCourse,
  extraIds: string[] = []
): Promise<IpcResponse<SampleManifestResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<SampleManifestResult>>('media_select_sample', {
      req: makeRequest({ course, extra_ids: extraIds }),
    });
  }
  const firstId = course.units[0]?.id;
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      course_title: course.title,
      selected_unit_ids: firstId ? [firstId, ...extraIds] : extraIds,
      includes_opening: Boolean(firstId),
      includes_hard_terms: false,
      includes_qa_pair: false,
    },
  };
}

// Decoder findings, media paths, and approval records belong to native receipt
// storage. Browser preview has no such authority; never mint synthetic success.
export async function runMachineQc(
  lock: ProductionLock, jobId: string
): Promise<IpcResponse<QcReportResult>> {
  if (!isTauriRuntime()) return noProjectStore();
  return invoke<IpcResponse<QcReportResult>>('media_run_qc', {
    req: makeRequest({ job_id: jobId }, lock),
  });
}

export interface MediaReviewInfo {
  job_id: string;
  qc_receipt_id: string;
  scene_ids: string[];
  reviewed: boolean;
}

async function mediaCommand<T>(command: string, lock: ProductionLock, body: object): Promise<IpcResponse<T>> {
  if (!isTauriRuntime()) return noProjectStore();
  return invoke<IpcResponse<T>>(command, { req: makeRequest(body, lock) });
}
export interface SampleRenderResult {
  job_id: string;
  scene_ids: string[];
  duration_ms: number;
}
export interface SampleCue { scene_id: string; text: string; start_ms: number; end_ms: number; }
export interface SampleStreamInfo {
  job_id: string;
  bytes: number;
  sha256: string;
  duration_ms: number;
  cues: SampleCue[];
  peaks: number[];
}
export interface SampleStreamChunk { job_id: string; offset: number; bytes_base64: string; }
export function fetchSampleStreamInfo(lock: ProductionLock, job_id: string) {
  return mediaCommand<SampleStreamInfo>('media_sample_stream_info', lock, { job_id });
}
export function readSampleStreamChunk(lock: ProductionLock, job_id: string, offset: number) {
  return mediaCommand<SampleStreamChunk>('media_sample_read_chunk', lock, { job_id, offset });
}
export interface ProjectResumeMedia {
  sample: SampleRenderResult | null;
  production: JobSnapshotResult | null;
}
export function resumeProjectMedia(lock: ProductionLock) {
  return mediaCommand<ProjectResumeMedia>('project_resume_media', lock, {});
}
export function makeNativeSample(lock: ProductionLock, extra_ids: string[]) {
  return mediaCommand<SampleRenderResult>('media_make_sample', lock, { extra_ids });
}
export function openNativeSample(lock: ProductionLock, job_id: string) {
  return mediaCommand<boolean>('media_open_sample', lock, { job_id });
}
export function controlJob(lock: ProductionLock, job_id: string, action: 'pause' | 'resume' | 'cancel') {
  return mediaCommand<boolean>('job_control', lock, { job_id, action });
}
export interface ReviewSceneFrame {
  label: string;
  time_ms: number;
  jpeg_base64: string;
}
export interface ReviewSceneResult {
  scene_id: string;
  frames: ReviewSceneFrame[];
}
export function fetchReviewScene(lock: ProductionLock, job_id: string, scene_id: string) {
  return mediaCommand<ReviewSceneResult>('media_review_scene', lock, { job_id, scene_id });
}
export function fetchMediaReview(lock: ProductionLock, job_id: string) {
  return mediaCommand<MediaReviewInfo>('media_review_info', lock, { job_id });
}
export function openMediaCandidate(lock: ProductionLock, job_id: string) {
  return mediaCommand<boolean>('media_open_candidate', lock, { job_id });
}
export function submitMediaReview(lock: ProductionLock, body: {
  job_id: string; qc_receipt_id: string; reviewed_scene_ids: string[]; reviewer: string;
  continuous_listening: boolean; continuous_watching: boolean;
}) {
  return mediaCommand<boolean>('media_primary_review', lock, body);
}
export function pickExportDir(lock: ProductionLock, job_id: string) {
  return mediaCommand<string>('export_pick_dir', lock, { job_id });
}

export async function deliverExportBundle(lock: ProductionLock, payload: {
  job_id: string;
  bundle_name: string;
  output_dir_token: string;
  collision_policy: BackendCollisionPolicy;
  confirmed_index_sha256: string | null;
  qc_receipt_id: string;
}): Promise<IpcResponse<ExportDeliverResult>> {
  if (!isTauriRuntime()) return noProjectStore();
  return invoke<IpcResponse<ExportDeliverResult>>('export_deliver_bundle', {
    req: makeRequest(payload, lock),
  });
}

export async function synthesizePreviewAudio(payload: SpeakerBinding & {
  unit_id: string;
  page: number;
  text: string;
  speed?: number;
}): Promise<IpcResponse<SynthesizePreviewResult>> {
  return voiceCommand('media_synthesize_preview', { ...payload, speed: payload.speed ?? 1.0 });
}

export async function exportStandaloneAudio(payload: SpeakerBinding & {
  full_script: string;
  glossary: string;
}): Promise<IpcResponse<AudioExportReceiptResult>> {
  return voiceCommand('media_export_audio', payload);
}

export async function inspectLegacyProject(
  dirPath: string
): Promise<IpcResponse<LegacyInspectionResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<LegacyInspectionResult>>('legacy_inspect_project', {
      req: makeRequest({ dir_path: dirPath }),
    });
  }
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      format: 'browser_preview',
      title: dirPath || '未选择目录',
      status: 'unrecognized',
      source_sha256: null, pptx_sha256: null, receipt_state: 'none', unit_count: 0, page_count: 0,
      review_bound: false,
      explanation: '浏览器预览模式不读取本地磁盘目录，请在 Windows 桌面端运行。',
    },
  };
}

export interface LegacyCopySummary {
  project_id: string;
  title: string;
  format: string;
  status: 'imported_read_only_copy';
  source_sha256: string;
  pptx_sha256: string | null;
  receipt_state: string;
  can_fork: boolean;
  unit_count: number;
  page_count: number;
  explanation: string;
}
export interface LegacyCopy extends LegacyCopySummary {
  units: Array<{ id: string; page: number; chapter: number; title?: string; narration: string }>;
  warnings: string[];
}
export function pickLegacyFolder() {
  if (!isTauriRuntime()) return Promise.resolve(noProjectStore());
  return invoke<IpcResponse<{dir_path:string;display_name:string}>>('legacy_pick_folder', {req:makeRequest({})});
}
export function importLegacyProject(dir_path: string, expected_sha256: string) {
  if (!isTauriRuntime()) return Promise.resolve(noProjectStore());
  return invoke<IpcResponse<LegacyCopySummary>>('legacy_import_project', {req:makeRequest({dir_path,expected_sha256})});
}
export function listLegacyCopies() {
  if (!isTauriRuntime()) return Promise.resolve(noProjectStore());
  return invoke<IpcResponse<LegacyCopySummary[]>>('legacy_list_copies', {req:makeRequest({})});
}
export function openLegacyCopy(project_id: string) {
  if (!isTauriRuntime()) return Promise.resolve(noProjectStore());
  return invoke<IpcResponse<LegacyCopy>>('legacy_open_copy', {req:makeRequest({project_id})});
}
export function forkLegacyCopy(project_id: string, expected_sha256: string) {
  if (!isTauriRuntime()) return Promise.resolve(noProjectStore());
  return invoke<IpcResponse<ProjectSummary>>('legacy_fork_copy', {req:makeRequest({project_id,expected_sha256})});
}
export function rebindProjectSource(lock: ProductionLock, body: {file_name:string;bytes_base64:string;expected_source_sha256:string}) {
  return mediaCommand<OpenProjectResult>('project_rebind_source',lock,body);
}
export function forkProjectRevision(lock: ProductionLock) {
  return mediaCommand<OpenProjectResult>('project_fork_revision',lock,{});
}

export interface ProjectDeliveryHistoryEntry {
  delivered_at: string;
  version: number;
  seq: number;
  files: string[];
  delivery_name: string;
}
export function fetchProjectDeliveryHistory(lock: ProductionLock) {
  return mediaCommand<ProjectDeliveryHistoryEntry[]>('project_delivery_history',lock,{});
}
