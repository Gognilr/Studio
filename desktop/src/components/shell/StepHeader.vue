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
  </header>
</template>

<style scoped>
.step-header {
  flex-shrink: 0;
  display: grid;
  grid-template-columns: minmax(0, 1fr) auto;
  align-items: center;
  column-gap: 24px;
  padding: 0 var(--window-gutter);
  background: var(--surface-chrome);
  border-bottom: 1px solid var(--border-subtle);
}
.header-left, .brand-home-btn, .brand-text { min-width: 0; }
.brand-home-btn {
  display: inline-flex;
  align-items: center;
  gap: 14px;
  height: 52px;
  max-width: 100%;
  margin: 9px 0;
  padding: 0 14px 0 4px;
  border: 1px solid transparent;
  border-radius: var(--radius-btn);
  background: transparent;
  text-align: left;
}
.brand-home-btn:hover { background: var(--surface-track); }
.brand-home-btn svg { flex: none; }
.brand-text { display: flex; flex-direction: column; gap: 3px; }
.brand-name { font-size: 18px; font-weight: 700; color: var(--text-primary); line-height: 1.25; }
.project-crumb {
  color: var(--text-secondary);
  font-size: 12px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.header-right { display: flex; align-items: center; gap: 12px; }
.header-right > button, .header-right > .status-pill { white-space: nowrap; }
.step-nav { grid-column: 1 / -1; min-width: 0; border-top: 1px solid var(--border-subtle); }
.step-list {
  display: grid;
  grid-template-columns: repeat(5, minmax(0, 1fr));
  align-items: stretch;
  list-style: none;
  gap: 12px;
  margin: 0 auto;
  padding: 9px 2px 11px;
}
.step-item { min-width: 0; }
.step-btn {
  position: relative;
  display: flex;
  width: 100%;
  min-height: 45px;
  padding-bottom: 3px;
  align-items: center;
  gap: 11px;
  padding: 0 clamp(8px, 1.2vw, 18px);
  border: 1px solid transparent;
  border-radius: 10px;
  background: transparent;
  color: var(--text-secondary);
  text-align: left;
  font-size: 14px;
  font-weight: 600;
}
/* Segment markers show progression without motion or changing step availability. */
.step-btn::after {
  content: '';
  position: absolute;
  inset: auto 10px 3px;
  height: 2px;
  border-radius: 1px;
  background: var(--border-subtle);
}
.step-btn.active::after,
.step-btn.done::after { background: var(--accent-primary); }
.step-btn:disabled { opacity: 1; color: var(--text-secondary); }
.step-btn:hover:not(:disabled) { background: var(--surface-track); color: var(--text-primary); }
.step-btn.active { background: var(--surface-active-cue); border-color: var(--accent-border); color: var(--accent-primary); }
.step-btn.active .step-circle { background: var(--accent-primary); color: var(--accent-primary-ink); border-color: transparent; }
.step-btn.done .step-circle { background: var(--surface-active-cue); border-color: var(--accent-border); color: var(--accent-primary); }
.step-label { white-space: nowrap; }
.step-circle {
  width: 25px;
  height: 25px;
  flex: none;
  border-radius: 7px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-panel);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 12px;
  font-weight: 700;
}
@media (max-height: 730px) {
  .brand-home-btn { height: 42px; margin-block: 5px; }
  .step-list { padding-block: 6px 7px; }
  .step-btn { min-height: 39px; }
}
@media (max-width: 790px) {
  .step-nav { overflow-x: auto; padding-inline: 2px; }
  .step-list { min-width: 560px; }
  .header-right { gap: 6px; }
}
</style>
