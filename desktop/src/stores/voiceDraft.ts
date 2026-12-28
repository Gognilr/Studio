import { invoke } from '@tauri-apps/api/core';
import { defineStore } from 'pinia';
import { computed, ref, watch } from 'vue';
import { planStandaloneAudio, type AudioPlanUnit } from '../ipc/client';
import { IPC_PROTOCOL_VERSION, type IpcResponse } from '../ipc/types';

const uniqueKey = /^r1:[0-9a-f]{64}:unique\|/;
const splitLines = (text: string) => text.split(/[\r\n]/);

interface VoiceText {
  script: string;
  glossary: string; readings?: Record<string,string>;
}

async function request<T>(command: 'voice_draft_load' | 'voice_draft_save', body: VoiceText | null, draft_seq?: number) {
  const result = await invoke<IpcResponse<T>>(command, {
    req: { v: IPC_PROTOCOL_VERSION, request_id: crypto.randomUUID(), body, draft_seq },
  });
  if (!result.ok) throw new Error(result.error.message);
  const seq = result.draft_seq;
  if (seq == null || !Number.isSafeInteger(seq) || seq < 0 || seq > 0xffffffff) {
    throw new Error('无法确认仅配音草稿版本，请先复制当前文字。');
  }
  return { data: result.data, seq };
}

// A standalone scratchpad; no course, consent, voice, generated files or receipts.
export const useVoiceDraftStore = defineStore('standalone-voice-draft', () => {
  const script = ref('');
  const glossary = ref('');
  const readings=ref<Record<string,string>>({});
  const ready = ref(false);
  const dirty = ref(false);
  const saving = ref(false);
  const error = ref('');
  const preview = typeof window === 'undefined' || !('__TAURI_INTERNALS__' in window);
  const working=ref(false);
  let seq = 0;
  let generation = 0;
  let loading: Promise<void> | undefined;
  let writing: Promise<boolean> | undefined;
  let timer: ReturnType<typeof setTimeout> | undefined;

  const status = computed(() => {
    if (error.value) return error.value;
    if (preview) return '浏览器预览：仅在当前页面暂存，刷新后会丢失';
    if (!ready.value) return '正在读取仅配音草稿…';
    if (saving.value) return '正在保存…';
    if (dirty.value) return '未保存';
    return seq ? '仅配音草稿已保存到本机' : '讲稿和词表将自动保存到本机';
  });

  // Ephemeral provenance, never a second segmenter. A valid native key already
  // binds exact line bytes + segmentation + original unit. The index is used only
  // to read its owning text from that same snapshot, never to match across edits.
  let ownerLines = new Map<string, string>();
  function rememberPlan(text: string, rows: AudioPlanUnit[]) {
    if (text !== script.value || !Array.isArray(rows)) return;
    const lines = splitLines(text);
    const next = new Map([...ownerLines].filter(([key]) => Object.hasOwn(readings.value, key)));
    for (const row of rows) {
      const line = lines[row.source_line_index];
      if (Number.isSafeInteger(row.source_line_index) && line && uniqueKey.test(row.source_key)) {
        next.set(row.source_key, line);
      }
    }
    ownerLines = next;
  }

  async function recoverOwners(data: VoiceText) {
    const keys = Object.keys(data.readings ?? {}).filter(k => uniqueKey.test(k));
    if (!keys.length) return;
    // Fast path for old drafts: prove the existing r1 identity of a *whole,
    // unsplit* line against the exact native [raw line, original units] tuple.
    // This never segments text or accepts a suffix from a longer owner.
    const lines = new Set(splitLines(data.script));
    if (globalThis.crypto?.subtle) {
      await Promise.all(keys.map(async key => {
        const original = key.slice(key.indexOf('|') + 1);
        if (!lines.has(original)) return;
        const tuple = new TextEncoder().encode(JSON.stringify([original, [original]]));
        const digest = await crypto.subtle.digest('SHA-256', tuple).catch(() => null);
        if (!digest) return; // let the native planner resolve it
        const bytes = new Uint8Array(digest);
        const hex = Array.from(bytes, v => v.toString(16).padStart(2, '0')).join('');
        if (key === 'r1:' + hex + ':unique|' + original) ownerLines.set(key, original);
      }));
    }
    if (keys.every(k => ownerLines.has(k))) return;
    const plan = await planStandaloneAudio(data.script, data.glossary, {});
    if (plan.ok) rememberPlan(data.script, plan.data);
  }

  function open(): Promise<void> {
    if (ready.value) return Promise.resolve();
    if (loading) return loading;
    error.value = '';
    if (preview) {
      ready.value = true;
      return Promise.resolve();
    }
    loading = request<VoiceText>('voice_draft_load', null)
      .then(async ({ data, seq: version }) => {
        if (typeof data?.script !== 'string' || typeof data?.glossary !== 'string') {
          throw new Error('读取的草稿不完整，已停止写入。');
        }
        script.value = data.script;
        glossary.value = data.glossary; readings.value={...(data.readings??{})};
        seq = version;
        await recoverOwners(data);
        ready.value = true;
      })
      .catch((e: unknown) => {
        error.value = e instanceof Error ? e.message : '无法读取仅配音草稿，请重试。';
      })
      .finally(() => { loading = undefined; });
    return loading;
  }

  // A duplicated owner cannot be identified again by removing one of the copies.
  // Preserve manual work instead of guessing; an unrelated line or substring is not its owner.
  watch(script, (now, old) => {
    if (!ready.value || !Object.keys(readings.value).some(k => uniqueKey.test(k))) return;
    const counts = (text: string) => {
      const m = new Map<string, number>();
      for (const line of splitLines(text)) if (line.trim()) m.set(line, (m.get(line) ?? 0) + 1);
      return m;
    };
    const prev = counts(old), current = counts(now);
    const affected = new Set([...prev.keys(), ...current.keys()].filter(line =>
      (prev.get(line) ?? 0) !== (current.get(line) ?? 0) &&
      Math.max(prev.get(line) ?? 0, current.get(line) ?? 0) > 1));
    if (!affected.size) return;
    const next = {...readings.value};
    let changed = false;
    for (const [key, value] of Object.entries(readings.value)) {
      if (!uniqueKey.test(key)) continue; // never discard old ordinals or already pending notes
      const owner = ownerLines.get(key);
      if (owner !== undefined && !affected.has(owner)) continue;
      // A previously unmatched key or an unavailable planner cannot prove ownership.
      next['hold:r1:' + crypto.randomUUID() + ':' + key] = value;
      delete next[key];
      changed = true;
    }
    if (changed) readings.value = next;
  }, {flush: 'sync'});
  watch([script, glossary,readings], () => {
    if (!ready.value || preview) return;
    generation++;
    dirty.value = true;
    clearTimeout(timer);
    if (!error.value && !writing) timer = setTimeout(() => void flush(), 300);
  }, { flush: 'sync' });

  async function drain(): Promise<boolean> {
    saving.value = true;
    error.value = '';
    try {
      while (dirty.value) {
        const snapshot = generation;
        const result = await request<null>('voice_draft_save', {
          script: script.value,
          glossary: glossary.value, ...(Object.keys(readings.value).length?{readings:{...readings.value}}:{}),
        }, seq);
        if (result.seq !== seq + 1) throw new Error('未确认保存结果，请先复制当前文字。');
        seq = result.seq;
        if (generation === snapshot) dirty.value = false;
      }
      return true;
    } catch (e) {
      error.value = e instanceof Error ? e.message : '仅配音草稿未保存，请重试或复制当前文字。';
      return false;
    } finally {
      saving.value = false;
      writing = undefined;
    }
  }

  // Await before leaving this surface or allowing the native window to close.
  function flush(): Promise<boolean> {
    clearTimeout(timer);
    if (writing) return writing;
    if (!dirty.value) return Promise.resolve(true);
    writing = drain();
    return writing;
  }

  // Only after explicit discard confirmation. Next entry reads the last committed text.
  function discardAfterConfirmation(): boolean {
    if (saving.value || loading) return false;
    clearTimeout(timer);
    ready.value = false;
    ownerLines.clear();
    dirty.value = false;
    error.value = '';
    script.value = '';
    glossary.value = '';readings.value={};
    seq = 0;
    return true;
  }

  return { script, glossary, readings, working, ready, dirty, saving, status, error, open, flush, rememberPlan, discardAfterConfirmation };
});
