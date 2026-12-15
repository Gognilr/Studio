<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import { useProductionStore } from '../stores/production';
import { useImportSessionStore } from '../stores/session';

const props = defineProps<{
  triggerEl: HTMLElement | null;
}>();

const emit = defineEmits<{
  close: [];
  continueEditCopy: [];
}>();

const prod = useProductionStore();
const session = useImportSessionStore();
const dialogRef = ref<HTMLElement | null>(null);
const folderNotice = ref(false);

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
      aria-labelledby="export-sheet-title"
      tabindex="-1"
    >
      <header class="modal-header">
        <div>
          <h2 id="export-sheet-title" class="modal-title">交付清单与导出（M1 模拟）</h2>
          <p class="modal-sub">目标目录：{{ session.outputDir }}</p>
        </div>
        <button type="button" class="btn-ghost" aria-label="关闭导出弹窗" @click="closeAndRestoreFocus">
          关闭
        </button>
      </header>

      <div class="modal-body export-stack">
        <template v-if="!prod.exportCompleted">
          <div class="manifest-box">
            <strong>预计交付成品（模拟估算约 68.4 MB）</strong>
            <ul class="manifest-list">
              <li>1080p 课程成片（MP4 · 仅模拟清单，不写真实视频）</li>
              <li>时间轴字幕文件（SRT）与复核签名回执（review.json）</li>
              <li>已排除项：原始临时音频缓存、未授权云端草稿</li>
            </ul>
          </div>

          <div v-if="prod.duplicateFileDetected" class="collision-box" role="alert">
            <strong>目标位置已存在同名文件</strong>
            <p class="muted">默认另存新版本，避免静默覆盖已有交付件。</p>
            <div class="radio-group">
              <label class="radio-opt">
                <input v-model="prod.collisionStrategy" type="radio" value="new_version" />
                <span>另存新版本（推荐）</span>
              </label>
              <label class="radio-opt">
                <input v-model="prod.collisionStrategy" type="radio" value="rename" />
                <span>自定义重命名</span>
              </label>
              <label class="radio-opt">
                <input v-model="prod.collisionStrategy" type="radio" value="overwrite" />
                <span>覆盖同名文件</span>
              </label>
            </div>
          </div>
        </template>

        <div v-else class="done-box">
          <span class="status-pill ok">模拟导出流程已完成（M1 不登记真实成片）</span>
          <p class="done-file">{{ prod.exportedFileName }}</p>
          <p v-if="folderNotice" class="muted">
            M1 演示模式不打开系统文件夹，真实交付将在 M4（ZK-22）接入。
          </p>
        </div>
      </div>

      <footer class="modal-footer">
        <template v-if="!prod.exportCompleted">
          <button type="button" class="btn-secondary" @click="closeAndRestoreFocus">取消</button>
          <button type="button" class="btn-primary" @click="prod.runSimulatedExport()">
            确认模拟导出
          </button>
        </template>
        <template v-else>
          <button type="button" class="btn-secondary" @click="folderNotice = true">
            打开输出文件夹
          </button>
          <button type="button" class="btn-primary" @click="emit('continueEditCopy'); closeAndRestoreFocus()">
            继续编辑副本
          </button>
        </template>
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

.export-stack {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}

.manifest-box,
.collision-box,
.done-box {
  padding: var(--space-4);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.collision-box {
  border-color: var(--status-warn-border);
}

.manifest-list {
  margin: 4px 0 0;
  padding-left: 18px;
  font-size: 13px;
  color: var(--text-secondary);
}

.radio-group {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-4);
  font-size: 13px;
}

.radio-opt {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.done-file {
  margin: 4px 0 0;
  font-weight: 600;
}

.muted {
  margin: 0;
  font-size: 12px;
  color: var(--text-secondary);
}
</style>
