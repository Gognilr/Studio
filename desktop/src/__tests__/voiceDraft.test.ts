import { beforeEach, expect, it, vi } from 'vitest';
import { createPinia, setActivePinia } from 'pinia';
import { useVoiceDraftStore } from '../stores/voiceDraft';

const invoke = vi.hoisted(() => vi.fn());
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

const ok = (seq: number, data: unknown = null) => ({ ok: true, data, draft_seq: seq, revision: null });
const blank = { script: '', glossary: '' };
beforeEach(() => {
  vi.useRealTimers();
  vi.stubGlobal('__TAURI_INTERNALS__', {});
  setActivePinia(createPinia());
  invoke.mockReset();
});

it('persists text and glossary together, including whitespace, immediate return and fresh Pinia', async () => {
  const script = '第一段。\n\n第二段。 '.repeat(200);
  const glossary = 'PPT => P-P-T';
  invoke.mockResolvedValueOnce(ok(0, blank)).mockResolvedValueOnce(ok(1)).mockResolvedValueOnce(ok(1, { script, glossary }));
  const draft = useVoiceDraftStore();
  await draft.open();
  draft.script = script;
  draft.glossary = glossary;
  expect(await draft.flush()).toBe(true);
  expect(invoke.mock.calls[1]?.[0]).toBe('voice_draft_save');
  expect(invoke.mock.calls[1]?.[1].req.body).toEqual({ script, glossary });
  expect(invoke.mock.calls[1]?.[1].req.project_id).toBeUndefined();
  expect(useVoiceDraftStore().script).toEqual(script);
  setActivePinia(createPinia());
  const restored = useVoiceDraftStore();
  await restored.open();
  expect(restored).toMatchObject({ script, glossary, dirty: false });
  expect(invoke).toHaveBeenCalledTimes(3);
});

it('coalesces edits while a write is pending and saves an intentional clear', async () => {
  vi.useFakeTimers();
  let ack!: (value: ReturnType<typeof ok>) => void;
  invoke.mockResolvedValueOnce(ok(1, { script: '原文', glossary: '术语' }))
    .mockReturnValueOnce(new Promise(resolve => { ack = resolve; })).mockResolvedValueOnce(ok(3));
  const draft = useVoiceDraftStore();
  await draft.open();
  draft.script = '改稿';
  await vi.advanceTimersByTimeAsync(320);
  expect(draft.saving).toBe(true);
  draft.script = '';
  draft.glossary = '';
  const leaving = draft.flush();
  ack(ok(2));
  expect(await leaving).toBe(true);
  expect(invoke.mock.calls[2]?.[1].req).toMatchObject({ draft_seq: 2, body: blank });
  expect(draft.dirty).toBe(false);
  vi.useRealTimers();
});

it('rejects unreadable or malformed data instead of overwriting it with defaults', async () => {
  invoke.mockRejectedValueOnce('读失败').mockResolvedValueOnce(ok(1, {})).mockResolvedValueOnce(ok(0, blank));
  const draft = useVoiceDraftStore();
  await draft.open();
  expect(draft.ready).toBe(false);
  await draft.open();
  expect(draft.ready).toBe(false);
  expect(draft.error).toBeTruthy();
  await draft.open();
  expect(draft.ready).toBe(true);
  expect(invoke.mock.calls.every(c => c[0] === 'voice_draft_load')).toBe(true);
});

it('blocks leave on failed or mismatched receipt and retries latest edits with previous sequence', async () => {
  invoke.mockResolvedValueOnce(ok(0, blank)).mockResolvedValueOnce({ ok: false, error: { message: '写失败' } })
    .mockResolvedValueOnce(ok(9)).mockResolvedValueOnce(ok(1));
  const draft = useVoiceDraftStore();
  await draft.open();
  draft.glossary = 'PPT => P-P-T';
  expect(await draft.flush()).toBe(false);
  expect(draft.error).toBe('写失败');
  draft.script = '尚未保存';
  expect(await draft.flush()).toBe(false);
  expect(draft.dirty).toBe(true);
  expect(draft.glossary).toBe('PPT => P-P-T');
  expect(await draft.flush()).toBe(true);
  expect(invoke.mock.calls[3]?.[1].req).toMatchObject({ draft_seq: 0, body: { script: '尚未保存', glossary: draft.glossary } });
  expect(draft.error).toBe('');
});

it('never overwrites the other window on conflict and reloads only after explicit discard', async () => {
  const newer = { script: '另一个窗口', glossary: 'PPT => P-P-T' };
  invoke.mockResolvedValueOnce(ok(1, blank))
    .mockResolvedValueOnce({ ok: false, error: { message: '版本冲突' } })
    .mockResolvedValueOnce(ok(2, newer));
  const draft = useVoiceDraftStore();
  await draft.open();
  draft.script = '当前窗口';
  const save = draft.flush();
  expect(draft.discardAfterConfirmation()).toBe(false);
  expect(await save).toBe(false);
  expect(draft.script).toBe('当前窗口');
  expect(draft.discardAfterConfirmation()).toBe(true);
  await draft.open();
  expect(draft).toMatchObject({ ...newer, dirty: false });
  expect(invoke).toHaveBeenCalledTimes(3);
});

it('keeps browser preview separate from desktop data and never claims durable saving', async () => {
  vi.unstubAllGlobals();
  const draft = useVoiceDraftStore();
  await draft.open();
  draft.script = '浏览器草稿';
  expect(useVoiceDraftStore().script).toBe('浏览器草稿');
  expect(draft.status).toContain('刷新后会丢失');
  expect(invoke).not.toHaveBeenCalled();
});
