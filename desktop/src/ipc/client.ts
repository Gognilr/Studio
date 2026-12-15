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
  reference_duration_ms: number;
  reference_audio_bytes: number[];
}

export interface VerifiedSpeakerProfileResult {
  id: string;
  display_name: string;
  speaker_rev: number;
  operator_attested_by: string;
  reference_sha256: string;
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

export type BackendCollisionPolicy = 'NewVersion' | 'Overwrite';

export interface PrimaryReviewAttestationPayload {
  reviewer: string;
  approved: boolean;
  reviewed_scene_count: number;
  total_scene_count: number;
  media_bundle_sha256: string;
}

export interface ExportDeliverResult {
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

export interface SynthesizePreviewResult {
  unit_id: string;
  page: number;
  audio_data_url: string;
  duration_ms: number;
  engine: string;
}

export interface AudioExportReceiptResult {
  audio_sha256: string;
  duration_ms: number;
  script_chars: number;
  verified: boolean;
}

export interface LegacyInspectionResult {
  format: string;
  title: string;
  status: 'imported_read_only_copy' | 'read_only_lossy_warning' | 'unrecognized';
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

export async function listProjects(): Promise<IpcResponse<ProjectSummary[]>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<ProjectSummary[]>>('project_list');
  }
  return { ok: true, data: [], revision: null, draft_seq: null };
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
  projectId: string,
  kind: string
): Promise<IpcResponse<JobSnapshotResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<JobSnapshotResult>>('job_start', {
      req: makeRequest({ kind }, { project_id: projectId }),
    });
  }
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      job_id: `job-preview-${Date.now()}`,
      project_id: projectId,
      revision: 1,
      kind,
      state: 'running',
      attempt: 1,
      last_seq: 1,
      error_code: null,
    },
  };
}

export async function fetchJobEvents(
  jobId: string,
  afterSeq: number
): Promise<IpcResponse<JobEvent[]>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<JobEvent[]>>('job_events', {
      req: makeRequest({ job_id: jobId, after_seq: afterSeq }),
    });
  }
  return { ok: true, data: [], revision: null, draft_seq: null };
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

export async function importSpeaker(payload: {
  input: LegacySpeakerInputPayload;
  operator_confirmed: boolean;
  operator_name: string;
}): Promise<IpcResponse<VerifiedSpeakerProfileResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<VerifiedSpeakerProfileResult>>('speaker_import', {
      req: makeRequest(payload),
    });
  }
  if (!payload.operator_confirmed) {
    return {
      ok: false,
      error: {
        code: 'SPEAKER_IMPORT_REJECTED',
        stage: null,
        retryable: false,
        page: null,
        unit_id: null,
        message: '必须由操作员在应用内明确确认授权后才能导入讲师声音',
        action: '请勾选授权确认并填写确认人',
        trace_id: 'browser-preview',
      },
    };
  }
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      id: payload.input.id,
      display_name: payload.input.display_name,
      speaker_rev: 1,
      operator_attested_by: payload.operator_name,
      reference_sha256: `preview-spk-sha-${payload.input.id}`,
      reference_duration_ms: payload.input.reference_duration_ms,
      revoked: false,
    },
  };
}

export async function revokeSpeaker(speakerId: string): Promise<IpcResponse<number>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<number>>('speaker_revoke', {
      req: makeRequest({ speaker_id: speakerId }),
    });
  }
  return { ok: true, revision: null, draft_seq: null, data: 2 };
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

export async function runMachineQc(payload: {
  expected_plan_sha256: string;
  actual_plan_sha256: string;
  video_decodable: boolean;
  black_frame_at_ms: number | null;
  expected_unit_ids: string[];
  present_wav_unit_ids: string[];
  srt_content: string;
}): Promise<IpcResponse<QcReportResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<QcReportResult>>('media_run_qc', {
      req: makeRequest(payload),
    });
  }
  if (!payload.video_decodable || payload.black_frame_at_ms !== null) {
    return {
      ok: false,
      error: {
        code: 'QC_FAILED',
        stage: 'qc',
        retryable: false,
        page: null,
        unit_id: null,
        message: '检测到视频不可解码或存在黑帧',
        action: '请查看质检项并重新渲染问题片段',
        trace_id: 'browser-preview',
      },
    };
  }
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      passed: true,
      next_state: 'pending_primary_review',
      checked_units: payload.expected_unit_ids.length,
    },
  };
}

export async function deliverExportBundle(payload: {
  bundle_name: string;
  source_files: Array<[string, string]>;
  output_parent_dir: string;
  collision_policy: BackendCollisionPolicy;
  current_media_bundle_sha256: string;
  primary_review: PrimaryReviewAttestationPayload;
}): Promise<IpcResponse<ExportDeliverResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<ExportDeliverResult>>('export_deliver_bundle', {
      req: makeRequest(payload),
    });
  }
  if (
    !payload.primary_review.approved ||
    payload.primary_review.reviewed_scene_count < payload.primary_review.total_scene_count
  ) {
    return {
      ok: false,
      error: {
        code: 'EXPORT_BLOCKED',
        stage: 'export',
        retryable: false,
        page: null,
        unit_id: null,
        message: '主审场景尚未全部确认，禁止导出',
        action: '请完成全部主审场景后再导出',
        trace_id: 'browser-preview',
      },
    };
  }
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      target_dir: `${payload.output_parent_dir}/${payload.bundle_name}`,
      index: {
        bundle_name: payload.bundle_name,
        exported_at: new Date().toISOString(),
        reviewer: payload.primary_review.reviewer,
        media_bundle_sha256: payload.current_media_bundle_sha256,
        files: payload.source_files.map(([rel]) => ({
          relative_path: rel,
          sha256: `preview-file-sha-${rel}`,
          bytes: 4096,
        })),
      },
    },
  };
}

export async function synthesizePreviewAudio(payload: {
  unit_id: string;
  page: number;
  text: string;
  speed?: number;
}): Promise<IpcResponse<SynthesizePreviewResult>> {
  const reqBody = {
    unit_id: payload.unit_id,
    page: payload.page,
    text: payload.text,
    speed: payload.speed ?? 1.0,
  };
  if (isTauriRuntime()) {
    return invoke<IpcResponse<SynthesizePreviewResult>>('media_synthesize_preview', {
      req: makeRequest(reqBody),
    });
  }
  const estMs = Math.max(1500, Math.min(30000, payload.text.trim().length * 180));
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      unit_id: payload.unit_id,
      page: payload.page,
      audio_data_url: 'data:audio/wav;base64,UklGRiQAAABXQVZFZm10IBAAAAABAAEARKwAAIhYAQACABAAZGF0YQAAAAA=',
      duration_ms: estMs,
      engine: 'browser_preview',
    },
  };
}

export async function exportStandaloneAudio(payload: {
  receipt_guard_passed: boolean;
  audio_bytes: number[];
  duration_ms: number;
  peak_amplitude: number;
  full_script: string;
}): Promise<IpcResponse<AudioExportReceiptResult>> {
  if (isTauriRuntime()) {
    return invoke<IpcResponse<AudioExportReceiptResult>>('media_export_audio', {
      req: makeRequest(payload),
    });
  }
  if (!payload.receipt_guard_passed || !payload.full_script.trim() || payload.duration_ms <= 0) {
    return {
      ok: false,
      error: {
        code: 'STANDALONE_AUDIO_BLOCKED',
        stage: 'audio_export',
        retryable: false,
        page: null,
        unit_id: null,
        message: '独立配音回执校验未通过或讲稿为空',
        action: '请先完成自检与讲稿输入',
        trace_id: 'browser-preview',
      },
    };
  }
  return {
    ok: true,
    revision: null,
    draft_seq: null,
    data: {
      audio_sha256: `preview-audio-sha-${payload.full_script.length}`,
      duration_ms: payload.duration_ms,
      script_chars: payload.full_script.length,
      verified: true,
    },
  };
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
      review_bound: false,
      explanation: '浏览器预览模式不读取本地磁盘目录，请在 Windows 桌面端运行。',
    },
  };
}
