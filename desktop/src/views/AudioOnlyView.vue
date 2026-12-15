<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { exportStandaloneAudio, type AudioExportReceiptResult } from '../ipc/client';
import { useImportSessionStore } from '../stores/session';

const session = useImportSessionStore();
const rawScript = ref('');
const glossaryNote = ref('');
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
  if (!file || running.value) return;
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
  if (running.value || !session.canSynthesizeVoice || !speaker || !segments.value.length) return;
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
  <section class="audio-only-view" aria-labelledby="audio-only-title">
    <div class="header-row">
      <div>
        <h1 id="audio-only-title" class="step-title">独立配音工作台（无 PPT）</h1>
        <p class="sub">
          导入或粘贴讲稿，使用已授权的讲师录音在本机生成 WAV、MP3 和完整讲稿。
        </p>
      </div>
      <span class="status-pill">{{ session.selectedSpeaker?.name ?? '尚未选择讲师' }}</span>
    </div>

    <div class="grid">
      <div class="panel">
        <label class="label" for="audio-import">导入 UTF-8 文本（最多 30000 字）</label>
        <input id="audio-import" type="file" accept=".txt,text/plain" :disabled="running" @change="loadText" />
        <label class="label" for="audio-script">完整讲稿（合成时按语义分段，导出保留原文）</label>
        <textarea id="audio-script" v-model="rawScript" :disabled="running" rows="8" placeholder="粘贴讲稿或在上方选择文本文件" class="textarea" />
        <label class="label" for="audio-glossary">发音词表（可选）</label>
        <input id="audio-glossary" v-model="glossaryNote" :disabled="running" placeholder="例如：MCP => M-C-P" type="text" class="input" />
      </div>

      <div class="panel">
        <h2 class="panel-title">原稿预览（{{ segments.length }} 行）</h2>
        <ol class="seg-list">
          <li v-for="(seg, idx) in segments" :key="idx" class="seg-item">{{ seg }}</li>
        </ol>
        <div class="action-bar">
          <button
            type="button"
            class="btn-primary"
            :disabled="!session.canSynthesizeVoice || segments.length === 0 || running"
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
.audio-only-view {
  padding: var(--space-5);
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}
.header-row {
  display: flex;
  justify-content: space-between;
  align-items: flex-start;
  gap: var(--space-3);
}
.step-title {
  margin: 0;
  font-size: var(--text-step);
}
.sub {
  margin: 4px 0 0;
  color: var(--text-secondary);
  font-size: 13px;
}
.grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: var(--space-5);
}
.panel {
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-stage);
  padding: var(--space-4);
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}
.label,
.panel-title {
  margin: 0;
  font-size: 14px;
  font-weight: 600;
}
.textarea,
.input {
  width: 100%;
  padding: 8px 10px;
  border-radius: var(--radius-input);
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
}
.result { overflow-wrap: anywhere; user-select: text; }
.seg-list {
  max-height: 42vh;
  overflow: auto;
  overflow-wrap: anywhere;
  margin: 0;
  padding-left: 20px;
  display: flex;
  flex-direction: column;
  gap: 8px;
  font-size: 13px;
}
.action-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-3);
  margin-top: auto;
}
</style>
