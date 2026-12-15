<script setup lang="ts">
import type { CourseStage } from '../../ipc/types';
import BrandMark from './BrandMark.vue';

export interface StepItem {
  id: CourseStage;
  index: number;
  label: string;
}

const STUDIO_STEPS: StepItem[] = [
  { id: 'intake', index: 1, label: '导入课件' },
  { id: 'script', index: 2, label: '编排讲稿' },
  { id: 'sample', index: 3, label: '预览样片' },
  { id: 'produce', index: 4, label: '制作全课' },
  { id: 'review', index: 5, label: '检查交付' },
];

const props = defineProps<{
  activeStep: CourseStage;
  inStartView: boolean;
  maxUnlockedIndex: number;
  demoMode: boolean;
  readOnlyStore: boolean;
  projectTitle: string | null;
  theme?: 'light' | 'dark';
}>();

const emit = defineEmits<{
  goHome: [];
  selectStep: [step: CourseStage];
  openSpeaker: [trigger: HTMLElement | null];
  openSettings: [trigger: HTMLElement | null];
  toggleTheme: [];
}>();

function stepStatus(step: StepItem): 'active' | 'done' | 'locked' | 'available' {
  if (!props.inStartView && props.activeStep === step.id) return 'active';
  if (step.index < props.maxUnlockedIndex) return 'done';
  if (step.index <= props.maxUnlockedIndex) return 'available';
  return 'locked';
}

function handleStepClick(step: StepItem) {
  if (props.inStartView) return;
  if (step.index <= props.maxUnlockedIndex) {
    emit('selectStep', step.id);
  }
}
</script>

<template>
  <header class="step-header" role="banner">
    <div class="header-left">
      <button
        type="button"
        class="brand-home-btn"
        :aria-label="inStartView ? '智课工坊首页' : '回到项目起点'"
        @click="emit('goHome')"
      >
        <BrandMark :size="28" />
        <span class="brand-text">
          <span class="brand-name">智课工坊</span>
          <span v-if="projectTitle && !inStartView" class="project-crumb" :title="projectTitle">
            {{ projectTitle }}
          </span>
        </span>
      </button>
    </div>

    <nav class="step-nav" aria-label="五步制作进度">
      <ol class="step-list">
        <li v-for="step in STUDIO_STEPS" :key="step.id" class="step-item">
          <button
            type="button"
            class="step-btn"
            :class="stepStatus(step)"
            :disabled="inStartView || step.index > maxUnlockedIndex"
            :aria-current="!inStartView && activeStep === step.id ? 'step' : undefined"
            @click="handleStepClick(step)"
          >
            <span class="step-circle tabular-nums">{{ step.index }}</span>
            <span class="step-label">{{ step.label }}</span>
          </button>
        </li>
      </ol>
    </nav>

    <div class="header-right">
      <span v-if="demoMode" class="status-pill demo" title="当前使用类型化演示数据，不产生真实成片">
        演示模式
      </span>
      <span v-if="readOnlyStore" class="status-pill block" title="工程版本高于当前程序，仅可只读查看">
        只读工程
      </span>
      <button
        type="button"
        class="btn-ghost"
        aria-label="打开声音中心"
        @click="emit('openSpeaker', $event.currentTarget as HTMLElement)"
      >
        声音中心
      </button>
      <button
        type="button"
        class="btn-secondary"
        aria-label="打开模型与系统设置"
        @click="emit('openSettings', $event.currentTarget as HTMLElement)"
      >
        设置
      </button>
    </div>
  </header>
</template>

<style scoped>
.step-header {
  height: var(--header-height);
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-4);
  padding: 0 var(--space-5);
  background: var(--surface-chrome);
  border-bottom: 1px solid var(--border-subtle);
}

.header-left {
  display: flex;
  align-items: center;
  min-width: 0;
  max-width: 260px;
}

.brand-home-btn {
  display: inline-flex;
  align-items: center;
  gap: var(--space-3);
  padding: 6px 10px 6px 4px;
  border: 1px solid transparent;
  border-radius: var(--radius-btn);
  background: transparent;
  text-align: left;
  min-width: 0;
}

.brand-home-btn:hover {
  background: var(--surface-track);
}

.brand-text {
  display: flex;
  flex-direction: column;
  min-width: 0;
}

.brand-name {
  font-size: 15px;
  font-weight: 600;
  color: var(--text-primary);
  line-height: 1.25;
}

.project-crumb {
  font-size: 12px;
  color: var(--text-secondary);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  max-width: 180px;
}

.step-nav {
  flex: 1;
  display: flex;
  justify-content: center;
  min-width: 0;
}

.step-list {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  list-style: none;
  margin: 0;
  padding: 0;
}

.step-btn {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 6px 12px;
  border: 1px solid transparent;
  border-radius: var(--radius-pill);
  background: transparent;
  color: var(--text-secondary);
  font-size: 13px;
  transition: background var(--motion-fast) var(--ease-standard), color var(--motion-fast) var(--ease-standard);
}

.step-btn:hover:not(:disabled) {
  background: var(--surface-track);
  color: var(--text-primary);
}

.step-btn.active {
  background: var(--surface-active-cue);
  border-color: var(--accent-border);
  color: var(--text-primary);
  font-weight: 600;
}

.step-btn.active .step-circle {
  background: var(--accent-primary);
  color: var(--accent-primary-ink);
  border-color: var(--accent-primary);
}

.step-btn.done .step-circle {
  border-color: var(--status-ok);
  color: var(--status-ok);
}

.step-circle {
  width: 22px;
  height: 22px;
  border-radius: 50%;
  border: 1px solid var(--border-subtle);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 11px;
  font-weight: 600;
}

.header-right {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  flex-shrink: 0;
}

@media (max-width: 1080px) {
  .step-label {
    display: none;
  }
  .step-btn.active .step-label {
    display: inline;
  }
}

@media (max-width: 760px) {
  .step-header {
    padding: 0 var(--space-3);
  }
  .project-crumb {
    display: none;
  }
}
</style>
