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
it('preserves human edits to first and last when changing one middle character across save and reopen', async()=>{
 let disk:any={script:'甲段。\n中段。\n尾段。',glossary:'',readings:{u0001:'首读。',u0003:'末读。'}},seq=1;
 invoke.mockImplementation(async(cmd,arg)=>cmd==='voice_draft_load'?ok(seq,structuredClone(disk)):(disk=structuredClone(arg.req.body),ok(++seq)));
 const a=useVoiceDraftStore();await a.open();a.script='甲段。\n乙段。\n尾段。';expect(await a.flush()).toBe(true);
 setActivePinia(createPinia());const b=useVoiceDraftStore();await b.open();expect(b.readings).toEqual({u0001:'首读。',u0003:'末读。'});
});

it('keeps an ambiguous old source in review even after one of the copies disappears',async()=>{
 const key='r1:'+'a'.repeat(64)+':unique|甲。';invoke.mockResolvedValue(ok(1,{script:'甲。',glossary:'',readings:{[key]:'乙。'}}));
 const draft=useVoiceDraftStore();await draft.open();draft.script='甲。\n甲。';draft.script='甲。';
 expect(Object.keys(draft.readings)[0]).toMatch(/^hold:r1:/);expect(Object.values(draft.readings)).toEqual(['乙。']);draft.discardAfterConfirmation();
});


// R2-06: selection uses a native unit in a specific source line, not a text search.
it.each([
  ['本次检查完成。', false], ['检查完成。', true], ['总计结束。', false],
] as const)('saves the unique short reading iff its own full line stays unambiguous: %s', async (added, held) => {
  vi.useFakeTimers();
  const lines = ['检查完成。', '本次检查完成。', '总计结束。'];
  const key = 'r1:6bcfd5f0f83f4356c1d1a23d840b8884be5febcdf03b38ec987720c964d43bee:unique|检查完成。';
  const rows = [{source_key:key, source_line_index:0, id:'u0001', narration:lines[0], tts_input:'检察完成。'}];
  let disk = {script: lines.join('\n'), glossary: '', readings: {[key]: '检察完成。'}}, seq=3;
  invoke.mockImplementation(async (cmd, args) => {
    if (cmd==='voice_draft_load') return ok(seq,structuredClone(disk));
    if (cmd==='media_plan_audio') return {ok:true,data:rows};
    if (cmd!=='voice_draft_save' || args.req.draft_seq!==seq) throw Error('unexpected IPC');
    disk=structuredClone(args.req.body); return ok(++seq);
  });
  const draft=useVoiceDraftStore();await draft.open();draft.script+='\n'+added;
  await vi.advanceTimersByTimeAsync(300);
  const saved=Object.keys(disk.readings);
  expect(seq).toBe(4);expect(disk.script).toBe([...lines,added].join('\n'));
  expect(saved).toHaveLength(1);expect(Object.values(disk.readings)).toEqual(['检察完成。']);
  if (held) expect(saved[0]).toMatch(/^hold:r1:/); else expect(saved).toEqual([key]);
  vi.useRealTimers();
});

it('keeps the exact owner of a split fragment even if another line has that same complete unit; an undo cannot silently rebind it',async()=>{
  const tail='成。', owner='MCP'+'甲'.repeat(112)+'操作完成。';
  const key='r1:'+'a'.repeat(64)+':unique|'+tail;
  const shortKey='r1:'+'b'.repeat(64)+':unique|'+tail;
  const raw='\r\n'+owner+'\r\n'+tail;
  const rows=[{source_key:key,id:'u0002',source_line_index:2,narration:tail,tts_input:'成！'},
    {source_key:shortKey,id:'u0003',source_line_index:4,narration:tail,tts_input:'成？'}];
  invoke.mockImplementation(async cmd=>cmd==='media_plan_audio'?{ok:true,data:rows}:ok(1,{script:raw,glossary:'MCP => M-C-P',readings:{[key]:'成！',[shortKey]:'成？'}}));
  const draft=useVoiceDraftStore(); await draft.open();draft.script+='\r\n'+owner;
  expect(draft.readings[shortKey]).toBe('成？'); expect(draft.readings[key]).toBeUndefined();
  expect(Object.entries(draft.readings).filter(([k])=>k.startsWith('hold:')).map(([,v])=>v)).toEqual(['成！']);
  draft.script=raw;
  expect(draft.readings[key]).toBeUndefined();expect(draft.readings[shortKey]).toBe('成？');
  draft.discardAfterConfirmation();
});
