<script setup lang="ts">
import { handleModalKeydown } from '../components/shell/modalKeyboard';
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { useImportSessionStore } from '../stores/session';
import { serviceHost } from '../ipc/scope';

const props = defineProps<{
  triggerEl: HTMLElement | null;
}>();

const emit = defineEmits<{
  close: [];
  authorized: [];
}>();

const session = useImportSessionStore();
const dialogRef = ref<HTMLElement | null>(null);

const includedTextCount = computed(
  () => session.pageScopes.filter((p) => p.includeText).length
);
const slides = computed(() => new Map(session.slides.map((slide) => [slide.page, slide])));
function previewImage(page: number) {
  const slide = slides.value.get(page);
  if (slide?.missingImage) return undefined;
  return slide?.imageDataUrl?.startsWith('data:image/png;base64,') ? slide.imageDataUrl : undefined;
}
let closed = false;
const includedImagesCount = computed(
  () => session.pageScopes.filter((p) => p.includeImage).length
);

function closeAndRestoreFocus() {
  if (closed) return;
  closed = true;
  if (session.scopePending || session.scopeError) session.revokeScope();
  emit('close');
  props.triggerEl?.focus();
}

function handleKeydown(e: KeyboardEvent) {
  handleModalKeydown(e, dialogRef.value, closeAndRestoreFocus);
}

async function confirmScope() {
  if (closed || session.scopePending) return;
  const confirmed = await session.authorizeCurrentScope();
  if (!confirmed || closed || session.requiresCloudAuth) return;
  emit('authorized');
  closeAndRestoreFocus();
}

onMounted(() => {
  window.addEventListener('keydown', handleKeydown, true);
  dialogRef.value?.focus();
});

onBeforeUnmount(() => {
  closed = true;
  if (session.scopePending || session.scopeError) session.revokeScope();
  window.removeEventListener('keydown', handleKeydown, true);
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
      @keydown.stop
    >
      <header class="modal-header">
        <div>
          <h2 id="scope-preview-title" class="modal-title">外发内容范围预览</h2>
          <p class="modal-sub">
            {{ session.scriptSource }} · {{ session.modelName }} · {{ serviceHost(session.modelBaseUrl) ? session.modelBaseUrl : '地址不符合要求' }}
          </p>
          <p class="modal-sub">
            预算上限 {{ Number.isFinite(session.budgetUsd) ? '$' + session.budgetUsd.toFixed(2) : '未设置' }} · 最多调用 {{ session.maxCalls }} 次（每次至多重试 1 次，计入总数）
          </p>
        </div>
        <button type="button" class="btn-ghost" aria-label="关闭范围预览" @click="closeAndRestoreFocus">
          关闭
        </button>
      </header>

      <div class="modal-body">
        <div class="scope-summary">
          <span>{{ session.deckFileName }} · 文字及备注 {{ includedTextCount }} 页 · 图片 {{ includedImagesCount }} 页</span>
          <span class="status-pill demo">仅在本机确认范围，未启用外发</span>
          <details>
            <summary>查看附加内容</summary>
            <p>授课对象：{{ session.audience || '未填写' }} · 方式：{{ session.teachingStyle }}</p>
            <p>附加要求：{{ session.extraRequirements || '无' }}</p>
            <p>保护术语：{{ session.glossaryTerms || '无' }}</p>
          </details>
        </div>

        <p v-if="session.scopeError || session.scopeIssue" class="status-pill warn" role="alert">
          {{ session.scopeError || session.scopeIssue }}
        </p>
        <ul class="scope-list">
          <li v-for="item in session.pageScopes" :key="item.page" class="scope-row">
            <div class="scope-page">
              <span class="tabular-nums page-tag">P{{ item.page }}</span>
              <details>
                <summary class="scope-title" :title="item.title">{{ item.title }}</summary>
                <template v-if="item.includeText">
                  <p>{{ slides.get(item.page)?.bodyText }}</p>
                  <p>备注：{{ slides.get(item.page)?.sourceNotes || '无' }}</p>
                </template>
                <img v-if="item.includeImage && previewImage(item.page)" :src="previewImage(item.page)"
                     width="240" :alt="`第 ${item.page} 页预览`" />
              </details>
            </div>
            <div class="scope-toggles">
              <label class="toggle-chip">
                <input v-model="item.includeText" type="checkbox" :disabled="session.scopePending"
                       :aria-label="`第 ${item.page} 页文字及备注`" />
                <span>文字</span>
              </label>
              <label class="toggle-chip">
                <input v-model="item.includeImage" type="checkbox" :disabled="session.scopePending || (!previewImage(item.page) && !item.includeImage)"
                       :aria-label="`第 ${item.page} 页图片`" />
                <span>图片</span>
              </label>
            </div>
          </li>
        </ul>
      </div>

      <footer class="modal-footer">
        <button v-if="session.lastScopeSha" type="button" class="btn-ghost" @click="session.revokeScope()">
          撤回本次确认
        </button>
        <button type="button" class="btn-secondary" @click="closeAndRestoreFocus">
          取消
        </button>
        <button
          type="button"
          class="btn-primary"
          :disabled="session.scopePending || !!session.scopeIssue"
          @click="confirmScope"
        >
          {{ session.scopePending ? '正在核对…' : '在本机确认范围' }}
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

.scope-summary { border: 1px solid var(--accent-border); background: var(--surface-active-cue); overflow-wrap: anywhere; }
.scope-row { align-items: flex-start; flex-wrap: wrap; padding: 10px 12px; background: var(--surface-panel); }
.scope-page { flex: 1 1 220px; align-items: start; }
.scope-page details { min-width: 0; overflow-wrap: anywhere; }
.scope-page img { display: block; max-width: 100%; height: auto; }
.scope-title { white-space: normal; overflow-wrap: anywhere; }
.scope-toggles { flex-wrap: wrap; gap: 8px; }
.toggle-chip { padding: 4px 8px; border: 1px solid var(--border-subtle); border-radius: var(--radius-input); background: var(--surface-chrome); }
.modal-sub { overflow-wrap: anywhere; }
</style>
