<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useVoiceDraftStore } from '../stores/voiceDraft';
import { exportStandaloneAudio, type AudioExportReceiptResult } from '../ipc/client';
import { useImportSessionStore } from '../stores/session';

const session = useImportSessionStore();
const draft = useVoiceDraftStore();
const { script: rawScript, glossary: glossaryNote } = storeToRefs(draft);
const confirmDiscard = ref(false);
const closeWarning = ref('');
void draft.open();

function saveShortcut(event: KeyboardEvent) {
  if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 's' || event.isComposing) return;
  event.preventDefault();
  void draft.flush();
}

function discard() {
  if (!confirmDiscard.value) {
    confirmDiscard.value = true;
  } else if (draft.discardAfterConfirmation()) {
    confirmDiscard.value = false;
    void draft.open();
  }
}

watch([rawScript, glossaryNote, () => draft.error], () => { confirmDiscard.value = false; });
let stopClose: (() => void) | undefined;
let disposed = false;
onMounted(async () => {
  window.addEventListener('keydown', saveShortcut);
  if (!('__TAURI_INTERNALS__' in window)) return;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    if (disposed) return;
    // Tauri awaits this callback, then destroys the window unless we cancel.
    const off = await getCurrentWindow().onCloseRequested(async event => {
      if (disposed || !draft.dirty) return;
      if (!await draft.flush() || draft.dirty) event.preventDefault();
    });
    if (disposed) off();
    else stopClose = off;
  } catch {
    closeWarning.value = '关闭保护不可用，请确认草稿已保存再退出。';
  }
});
onBeforeUnmount(() => {
  disposed = true;
  stopClose?.();
  window.removeEventListener('keydown', saveShortcut);
});
const running = ref(false);
const receipt = ref<AudioExportReceiptResult | null>(null);
const errorMessage = ref<string | null>(null);
let revision = 0;
const segments = computed(() => rawScript.value.split(/\r\n?|\n/).filter((s) => s.trim()));
watch([rawScript, glossaryNote, () => session.selectedSpeaker, () => session.canSynthesizeVoice],
  () => {
    revision++;
    receipt.value = null;
    errorMessage.value = null;
  }, { flush: 'sync' });
onBeforeUnmount(() => { revision++; });

async function loadText(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file || running.value || !draft.ready) return;
  const ticket = ++revision;
  receipt.value = null;
  errorMessage.value = null;
  try {
    if (file.size > 120000) throw new Error();
    const script = new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer());
    if (script.includes('\0') || !script.trim() || Array.from(script).length > 30000) throw new Error();
    if (ticket === revision) rawScript.value = script;
  } catch {
    if (ticket === revision) errorMessage.value = '请选择 1 至 30000 字的 UTF-8 纯文本文件，原稿未改动。';
  } finally {
    input.value = '';
  }
}

async function runStandalonePipeline() {
  const speaker = session.selectedSpeaker;
  if (!draft.ready || running.value || !session.canSynthesizeVoice || !speaker || !segments.value.length) return;
  const ticket = ++revision;
  const script = rawScript.value;
  const payload = {
    speaker_id: speaker.id, speaker_rev: speaker.speakerRev,
    full_script: script, glossary: glossaryNote.value,
  };
  running.value = true;
  receipt.value = null;
  errorMessage.value = null;
  try {
    const res = await exportStandaloneAudio(payload);
    if (ticket !== revision) return;
    if (!res.ok) {
      errorMessage.value = res.error.message;
      return;
    }
    const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(script));
    if (ticket !== revision) return;
    const hash = Array.from(new Uint8Array(digest), byte => byte.toString(16).padStart(2, '0')).join('');
    const data = res.data;
    if (data.verified !== true || data.speaker_id !== speaker.id || data.speaker_rev !== speaker.speakerRev ||
        !data.output_dir?.trim() || !Number.isSafeInteger(data.duration_ms) || data.duration_ms <= 0 ||
        !Number.isSafeInteger(data.unit_count) || data.unit_count <= 0 ||
        data.script_sha256 !== hash || data.script_chars !== Array.from(script).length ||
        !/^[0-9a-f]{64}$/.test(data.audio_sha256) || !/^[0-9a-f]{64}$/.test(data.mp3_sha256)) {
      errorMessage.value = '回执与当前讲稿或讲师不一致，请核对本机输出。';
      return;
    }
    receipt.value = data;
  } catch {
    if (ticket === revision) errorMessage.value = '未能核对本次配音结果，请检查桌面端和本机输出。';
  } finally {
    running.value = false;
  }
}
</script>

<template>
  <section class="audio-only-view studio-page" aria-labelledby="audio-only-title">
    <div class="header-row">
      <div>
        <h1 id="audio-only-title" class="step-title">独立配音工作台（无 PPT）</h1>
        <p class="sub">
          导入或粘贴讲稿，使用已授权的讲师录音在本机生成 WAV、MP3 和完整讲稿。
        </p>
      </div>
      <div class="draft-status" :class="{ warn: draft.error || closeWarning }">
        <span role="status" aria-live="polite">{{ draft.status }}</span>
        <span v-if="closeWarning">{{ closeWarning }}</span>
        <button v-if="draft.error" type="button" class="btn-ghost" @click="draft.ready ? draft.flush() : draft.open()">重试</button>
        <button v-if="draft.error && draft.dirty" type="button" class="btn-ghost" @click="discard">
          {{ confirmDiscard ? '确认放弃并重新读取' : '放弃本次修改' }}
        </button>
      </div>
      <span class="status-pill">{{ session.selectedSpeaker?.name ?? '尚未选择讲师' }}</span>
    </div>

    <div class="grid">
      <div class="panel studio-panel">
        <h2 class="panel-title">编辑讲稿</h2>
        <label class="label" for="audio-import">导入 UTF-8 文本（最多 30000 字）</label>
        <input id="audio-import" type="file" accept=".txt,text/plain" :disabled="running || !draft.ready" @change="loadText" />
        <label class="label" for="audio-script">完整讲稿（合成时按语义分段，导出保留原文）</label>
        <textarea id="audio-script" v-model="rawScript" :disabled="running || !draft.ready" rows="8" placeholder="粘贴讲稿或在上方选择文本文件" class="textarea" />
        <label class="label" for="audio-glossary">发音词表（可选）</label>
        <input id="audio-glossary" v-model="glossaryNote" :disabled="running || !draft.ready" placeholder="例如：MCP => M-C-P" type="text" class="input" />
      </div>

      <div class="panel studio-panel">
        <h2 class="panel-title">原稿预览（{{ segments.length }} 行）</h2>
        <ol class="seg-list">
          <li v-for="(seg, idx) in segments" :key="idx" class="seg-item">{{ seg }}</li>
        </ol>
        <div class="action-bar">
          <button
            type="button"
            class="btn-primary"
            :disabled="!draft.ready || !session.canSynthesizeVoice || segments.length === 0 || running"
            @click="runStandalonePipeline"
          >
            {{ running ? '正在本机合成并校验…' : '执行配音与回执校验' }}
          </button>
          <span v-if="errorMessage" class="status-pill warn" role="alert">{{ errorMessage }}</span>
          <span v-else-if="!session.canSynthesizeVoice" class="status-pill warn">请先在声音中心授权讲师</span>
          <div v-else-if="receipt" class="result" role="status">
            <strong>已导出 {{ receipt.unit_count }} 段，合计 {{ (receipt.duration_ms / 1000).toFixed(1) }} 秒</strong>
            <p>WAV、MP3、讲稿和校验回执已保存，请试听确认自然度。</p>
            <code>{{ receipt.output_dir }}</code>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.audio-only-view { --studio-page-max: 1340px; display: grid; align-content: start; }
.header-row { display: flex; justify-content: space-between; align-items: flex-start; flex-wrap: wrap; gap: 8px 16px; }
.header-row > div:first-child { flex: 1 1 340px; }
.step-title { margin: 0; font-size: var(--text-step); line-height: 1.3; }
.sub { margin: 6px 0 0; color: var(--text-secondary); }
.draft-status { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 8px; padding: 4px 10px; border: 1px solid var(--border-subtle); border-radius: var(--radius-input); background: var(--surface-panel); color: var(--text-secondary); font-size: var(--text-aux); }
.draft-status.warn { border-color: var(--status-warn-border); background: var(--status-warn-bg); color: var(--status-warn); }
.grid { display: grid; grid-template-columns: minmax(0, 1.12fr) minmax(0, 1fr); align-items: stretch; gap: 16px; }
.panel { display: flex; flex-direction: column; gap: 10px; }
.label, .panel-title { margin: 0; font-weight: 600; }
.label { font-size: var(--text-aux); color: var(--text-secondary); }
.panel-title { font-size: var(--text-heading); }
.textarea, .input, #audio-import { width: 100%; min-width: 0; }
.textarea, .input { min-height: 42px; padding: 8px 12px; border-radius: var(--radius-input); border: 1px solid var(--border-subtle); background: var(--surface-chrome); }
.textarea { font-size: var(--text-script); line-height: 1.6; resize: vertical; }
#audio-import::file-selector-button { padding: 6px 10px; margin-inline-end: 8px; color: var(--text-primary); background: var(--surface-panel); border: 1px solid var(--border-subtle); border-radius: var(--radius-input); }
.result { overflow-wrap: anywhere; user-select: text; }
.seg-list { max-height: 42vh; min-height: 100px; overflow-y: auto; overflow-wrap: anywhere; margin: 0; padding: 8px 12px 8px 34px; display: grid; align-content: start; gap: 6px; border-radius: var(--radius-input); background: var(--surface-chrome); }
.seg-item { padding-block: 5px; }
.seg-item + .seg-item { border-top: 1px solid var(--border-subtle); }
.action-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; padding-top: 12px; margin-top: auto; border-top: 1px solid var(--border-subtle); }
@media (max-width: 810px) { .grid { grid-template-columns: minmax(0, 1fr); } }
</style>
