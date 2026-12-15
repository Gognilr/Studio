<script setup lang="ts">
import { computed, ref } from 'vue';
import type { IpcErrorBody, ProjectSummary } from '../ipc/types';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import BrandMark from '../components/shell/BrandMark.vue';

const props = defineProps<{
  projects: ProjectSummary[];
  readOnlyStore: boolean;
  lastError: IpcErrorBody | null;
}>();

const emit = defineEmits<{
  openIntake: [];
  resumeProject: [project: ProjectSummary];
  enterVoiceOnly: [];
  retryDiagnostics: [];
}>();

const session = useImportSessionStore();
const editor = useEditorStore();
const dragOver = ref(false);
const fileInputRef = ref<HTMLInputElement | null>(null);
const filterQuery = ref('');

const visibleProjects = computed(() => {
  const q = filterQuery.value.trim().toLowerCase();
  if (!q) return props.projects;
  return props.projects.filter(
    (p) => p.title.toLowerCase().includes(q) || p.last_step.toLowerCase().includes(q)
  );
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
  const existing = props.projects.find((p) =>
    file.name.toLowerCase().includes(p.title.toLowerCase())
  );
  const ok = await session.importDeckFile(
    file,
    existing ? { id: existing.id, title: existing.title } : undefined
  );
  if (ok && !session.duplicateConflict) {
    editor.loadFromSlides(session.slides);
    emit('openIntake');
  }
}

function handleLoadDemo() {
  session.loadDemoDeck();
  editor.loadDefaultDemo();
  emit('openIntake');
}

function handleOpenExistingFromConflict() {
  const conflict = session.duplicateConflict;
  if (!conflict) return;
  const match = props.projects.find((p) => p.id === conflict.existingProjectId);
  session.dismissDuplicate();
  if (match) {
    emit('resumeProject', match);
  }
}

function handleCreateCopyFromConflict() {
  session.resolveDuplicateAsCopy();
  emit('openIntake');
}

function stepLabel(step: string): string {
  const map: Record<string, string> = {
    intake: '导入课件',
    script: '编排讲稿',
    sample: '预览样片',
    produce: '制作全课',
    review: '检查交付',
    delivered: '已交付',
  };
  return map[step] ?? step;
}
</script>

<template>
  <section class="start-view" aria-labelledby="start-hero-title">
    <div v-if="readOnlyStore" class="banner banner-block" role="alert">
      <strong>只读工程保护已启用</strong>
      <span>当前工程数据库版本高于本机程序，仅允许查看内容，不会写入或覆盖旧文件。</span>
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
        <button type="button" class="btn-secondary" @click="handleOpenExistingFromConflict">
          打开已有项目
        </button>
        <button type="button" class="btn-primary" @click="handleCreateCopyFromConflict">
          创建独立副本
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
          accept=".pptx,.ppt,.pdf"
          class="sr-only"
          aria-label="选择本地课件文件"
          @change="handleFileInput"
        />
        <p class="drop-title">将 PPTX 拖到这里，或点击选择本地课件</p>
        <p class="drop-meta">支持读取备注与页面文字；缺 Office 时自动保留文字并提示补图</p>
        <div class="hero-actions">
          <button type="button" class="btn-primary" @click="triggerFileSelect">
            选择课件
          </button>
          <button type="button" class="btn-secondary" @click="handleLoadDemo">
            载入示例课件
          </button>
          <button type="button" class="btn-ghost" @click="emit('enterVoiceOnly')">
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
          placeholder="按课程名称或阶段筛选…"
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
              <span class="status-pill">{{ stepLabel(proj.last_step) }}</span>
              <span v-if="proj.last_unit" class="tabular-nums">上次位置：{{ proj.last_unit }}</span>
              <span class="tabular-nums">{{ proj.updated_at.slice(0, 16).replace('T', ' ') }}</span>
            </div>
          </div>
          <button
            type="button"
            class="btn-secondary"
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
  max-width: 1040px;
  width: 100%;
  margin: 0 auto;
  padding: var(--space-8) var(--space-6);
  display: flex;
  flex-direction: column;
  gap: var(--space-6);
}

.banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-4);
  padding: var(--space-3) var(--space-4);
  border-radius: var(--radius-stage);
  border: 1px solid var(--border-subtle);
  background: var(--surface-panel);
  font-size: 13px;
}

.banner-block {
  border-color: var(--status-block-border);
  color: var(--status-block);
}

.banner-warn {
  border-color: var(--status-warn-border);
  color: var(--status-warn);
}

.banner-desc {
  margin: 4px 0 0;
  color: var(--text-secondary);
}

.duplicate-actions {
  display: flex;
  gap: var(--space-2);
  flex-shrink: 0;
}

.hero-card {
  box-shadow: var(--shadow-card);
  display: grid;
  grid-template-columns: 1.1fr 1fr;
  gap: var(--space-6);
  padding: var(--space-8);
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-stage);
  align-items: center;
}

.hero-title {
  margin: var(--space-4) 0 var(--space-3);
  font-size: var(--text-hero);
  line-height: 1.3;
  font-weight: 600;
}

.hero-sub {
  margin: 0;
  color: var(--text-secondary);
  font-size: 14px;
  line-height: 1.75;
}

.drop-zone {
  padding: var(--space-6);
  border: 1.5px dashed var(--border-subtle);
  border-radius: var(--radius-stage);
  background: var(--surface-track);
  text-align: center;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: var(--space-3);
  transition: border-color var(--motion-fast) var(--ease-standard), background var(--motion-fast) var(--ease-standard);
}

.drop-zone.active {
  border-color: var(--accent-primary);
  background: var(--surface-active-cue);
}

.drop-title {
  margin: 0;
  font-size: 16px;
  font-weight: 600;
}

.drop-meta {
  margin: 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.hero-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: var(--space-3);
  margin-top: var(--space-2);
}

.resume-section {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}

.resume-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-4);
}

.section-title {
  margin: 0;
  font-size: var(--text-heading);
  font-weight: 600;
  display: inline-flex;
  align-items: center;
  gap: var(--space-2);
}

.count-badge {
  font-size: 12px;
  padding: 2px 8px;
  border-radius: var(--radius-pill);
  background: var(--surface-track);
  color: var(--text-secondary);
}

.resume-search {
  width: 240px;
  padding: 6px 12px;
  border-radius: var(--radius-input);
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
  font-size: 13px;
}

.resume-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  max-height: 360px;
  overflow-y: auto;
}

.resume-row {
  display: flex;
  align-items: center;
  gap: var(--space-4);
  padding: var(--space-3) var(--space-4);
  background: var(--surface-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-stage);
}

.resume-thumb {
  width: 56px;
  height: 36px;
  border-radius: 6px;
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  color: var(--accent-primary);
  flex-shrink: 0;
}

.resume-info {
  flex: 1;
  min-width: 0;
}

.resume-title {
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.resume-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-3);
  margin-top: 4px;
  font-size: 12px;
  color: var(--text-secondary);
}

@media (max-width: 900px) {
  .hero-card {
    grid-template-columns: 1fr;
    padding: var(--space-5);
  }
}

.start-view {
  max-width: 1480px;
  padding: clamp(26px, 4vw, 60px) var(--window-gutter) 40px;
  gap: 32px;
}
.hero-card {
  grid-template-columns: minmax(0, 1.22fr) minmax(360px, 1fr);
  align-items: stretch;
  gap: 0;
  padding: 0;
  border-radius: 18px;
  overflow: hidden;
}
.hero-copy {
  position: relative;
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  justify-content: center;
  min-height: clamp(330px, 34vw, 444px);
  padding: clamp(28px, 4vw, 64px);
  background: #202c3b;
  color: #f8f9fa;
}
.hero-copy :deep(svg) { flex-shrink: 0; }
.hero-title {
  max-width: 13em;
  margin: 27px 0 16px;
  font-size: clamp(32px, 3.6vw, 55px);
  line-height: 1.17;
  font-weight: 700;
  letter-spacing: -0.045em;
  text-wrap: balance;
}
.hero-sub { max-width: 33em; color: #d1dae4; font-size: 15px; line-height: 1.8; }
.drop-zone {
  min-width: 0;
  align-self: stretch;
  align-items: flex-start;
  justify-content: center;
  gap: 12px;
  margin: clamp(18px, 3.2vw, 50px);
  padding: clamp(20px, 2.7vw, 40px);
  text-align: left;
  border-style: dashed;
  border-color: var(--accent-border);
  background: var(--surface-shell);
}
.drop-title { font-size: clamp(18px, 1.8vw, 23px); line-height: 1.45; }
.drop-meta { max-width: 26em; font-size: 14px; line-height: 1.7; }
.hero-actions {
  width: 100%;
  justify-content: flex-start;
  gap: 8px 12px;
  margin-top: 14px;
}
.hero-actions .btn-primary { width: 100%; min-height: 48px; justify-content: flex-start; }
.hero-actions .btn-ghost { padding-inline: 12px; }
.resume-header { border-bottom: 1px solid var(--border-subtle); padding-bottom: 13px; }
.resume-row { min-height: 76px; padding: 14px 18px; }
.duplicate-actions { flex-wrap: wrap; gap: 12px; }
@media (max-width: 840px) {
  .hero-card { grid-template-columns: minmax(0, 1fr); }
  .hero-copy { min-height: auto; padding: 26px; }
  .hero-title { margin-top: 14px; max-width: 18em; }
  .drop-zone { margin: 16px; padding: 20px; }
}

.hero-title { max-width: none; }
.hero-title span { display: block; }
.hero-title span + span { margin-top: 0.15em; }
.hero-actions .btn-primary { justify-content: center; }
@media (min-width: 841px) and (max-width: 1150px) {
  .hero-title { font-size: clamp(30px, 3.25vw, 39px); }
}
</style>
