<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { useImportSessionStore } from '../stores/session';

const props = defineProps<{
  triggerEl: HTMLElement | null;
}>();

const emit = defineEmits<{
  close: [];
}>();

const session = useImportSessionStore();
const dialogRef = ref<HTMLElement | null>(null);
const newKeyInput = ref('');
const diagnosticExported = ref(false);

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

function handleSaveKey() {
  if (!newKeyInput.value.trim()) return;
  session.replaceApiKey(newKeyInput.value);
  newKeyInput.value = '';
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
      aria-labelledby="model-settings-title"
      tabindex="-1"
    >
      <header class="modal-header">
        <div>
          <h2 id="model-settings-title" class="modal-title">模型与系统设置</h2>
          <p class="modal-sub">仅展示密钥脱敏状态，不回显原始 Key；脱机模式自动隐藏云端配置。</p>
        </div>
        <button type="button" class="btn-ghost" aria-label="关闭设置" @click="closeAndRestoreFocus">
          关闭
        </button>
      </header>

      <div class="modal-body settings-stack">
        <label class="toggle-row">
          <input
            type="checkbox"
            :checked="session.offlineMode"
            @change="session.setOfflineMode(($event.target as HTMLInputElement).checked)"
          />
          <span>
            <strong>离线模式</strong>
            <span class="muted">（隐藏云端域名与 Key 配置，仅使用本机稿与离线语音引擎）</span>
          </span>
        </label>

        <label class="toggle-row">
          <input v-model="session.reducedMotion" type="checkbox" />
          <span>
            <strong>减弱动效</strong>
            <span class="muted">（关闭界面切换与抽屉过渡动画）</span>
          </span>
        </label>

        <template v-if="!session.offlineMode">
          <div class="field-grid">
            <div class="field-group">
              <label class="field-label" for="ms-url">服务域名（Base URL）</label>
              <input id="ms-url" v-model="session.modelBaseUrl" type="url" class="text-input" />
            </div>
            <div class="field-group">
              <label class="field-label" for="ms-model">模型名称</label>
              <input id="ms-model" v-model="session.modelName" type="text" class="text-input" />
            </div>
          </div>

          <div class="field-group">
            <label class="field-label" for="ms-key">
              API Key 替换（当前：{{ session.maskedKeyHint }}）
            </label>
            <div class="key-row">
              <input
                id="ms-key"
                v-model="newKeyInput"
                type="password"
                autocomplete="off"
                class="text-input"
                placeholder="输入新 Key 后点击替换，保存后不回显原文"
              />
              <button type="button" class="btn-secondary" @click="handleSaveKey">
                替换 Key
              </button>
              <button type="button" class="btn-secondary" @click="session.testModelConnection()">
                测试连接
              </button>
            </div>
            <span v-if="session.connectionTestStatus === 'ok'" class="status-pill ok">
              模拟连通性校验通过（M1 夹具）
            </span>
            <span v-else-if="session.connectionTestStatus === 'missing_key'" class="status-pill warn">
              尚未配置 Key，可先使用本机已有稿
            </span>
          </div>

          <div class="field-grid">
            <div class="field-group">
              <label class="field-label" for="ms-budget">单课预算上限（USD）</label>
              <input id="ms-budget" v-model.number="session.budgetUsd" type="number" step="0.1" min="0.1" class="text-input tabular-nums" />
            </div>
            <div class="field-group">
              <label class="field-label" for="ms-calls">最大调用次数</label>
              <input id="ms-calls" v-model.number="session.maxCalls" type="number" min="1" max="100" class="text-input tabular-nums" />
            </div>
          </div>

          <div class="field-group">
            <span class="field-label">近期外发记录（{{ session.sendRecords.length }}）</span>
            <ul v-if="session.sendRecords.length > 0" class="audit-list">
              <li v-for="rec in session.sendRecords" :key="rec.id" class="audit-item tabular-nums">
                {{ rec.at }} · {{ rec.provider }} · {{ rec.pagesIncluded }} 页（含图 {{ rec.imagesIncluded }}）
              </li>
            </ul>
            <p v-else class="muted">暂无外发记录。</p>
          </div>
        </template>

        <div class="field-group">
          <label class="field-label" for="ms-outdir">默认输出目录</label>
          <input id="ms-outdir" v-model="session.outputDir" type="text" class="text-input" />
        </div>

        <div class="diag-row">
          <button type="button" class="btn-secondary" @click="diagnosticExported = true">
            导出脱敏诊断包
          </button>
          <span v-if="diagnosticExported" class="status-pill ok">已生成脱敏诊断回执（演示）</span>
        </div>
      </div>

      <footer class="modal-footer">
        <button type="button" class="btn-primary" @click="closeAndRestoreFocus">
          保存并返回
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

.settings-stack {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}

.toggle-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: 14px;
}

.muted {
  color: var(--text-secondary);
  font-size: 12px;
  margin: 0;
}

.field-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: var(--space-3);
}

.field-group {
  display: flex;
  flex-direction: column;
  gap: 6px;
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

.key-row {
  display: flex;
  gap: var(--space-2);
}

.audit-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--text-secondary);
}

.diag-row {
  display: flex;
  align-items: center;
  gap: var(--space-3);
}
</style>
