/** Local preview only: no provider client, raw page content or secrets in the IPC payload. */
export interface ScopeDraft {
  demo: boolean;
  source: string;
  provider: string;
  baseUrl: string;
  model: string;
  audience: string;
  teachingStyle: string;
  requirements: string;
  glossary: string;
  maxCalls: number;
  budgetUsd: number;
  pages: Array<{ page: number; text: string[] | null; image: string | null }>;
}

export interface OutboundScopeRequest {
  source_sha256: string;
  provider: string;
  base_url: string;
  model: string;
  task: string;
  context_sha256: string;
  pages: Array<{
    page: number;
    include_text: boolean;
    include_image: boolean;
    text_sha256: string | null;
    image_sha256: string | null;
  }>;
  max_calls: number;
  max_retries: number;
  budget_usd_cents: number;
}

export function serviceHost(baseUrl: string): string | null {
  if (!/^https:\/\/[^/]/.test(baseUrl) || /[\s\\@?#\u0000-\u001f\u007f]/u.test(baseUrl)) return null;
  try {
    const url = new URL(baseUrl);
    return !url.username && !url.password && url.port !== '0' ? url.hostname || null : null;
  } catch {
    return null;
  }
}

export function scopeProblem(draft: ScopeDraft | null): string | null {
  if (!draft || !draft.source || (!draft.demo && !/^[0-9a-f]{64}$/.test(draft.source))) {
    return '当前课件不可用，请检查课件快照或切回本机讲稿。';
  }
  if (!['deepseek', 'qwen', 'openai_compatible'].includes(draft.provider) || !serviceHost(draft.baseUrl) ||
      !draft.model || draft.model.trim() !== draft.model || /[\u0000-\u001f\u007f]/u.test(draft.model)) {
    return '请检查模型名称和 HTTPS 地址，地址中不能带凭据、查询参数或片段。';
  }
  const cents = Math.round(draft.budgetUsd * 100);
  if (!Number.isFinite(draft.budgetUsd) || !Number.isSafeInteger(cents) || cents <= 0 ||
      cents / 100 !== draft.budgetUsd || !Number.isInteger(draft.maxCalls) ||
      draft.maxCalls < 1 || draft.maxCalls > 100) {
    return '请填写有效的正数预算（最多两位小数）和 1 到 100 之间的整数调用次数。';
  }
  if (draft.pages.some(({ page, image }, i) => page !== i + 1 ||
      (image !== null && !/^data:image\/png;base64,./.test(image)))) {
    return '所选页面或图片不可用，请重新核对。';
  }
  return draft.pages.some((p) => p.text !== null || p.image !== null)
    ? null : '请至少选择一页文字或图片。';
}

async function digest(data: string | Uint8Array<ArrayBuffer>): Promise<string> {
  const bytes = typeof data === 'string' ? new TextEncoder().encode(data) : data;
  const hash = await crypto.subtle.digest('SHA-256', bytes);
  return Array.from(new Uint8Array(hash), (b) => b.toString(16).padStart(2, '0')).join('');
}

// This field order is shared with crates/models/src/scope.rs (covered by a common golden vector).
export function scopeSha(request: OutboundScopeRequest): Promise<string> {
  return digest(JSON.stringify(request));
}

function decodeImage(image: string): Uint8Array<ArrayBuffer> {
  const binary = atob(image.slice('data:image/png;base64,'.length));
  if (!binary.length) throw new Error('Empty image');
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

export async function buildScope(
  draft: ScopeDraft,
  isCurrent: () => boolean, task = 'course_draft'
): Promise<OutboundScopeRequest> {
  if (scopeProblem(draft)) throw new Error('Invalid local preview');
  const pages: OutboundScopeRequest['pages'] = [];
  // Bound peak memory to one decoded image. Excluded fields are never hashed or sent to Rust.
  for (const { page, text, image } of draft.pages) {
    if (!isCurrent()) throw new Error('Cancelled preview');
    pages.push({
      page,
      include_text: text !== null,
      include_image: image !== null,
      text_sha256: text === null ? null : await digest(JSON.stringify(text)),
      image_sha256: image === null ? null : await digest(decodeImage(image)),
    });
  }
  return {
    source_sha256: draft.demo ? await digest('demo:' + draft.source) : draft.source,
    provider: draft.provider,
    base_url: draft.baseUrl,
    model: draft.model,
    task,
    context_sha256: await digest(JSON.stringify([
      draft.audience, draft.teachingStyle, draft.requirements, draft.glossary,
    ])),
    pages,
    max_calls: draft.maxCalls,
    max_retries: 1,
    budget_usd_cents: Math.round(draft.budgetUsd * 100),
  };
}
