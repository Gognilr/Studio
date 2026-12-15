<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { useImportSessionStore } from '../stores/session';

const props = defineProps<{
  triggerEl: HTMLElement | null;
}>();

const emit = defineEmits<{
  close: [];
  enterVoiceOnly: [];
}>();

const session = useImportSessionStore();
const dialogRef = ref<HTMLElement | null>(null);
const step = ref<'choose' | 'create' | 'verify' | 'preview'>('choose');
const newName = ref('');
const newRefText = ref('');
const authorizedConfirm = ref(false);
const noiseWarning = ref(false);

function closeAndRestoreFocus() {
  emit('close');
  props.triggerEl?.focus();
}

function handleKeydown(e: KeyboardEvent) {
  if (e.key === 'Escape') {
    e.preventDefault();
    closeAndRestoreFocus();
  }
}

function saveNewSpeaker() {
  if (!authorizedConfirm.value || noiseWarning.value) return;
  session.addSpeaker({
    name: newName.value.trim() || '自定义讲师',
    role: '本机授权录音 · 单参考句即可',
    authorized: true,
    referenceText: newRefText.value.trim(),
    sampleDurationMs: 5600,
    noiseWarning: false,
  });
  closeAndRestoreFocus();
}

function chooseExisting(id: string) {
  session.selectedSpeakerId = id;
  session.speakerDeferred = false;
  closeAndRestoreFocus();
}

function handleVoiceOnly() {
  session.enterVoiceOnlyMode();
  emit('enterVoiceOnly');
  closeAndRestoreFocus();
}

onMounted(() => {
  window.addEventListener('keydown', handleKeydown);
  dialogRef.value?.focus();
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleKeydown);
});
</script>

<template>
  <div class="modal-backdrop" @click.self="closeAndRestoreFocus">
    <div
      ref="dialogRef"
      class="modal-card"
      role="dialog"
      aria-modal="true"
      aria-labelledby="speaker-sheet-title"
      tabindex="-1"
    >
      <header class="modal-header">
        <div>
          <h2 id="speaker-sheet-title" class="modal-title">声音中心</h2>
          <p class="modal-sub">选择本人或已取得授权的录音，用于本机离线配音，不要求凑齐六种语气。</p>
        </div>
        <button type="button" class="btn-ghost" aria-label="关闭声音中心" @click="closeAndRestoreFocus">
          关闭
        </button>
      </header>

      <div class="modal-body">
        <div class="step-tabs" role="tablist">
          <button type="button" class="btn-ghost" :class="{ active: step === 'choose' }" @click="step = 'choose'">
            1. 已有讲师
          </button>
          <button type="button" class="btn-ghost" :class="{ active: step === 'create' }" @click="step = 'create'">
            2. 录音导入
          </button>
          <button type="button" class="btn-ghost" :class="{ active: step === 'verify' }" @click="step = 'verify'">
            3. 核对录音文字
          </button>
          <button type="button" class="btn-ghost" :class="{ active: step === 'preview' }" @click="step = 'preview'">
            4. 试听与保存
          </button>
        </div>

        <div v-if="step === 'choose'" class="speaker-list">
          <div v-for="spk in session.speakers" :key="spk.id" class="speaker-row">
            <div>
              <strong>{{ spk.name }}</strong>
              <p class="muted">{{ spk.role }} · 参考句：{{ spk.referenceText }}</p>
            </div>
            <button type="button" class="btn-secondary" @click="chooseExisting(spk.id)">
              选用此声音
            </button>
          </div>

          <div class="voice-only-bar">
            <span>没有 PPT，只想快速把文字转为讲师配音？</span>
            <button type="button" class="btn-ghost" @click="handleVoiceOnly">
              进入纯配音模式
            </button>
          </div>
        </div>

        <div v-else-if="step === 'create'" class="form-stack">
          <label class="field-label" for="spk-name">讲师名称</label>
          <input id="spk-name" v-model="newName" type="text" class="text-input" />
          <label class="checkbox-row">
            <input v-model="noiseWarning" type="checkbox" />
            <span>模拟「录音过短或噪声过大」提示</span>
          </label>
          <div v-if="noiseWarning" class="warn-box" role="alert">
            这段没有完整清晰的句子，请重新选段后再试听保存。
          </div>
        </div>

        <div v-else-if="step === 'verify'" class="form-stack">
          <label class="field-label" for="spk-ref">核对参考句文字（需与录音一致）</label>
          <textarea id="spk-ref" v-model="newRefText" rows="3" class="text-input" />
        </div>

        <div v-else class="form-stack">
          <p class="muted">试听参考句（演示模式不输出真实音频）：{{ newRefText }}</p>
          <label class="checkbox-row">
            <input v-model="authorizedConfirm" type="checkbox" />
            <span>我确认该录音为本人或已取得明确授权，仅用于本机配音</span>
          </label>
        </div>
      </div>

      <footer class="modal-footer">
        <button type="button" class="btn-ghost" @click="session.deferSpeaker(); closeAndRestoreFocus()">
          稍后添加
        </button>
        <button
          v-if="step !== 'preview'"
          type="button"
          class="btn-primary"
          @click="step = step === 'choose' ? 'create' : step === 'create' ? 'verify' : 'preview'"
        >
          下一步
        </button>
        <button
          v-else
          type="button"
          class="btn-primary"
          :disabled="!authorizedConfirm || noiseWarning"
          @click="saveNewSpeaker"
        >
          保存声音配置
        </button>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.modal-title {
  margin: 0;
  font-size: 18px;
}

.modal-sub {
  margin: 4px 0 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.step-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  margin-bottom: var(--space-4);
}

.step-tabs .active {
  background: var(--surface-active-cue);
  color: var(--text-primary);
}

.speaker-list,
.form-stack {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}

.speaker-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
}

.voice-only-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--space-3);
  border-radius: var(--radius-input);
  border: 1px dashed var(--border-subtle);
  font-size: 13px;
  color: var(--text-secondary);
}

.muted {
  margin: 4px 0 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.field-label {
  font-size: 13px;
  font-weight: 600;
}

.text-input {
  width: 100%;
  padding: 8px 12px;
  border-radius: var(--radius-input);
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
}

.checkbox-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: 13px;
}

.warn-box {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  border: 1px solid var(--status-warn-border);
  color: var(--status-warn);
  font-size: 13px;
}
</style>
