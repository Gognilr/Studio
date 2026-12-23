<script setup lang="ts">
import { computed, ref } from 'vue';
import { inspectLegacyProject, type LegacyInspectionResult } from '../ipc/client';
import type { ProjectSummary } from '../ipc/types';

const props = defineProps<{
  projects: ProjectSummary[];
  opening?: boolean;
  readOnly?: boolean;
  archiveNotice?: string;
  openError?: string;
}>();

const emit = defineEmits<{
  resume: [project: ProjectSummary];
  changeArchive: [project: ProjectSummary, archived: boolean];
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
  <section class="library-view studio-page" aria-labelledby="lib-heading">
    <div class="lib-head">
      <h1 id="lib-heading" class="step-title">项目库与旧课迁移</h1>
      <div class="lib-controls">
        <input v-model="query" type="search" class="search" aria-label="搜索课程标题" placeholder="搜索课程标题…" />
        <label class="chk">
          <input v-model="showArchived" type="checkbox" />
          <span>显示已归档</span>
        </label>
      </div>
    </div>

    <div class="legacy-panel studio-panel">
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
      <div v-else-if="legacyError" class="legacy-result" role="alert">
        <span class="status-pill warn">{{ legacyError }}</span>
      </div>
    </div>

    <p v-if="archiveNotice" role="status" class="meta">{{ archiveNotice }}</p>
    <div v-if="openError" class="legacy-result" role="alert">{{ openError }}</div>
    <div v-if="filtered.length === 0" class="empty studio-panel">{{ query.trim() ? '没有符合条件的课程。' : '没有可显示的课程。可勾选「显示已归档」查找历史项目。' }}</div>

    <ul v-else class="list studio-panel">
      <li v-for="proj in filtered" :key="proj.id" class="row">
        <div class="info">
          <strong>{{ proj.title }} <small v-if="proj.archived_at" class="archive-badge">已归档</small></strong>
          <span class="meta tabular-nums">
            Rev {{ proj.active_rev }} · 更新于 {{ proj.updated_at.slice(0, 16) }}
          </span>
        </div>
        <div class="row-actions">
          <button v-if="!proj.archived_at" type="button" class="btn-secondary" :disabled="opening" @click="emit('resume', proj)">打开</button>
          <button type="button" class="btn-secondary" :disabled="opening || readOnly"
            :title="readOnly ? '当前项目库只读' : proj.archived_at ? '恢复到最近项目' : '仅从最近项目移出，不删除文件'"
            @click="emit('changeArchive', proj, !proj.archived_at)">{{ proj.archived_at ? '恢复' : '归档' }}</button>
        </div>
      </li>
    </ul>
  </section>
</template>

<style scoped>
.library-view { --studio-page-max: 1280px; display: grid; align-content: start; }
.lib-head { display: flex; justify-content: space-between; flex-wrap: wrap; align-items: center; gap: 12px 16px; }
.step-title { margin: 0; font-size: var(--text-step); line-height: 1.3; }
.lib-controls, .legacy-input-group { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
.search { min-width: 0; min-height: 42px; padding: 6px 12px; border-radius: var(--radius-input); border: 1px solid var(--border-subtle); background: var(--surface-panel); }
.legacy-panel { display: grid; gap: 8px; }
.legacy-row { display: grid; gap: 8px; }
.legacy-label { font-size: 14px; font-weight: 600; }
.legacy-input { flex: 1 1 240px; background: var(--surface-chrome); }
.legacy-result { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 8px; overflow-wrap: anywhere; }
.legacy-result[role="alert"] { color: var(--status-warn); }
.chk { display: inline-flex; align-items: center; gap: 6px; font-size: var(--text-aux); }
.empty { color: var(--text-secondary); border-style: dashed; }
.list { list-style: none; margin: 0; padding: 6px 16px; }
.row { display: flex; align-items: center; justify-content: space-between; gap: 8px 12px; padding: 12px 0; }
.row + .row { border-top: 1px solid var(--border-subtle); }
.row-actions { display: flex; gap: 8px; flex-shrink: 0; }
.archive-badge { color: var(--text-secondary); font-size: var(--text-aux); font-weight: 500; }
.info, .meta { min-width: 0; overflow-wrap: anywhere; }
.info { display: grid; gap: 4px; }
.meta { font-size: var(--text-aux); color: var(--text-secondary); }
@media (max-width: 560px) {
  .lib-controls, .lib-controls .search { width: 100%; }
  .legacy-input-group > button { margin-inline-start: auto; }
}
</style>
