<script setup lang="ts">
import { computed, ref } from 'vue';
import { inspectLegacyProject, type LegacyInspectionResult } from '../ipc/client';
import type { ProjectSummary } from '../ipc/types';

const props = defineProps<{
  projects: ProjectSummary[];
  opening?: boolean;
  openError?: string;
}>();

const emit = defineEmits<{
  resume: [project: ProjectSummary];
}>();

const query = ref('');
const showArchived = ref(false);
const legacyDirPath = ref('');
const inspectingLegacy = ref(false);
const legacyResult = ref<LegacyInspectionResult | null>(null);
const legacyError = ref<string | null>(null);

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase();
  return props.projects.filter((p) => {
    if (!showArchived.value && p.archived_at) return false;
    if (!q) return true;
    return p.title.toLowerCase().includes(q);
  });
});

async function handleInspectLegacy() {
  const dir = legacyDirPath.value.trim();
  if (!dir) return;
  inspectingLegacy.value = true;
  legacyError.value = null;
  const res = await inspectLegacyProject(dir);
  inspectingLegacy.value = false;
  if (res.ok) {
    legacyResult.value = res.data;
  } else {
    legacyResult.value = null;
    legacyError.value = res.error.message;
  }
}
</script>

<template>
  <section class="library-view" aria-labelledby="lib-heading">
    <div class="lib-head">
      <h1 id="lib-heading" class="step-title">项目库与旧课迁移</h1>
      <div class="lib-controls">
        <input v-model="query" type="search" class="search" placeholder="搜索课程标题…" />
        <label class="chk">
          <input v-model="showArchived" type="checkbox" />
          <span>显示已归档</span>
        </label>
      </div>
    </div>

    <div class="legacy-panel">
      <div class="legacy-row">
        <label for="legacy-dir-input" class="legacy-label">旧版 / V3 课程目录（只读白名单核验）</label>
        <div class="legacy-input-group">
          <input
            id="legacy-dir-input"
            v-model="legacyDirPath"
            type="text"
            class="search legacy-input"
            placeholder="例如：E:\LegacyCourses\2025安全巡检"
          />
          <button
            type="button"
            class="btn-secondary"
            :disabled="!legacyDirPath.trim() || inspectingLegacy"
            @click="handleInspectLegacy"
          >
            {{ inspectingLegacy ? '检查中…' : '只读检查旧目录' }}
          </button>
        </div>
      </div>
      <div v-if="legacyResult" class="legacy-result">
        <span class="status-pill demo">{{ legacyResult.format }} · {{ legacyResult.status }}</span>
        <span class="meta">{{ legacyResult.title }}：{{ legacyResult.explanation }}</span>
      </div>
      <div v-else-if="legacyError" class="legacy-result">
        <span class="status-pill warn">{{ legacyError }}</span>
      </div>
    </div>

    <div v-if="openError" class="legacy-result" role="alert">项目未打开：{{ openError }}</div>
    <div v-if="filtered.length === 0" class="empty">暂无匹配项目。旧版课程请通过上方只读检查导入副本并重绑本机资源。</div>

    <ul v-else class="list">
      <li v-for="proj in filtered" :key="proj.id" class="row">
        <div class="info">
          <strong>{{ proj.title }}</strong>
          <span class="meta tabular-nums">
            Rev {{ proj.active_rev }} · 更新于 {{ proj.updated_at.slice(0, 16) }}
          </span>
        </div>
        <button type="button" class="btn-secondary" :disabled="opening" @click="emit('resume', proj)">打开</button>
      </li>
    </ul>
  </section>
</template>

<style scoped>
.library-view {
  padding: var(--space-5);
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}
.lib-head {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: var(--space-3);
}
.step-title {
  margin: 0;
  font-size: var(--text-step);
}
.lib-controls {
  display: flex;
  align-items: center;
  gap: var(--space-3);
}
.search {
  padding: 6px 12px;
  border-radius: var(--radius-input);
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
}
.legacy-panel {
  padding: var(--space-4);
  border-radius: var(--radius-stage);
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.legacy-row {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.legacy-label {
  font-size: 13px;
  font-weight: 600;
}
.legacy-input-group {
  display: flex;
  gap: var(--space-2);
}
.legacy-input {
  flex: 1;
}
.legacy-result {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
  margin-top: 4px;
}
.chk {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  font-size: 13px;
}
.empty {
  padding: var(--space-6);
  border-radius: var(--radius-stage);
  background: var(--surface-panel);
  color: var(--text-secondary);
}
.list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}
.row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--space-3) var(--space-4);
  border-radius: var(--radius-stage);
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
}
.info {
  display: flex;
  flex-direction: column;
  gap: 4px;
}
.meta {
  font-size: 12px;
  color: var(--text-secondary);
}
</style>
