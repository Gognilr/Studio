<script setup lang="ts">
import { computed, ref } from 'vue';
import type { IpcErrorBody, ProjectSummary } from '../ipc/types';
import { useImportSessionStore } from '../stores/session';
import BrandMark from '../components/shell/BrandMark.vue';

const props = defineProps<{
  projects: ProjectSummary[];
  readOnlyStore: boolean;
  lastError: IpcErrorBody | null;
  opening?: boolean;
  openError?: string;
}>();

const emit = defineEmits<{
  openIntake: [];
  resumeProject: [project: ProjectSummary];
  enterVoiceOnly: [];
  retryDiagnostics: [];
}>();

const session = useImportSessionStore();
const dragOver = ref(false);
const fileInputRef = ref<HTMLInputElement | null>(null);
const filterQuery = ref('');

const visibleProjects = computed(() => {
  const q = filterQuery.value.trim().toLowerCase();
  if (!q) return props.projects;
  return props.projects.filter((p) => p.title.toLowerCase().includes(q));
});

function triggerFileSelect() {
  fileInputRef.value?.click();
}

async function handleFileInput(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file) return;
  await handleDeckFile(file);
  input.value = '';
}

async function handleDrop(event: DragEvent) {
  dragOver.value = false;
  const file = event.dataTransfer?.files?.[0];
  if (!file) return;
  await handleDeckFile(file);
}

async function handleDeckFile(file: File) {
  if (props.readOnlyStore || props.opening || session.parsing) return;
  const ok = await session.importDeckFile(file);
  if (ok) emit('openIntake');
}

function handleLoadDemo() {
  if (props.opening) return;
  session.loadDemoDeck();
  emit('openIntake');
}

function handleOpenExistingFromConflict() {
  const conflict = session.duplicateConflict;
  if (!conflict) return;
  if (session.parsing || props.opening) return;
  const match = session.duplicateProject ?? props.projects.find(p => p.id === conflict.existingProjectId);
  session.dismissDuplicate();
  if (match) {
    emit('resumeProject', match);
  }
}

async function handleCreateCopyFromConflict() {
  if (!props.readOnlyStore && !props.opening && await session.resolveDuplicateAsCopy()) emit('openIntake');
}

</script>

<template>
  <section class="start-view" aria-labelledby="start-hero-title">
    <div v-if="readOnlyStore" class="banner banner-block" role="alert">
      <strong>只读工程保护已启用</strong>
      <span>当前工程数据库版本高于本机程序，仅允许查看内容，不会写入或覆盖旧文件。</span>
    </div>

    <div v-if="openError" class="banner banner-block" role="alert">
      <strong>项目未打开：{{ openError }}</strong>
    </div>

    <div v-if="session.lastBackendError" class="banner banner-block" role="alert">
      <strong>课件导入失败：{{ session.lastBackendError }}</strong>
      <span>仅支持未加密、无宏的 .pptx 文件；如为旧版 .ppt 请先另存为 .pptx 后重新导入。</span>
    </div>

    <div v-if="lastError" class="banner banner-warn" role="alert">
      <div>
        <strong>环境检测提示：{{ lastError.message }}</strong>
        <span v-if="lastError.action"> · {{ lastError.action }}</span>
      </div>
      <button type="button" class="btn-secondary" @click="emit('retryDiagnostics')">
        重新检测
      </button>
    </div>

    <div
      v-if="session.duplicateConflict"
      class="banner banner-warn duplicate-box"
      role="alertdialog"
      aria-label="检测到相同课件"
    >
      <div>
        <strong>已存在相同课件（{{ session.duplicateConflict.existingTitle }}）</strong>
        <p class="banner-desc">
          检测到与已有项目相同的 SHA-256 指纹，不会自动覆盖原项目。请选择打开已有项目或创建独立副本。
        </p>
      </div>
      <div class="duplicate-actions">
        <button type="button" class="btn-secondary" :disabled="session.parsing || opening" @click="handleOpenExistingFromConflict">
          打开已有项目
        </button>
        <button type="button" class="btn-primary" :disabled="session.parsing || opening || readOnlyStore" @click="handleCreateCopyFromConflict">
          {{ session.parsing ? '正在创建副本…' : '创建独立副本' }}
        </button>
        <button type="button" class="btn-ghost" :disabled="session.parsing || opening" @click="session.dismissDuplicate()">
          取消
        </button>
      </div>
    </div>

    <div class="hero-card">
      <div class="hero-copy">
        <BrandMark :size="36" with-ribbon />
        <h1 id="start-hero-title" class="hero-title"><span>把培训课件变成</span><span>讲得清、听得懂的微课</span></h1>
        <p class="hero-sub">
          导入 PPTX，核对讲稿与发音，生成样片确认后再批量制作。全程离线配音，外发内容由你逐页授权。
        </p>
      </div>

      <div
        class="drop-zone"
        :class="{ active: dragOver }"
        @dragover.prevent="dragOver = true"
        @dragleave="dragOver = false"
        @drop.prevent="handleDrop"
      >
        <input
          ref="fileInputRef"
          type="file"
          accept=".pptx"
          :disabled="opening || readOnlyStore"
          class="sr-only"
          tabindex="-1"
          aria-label="选择本地课件文件"
          @change="handleFileInput"
        />
        <h2 class="drop-title">拖入 PPTX，或选择课件</h2>
        <p class="drop-meta">支持读取备注与页面文字；缺 Office 时自动保留文字并提示补图</p>
        <div class="hero-actions">
          <button type="button" class="btn-primary" :disabled="opening || readOnlyStore" @click="triggerFileSelect">
            选择课件
          </button>
          <button type="button" class="btn-secondary" :disabled="opening" @click="handleLoadDemo">
            载入示例课件
          </button>
          <button type="button" class="btn-ghost" :disabled="opening" @click="emit('enterVoiceOnly')">
            仅配音（无 PPT）
          </button>
        </div>
      </div>
    </div>

    <!-- ResumeList: hidden automatically when 0 projects (UI.md) -->
    <section v-if="projects.length > 0" class="resume-section" aria-labelledby="resume-heading">
      <div class="resume-header">
        <h2 id="resume-heading" class="section-title">
          最近项目 <span class="tabular-nums count-badge">{{ projects.length }}</span>
        </h2>
        <input
          v-if="projects.length > 6"
          v-model="filterQuery"
          type="search"
          class="resume-search"
          placeholder="按课程名称筛选…"
          aria-label="筛选最近项目"
        />
      </div>

      <ul class="resume-list">
        <li v-for="proj in visibleProjects" :key="proj.id" class="resume-row">
          <div class="resume-thumb" aria-hidden="true">
            <span>R{{ proj.active_rev }}</span>
          </div>
          <div class="resume-info">
            <div class="resume-title" :title="proj.title">{{ proj.title }}</div>
            <div class="resume-meta">
              <span class="status-pill">本机项目</span>
              <span class="tabular-nums">{{ proj.updated_at.slice(0, 16).replace('T', ' ') }}</span>
            </div>
          </div>
          <button
            type="button"
            class="btn-secondary"
            :disabled="opening"
            @click="emit('resumeProject', proj)"
          >
            继续
          </button>
        </li>
      </ul>
    </section>
  </section>
</template>

<style scoped>
.start-view {
  max-width: 1296px;
  width: 100%;
  margin: 0 auto;
  padding: clamp(22px, 4.5vh, 48px) var(--window-gutter) 36px;
  display: grid;
  gap: var(--space-6);
}

.banner {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-3) var(--space-4);
  border-radius: var(--radius-stage);
  border: 1px solid var(--border-subtle);
  background: var(--surface-panel);
  font-size: var(--text-aux);
}

.banner-block { border-color: var(--status-block-border); color: var(--status-block); }
.banner-warn { border-color: var(--status-warn-border); color: var(--status-warn); }
.banner-desc { margin: var(--space-1) 0 0; color: var(--text-secondary); }
.duplicate-actions { display: flex; flex-wrap: wrap; gap: var(--space-2); }

.hero-card {
  display: grid;
  grid-template-columns: minmax(0, 1.08fr) minmax(340px, 1fr);
  align-items: center;
  gap: clamp(26px, 5vw, 72px);
  padding: clamp(30px, 4.6vw, 66px);
  border: 1px solid var(--border-subtle);
  border-radius: 18px;
  background: var(--surface-panel);
}

.hero-copy { min-width: 0; padding-block: var(--space-2); }
.hero-copy :deep(.brand-mark-wrap) { width: min(270px, 100%); gap: var(--space-4); }
.hero-copy :deep(.sample-ribbon) { flex: 1; min-width: 0; opacity: .82; }

.hero-title {
  margin: var(--space-5) 0 var(--space-3);
  color: var(--text-primary);
  font-size: clamp(33px, 3.25vw, 48px);
  line-height: 1.23;
  font-weight: 600;
  letter-spacing: -.035em;
  text-wrap: balance;
}

.hero-title span { display: block; }
.hero-title span + span { margin-top: 0.12em; }
.hero-sub { max-width: 32em; margin: 0; color: var(--text-secondary); font-size: var(--text-body); line-height: 1.75; }

.drop-zone {
  display: grid;
  align-content: center;
  gap: var(--space-2);
  min-width: 0;
  padding: clamp(22px, 3.1vw, 44px);
  border: 1px dashed var(--wave-unplayed);
  border-radius: var(--radius-stage);
  background: var(--surface-chrome);
  transition: border-color var(--motion-fast) var(--ease-standard), background var(--motion-fast) var(--ease-standard);
}

.drop-zone.active { border-color: var(--accent-primary); background: var(--surface-active-cue); }
.drop-title { margin: 0; font-size: var(--text-heading); line-height: 1.5; font-weight: 600; }
.drop-meta { margin: 0; color: var(--text-secondary); font-size: var(--text-aux); line-height: 1.65; }

.hero-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 10px; margin-top: var(--space-3); }
.hero-actions .btn-primary { flex: 1 0 100%; min-height: 48px; }
.hero-actions .btn-secondary { border-color: transparent; box-shadow: none; background: transparent; color: var(--text-secondary); }
.hero-actions .btn-secondary:hover:not(:disabled) { color: var(--text-primary); background: var(--surface-track); }
.hero-actions .btn-ghost { padding-inline: var(--space-4); }

.resume-section { display: grid; gap: var(--space-3); min-width: 0; }
.resume-header { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-3); }
.section-title { display: inline-flex; align-items: center; gap: var(--space-2); margin: 0; font-size: var(--text-heading); font-weight: 600; }
.count-badge { padding: 2px var(--space-2); border-radius: var(--radius-pill); background: var(--surface-track); color: var(--text-secondary); font-size: 12px; }
.resume-search { width: min(240px, 100%); min-height: 40px; padding: 6px var(--space-3); border: 1px solid var(--border-subtle); border-radius: var(--radius-input); background: var(--surface-panel); font-size: var(--text-aux); }
.resume-list { display: grid; gap: var(--space-2); margin: 0; padding: 2px; list-style: none; }
.resume-row { display: flex; align-items: center; gap: var(--space-4); min-height: 70px; padding: var(--space-3) var(--space-4); border: 1px solid var(--border-subtle); border-radius: var(--radius-stage); background: var(--surface-panel); }
.resume-thumb { display: grid; place-items: center; inline-size: 60px; aspect-ratio: 16/9; flex: none; border-radius: 6px; border: 1px solid var(--accent-border); background: var(--surface-active-cue); color: var(--accent-primary); font-size: var(--text-aux); }
.resume-info { flex: 1; min-width: 0; }
.resume-title { font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.resume-meta { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2); margin-top: var(--space-1); color: var(--text-secondary); font-size: 12px; }
.resume-row > button { flex: none; }

@media (max-width: 960px) {
  .hero-card { gap: var(--space-6); padding: var(--space-6); min-width: 0; grid-template-columns: minmax(0, 1fr) minmax(300px, 1fr); }
  .hero-title { font-size: clamp(28px, 4.35vw, 37px); }
}
@media (max-width: 760px) {
  .hero-card { grid-template-columns: minmax(0, 1fr); align-items: start; }
  .drop-zone { padding: var(--space-5); }
}
</style>
