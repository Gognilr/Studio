<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { useImportSessionStore } from '../stores/session';

const props = defineProps<{
  triggerEl: HTMLElement | null;
}>();

const emit = defineEmits<{
  close: [];
  authorized: [];
}>();

const session = useImportSessionStore();
const dialogRef = ref<HTMLElement | null>(null);

const includedPagesCount = computed(
  () => session.pageScopes.filter((p) => p.includeText || p.includeImage).length
);
const includedImagesCount = computed(
  () => session.pageScopes.filter((p) => p.includeImage).length
);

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

function confirmScope() {
  session.authorizeCurrentScope();
  emit('authorized');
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
      aria-labelledby="scope-preview-title"
      tabindex="-1"
    >
      <header class="modal-header">
        <div>
          <h2 id="scope-preview-title" class="modal-title">外发内容范围预览</h2>
          <p class="modal-sub">
            提供方：{{ session.scriptSource }} · 预算上限 ${{ session.budgetUsd.toFixed(2) }} · 最大调用 {{ session.maxCalls }} 次
          </p>
        </div>
        <button type="button" class="btn-ghost" aria-label="关闭范围预览" @click="closeAndRestoreFocus">
          关闭
        </button>
      </header>

      <div class="modal-body">
        <div class="scope-summary">
          <span>本次将发送 <strong class="tabular-nums">{{ includedPagesCount }}</strong> 页文本，其中 <strong class="tabular-nums">{{ includedImagesCount }}</strong> 页附带页面图片。</span>
          <span class="status-pill demo">M1 仅本地模拟授权，不发起真实网络请求</span>
        </div>

        <ul class="scope-list">
          <li v-for="item in session.pageScopes" :key="item.page" class="scope-row">
            <div class="scope-page">
              <span class="tabular-nums page-tag">P{{ item.page }}</span>
              <span class="scope-title" :title="item.title">{{ item.title }}</span>
            </div>
            <div class="scope-toggles">
              <label class="toggle-chip">
                <input v-model="item.includeText" type="checkbox" />
                <span>发文字</span>
              </label>
              <label class="toggle-chip">
                <input v-model="item.includeImage" type="checkbox" />
                <span>发图片</span>
              </label>
            </div>
          </li>
        </ul>
      </div>

      <footer class="modal-footer">
        <button type="button" class="btn-secondary" @click="closeAndRestoreFocus">
          取消
        </button>
        <button
          type="button"
          class="btn-primary"
          :disabled="includedPagesCount === 0"
          @click="confirmScope"
        >
          确认范围并保存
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

.scope-summary {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  margin-bottom: var(--space-4);
  font-size: 13px;
}

.scope-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}

.scope-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-2) var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
}

.scope-page {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  min-width: 0;
}

.page-tag {
  font-size: 12px;
  color: var(--accent-primary);
  font-weight: 600;
}

.scope-title {
  font-size: 13px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.scope-toggles {
  display: flex;
  gap: var(--space-3);
  flex-shrink: 0;
}

.toggle-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 12px;
}
</style>
