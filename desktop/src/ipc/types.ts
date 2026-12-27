export const IPC_PROTOCOL_VERSION = 1 as const;

export type CourseStage = 'intake' | 'script' | 'sample' | 'produce' | 'review' | 'delivered';
export type VoiceTone = 'neutral' | 'explanation' | 'question' | 'emphasis' | 'closing' | 'terms';
export type UnitKind = 'lecture' | 'question' | 'answer' | 'summary';
export type MarkKind = 'underline' | 'circle' | 'check' | 'bracket';

export interface IpcRequest<T> {
  v: typeof IPC_PROTOCOL_VERSION;
  request_id: string;
  project_id?: string;
  base_revision?: number;
  draft_seq?: number;
  body: T;
}

export interface IpcErrorBody {
  code: string;
  stage: string | null;
  retryable: boolean;
  page: number | null;
  unit_id: string | null;
  message: string;
  action: string | null;
  trace_id: string;
}

export type IpcResponse<T> =
  | {
      ok: true;
      data: T;
      revision: number | null;
      draft_seq: number | null;
    }
  | {
      ok: false;
      error: IpcErrorBody;
    };

export interface CapabilityItem {
  id: string;
  label: string;
  level: 'required' | 'degradable' | string;
  status: 'ok' | 'degraded' | 'missing' | 'not_probed' | string;
  detail: string;
  repair_hint: string;
}

export interface RuntimeProbeResult {
  app_version: string;
  os: string;
  arch: string;
  read_only_store: boolean;
  capabilities: CapabilityItem[];
}

export interface ProjectSummary {
  id: string;
  title: string;
  root_ref: string;
  source_sha: string;
  active_rev: number;
  last_good_rev: number | null;
  last_step: CourseStage | string;
  last_unit: string | null;
  updated_at: string;
  archived_at: string | null;
}

export interface QuizCard {
  question: string;
  options: string[];
  answer?: string;
  takeaway?: string;
}

export interface DraftChapter {
  id: number;
  title: string;
}

export interface DraftCoreItem {
  id: string;
  page: number;
  text: string;
  source_id?: string;
  quote?: string;
}

export interface DraftUnit {
  id: string;
  page: number;
  chapter: number;
  kind: UnitKind;
  narration: string;
  tts_input?: string;
  core_ids: string[];
  reference: VoiceTone;
  speed: number;
  temperature: number;
  pause_after_ms: number;
  thinking_ms: number;
  seed: number;
  locked: boolean;
  question_id?: string;
  card?: QuizCard;
  // Preserve the Rust draft's existing visuals verbatim when only editing narration.
  visual?: {
    image?: string;
    marks: Array<{
      target: string;
      box: [number, number, number, number];
      kind: MarkKind;
      color: string;
      anchor?: string;
      start_ms?: number;
      draw_ms: number;
      end_ms?: number;
    }>;
    board?: {
      title: string;
      flow: boolean;
      items: Array<{ text: string; anchor?: string; start_ms?: number; draw_ms?: number; end_ms?: number }>;
    };
  };
}

/** Editor-only state. Never a speaker grant, an approval, a job receipt or an audio cache. */
export interface ProjectWorkspace {
  source_slug: string | null;
  speaker_id?: string;
  speaker_rev?: number;
  slide_images?: Record<number, string>;
  last_unit: string | null;
  last_step: 'intake' | 'script';
  teaching_style: 'practical' | 'concise' | 'interactive';
  reviewed_ids: string[];
  review_bindings?: Record<string,string>;
  model_sources?: Record<string,string>;
  annotations: Array<{
    id: string;
    kind?: 'circle' | 'underline' | 'highlight' | 'arrow';
    page: number;
    unitId: string;
    label: string;
    triggerWord: string;
    coordinateSpace?: 'image-v1';
    x: number;
    y: number;
    w: number;
    h: number;
  }>;
}

export interface DraftCourse {
  schema_version: 1;
  title: string;
  audience: string;
  source_sha256: string;
  page_count: number;
  chapters: DraftChapter[];
  core_items: DraftCoreItem[];
  units: DraftUnit[];
  critical_phrases: string[];
  protected_terms: string[];
}

export interface JobEvent {
  v: number;
  job_id: string;
  project_id: string;
  revision: number;
  seq: number;
  stage: string;
  status: string;
  unit_id: string | null;
  done: number;
  total: number | null;
  event: string;
  at_ms: number;
}

export interface JobSnapshot {
  job_id: string;
  project_id: string;
  revision: number;
  kind: string;
  state: string;
  attempt: number;
  last_seq: number;
  error_code: string | null;
}
