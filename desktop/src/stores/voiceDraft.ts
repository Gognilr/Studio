import { invoke } from '@tauri-apps/api/core';
import { defineStore } from 'pinia';
import { computed, ref, watch } from 'vue';
import { IPC_PROTOCOL_VERSION, type IpcResponse } from '../ipc/types';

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

  function open(): Promise<void> {
    if (ready.value) return Promise.resolve();
    if (loading) return loading;
    error.value = '';
    if (preview) {
      ready.value = true;
      return Promise.resolve();
    }
    loading = request<VoiceText>('voice_draft_load', null)
      .then(({ data, seq: version }) => {
        if (typeof data?.script !== 'string' || typeof data?.glossary !== 'string') {
          throw new Error('读取的草稿不完整，已停止写入。');
        }
        script.value = data.script;
        glossary.value = data.glossary; readings.value={...(data.readings??{})};
        seq = version;
        ready.value = true;
      })
      .catch((e: unknown) => {
        error.value = e instanceof Error ? e.message : '无法读取仅配音草稿，请重试。';
      })
      .finally(() => { loading = undefined; });
    return loading;
  }

  watch(script,()=>{if(ready.value)readings.value={};},{flush:'sync'});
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
    dirty.value = false;
    error.value = '';
    script.value = '';
    glossary.value = '';readings.value={};
    seq = 0;
    return true;
  }

  return { script, glossary, readings, working, ready, dirty, saving, status, error, open, flush, discardAfterConfirmation };
});
