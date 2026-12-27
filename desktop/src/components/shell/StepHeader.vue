<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from 'vue';
import type { CourseStage } from '../../ipc/types';
import { isTauriRuntime } from '../../ipc/client';
const minusIcon = new URL('../../assets/lucide/minus.svg', import.meta.url).href;
const squareIcon = new URL('../../assets/lucide/square.svg', import.meta.url).href;
const copyIcon = new URL('../../assets/lucide/copy.svg', import.meta.url).href;
const xIcon = new URL('../../assets/lucide/x.svg', import.meta.url).href;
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
  evidence?: Record<string,string>;
}>();

const emit = defineEmits<{
  goHome: [];
  selectStep: [step: CourseStage];
  openSpeaker: [trigger: HTMLElement | null];
  openSettings: [trigger: HTMLElement | null];

}>();

const desktopWindow = isTauriRuntime();
const hasNativeWindowApi =
  desktopWindow &&
  typeof (window as unknown as { __TAURI_INTERNALS__?: { metadata?: unknown } }).__TAURI_INTERNALS__?.metadata !== 'undefined';
const isMaximized = ref(false);
const windowNotice = ref('');
let unlistenResize: (() => void) | null = null;

async function syncMaximizedState() {
  if (!hasNativeWindowApi) return;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    isMaximized.value = await getCurrentWindow().isMaximized();
  } catch {
    // 忽略非桌面端环境
  }
}

async function minimizeWindow() {
  if (!hasNativeWindowApi) return;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().minimize();
  } catch { windowNotice.value = '窗口最小化失败，请重试或使用系统窗口菜单。'; }
}

async function toggleMaximizeWindow() {
  if (!hasNativeWindowApi) return;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().toggleMaximize();
    isMaximized.value = await getCurrentWindow().isMaximized();
  } catch { windowNotice.value = '窗口最大化或还原失败，请重试或使用系统窗口菜单。'; }
}

async function closeWindow() {
  if (!hasNativeWindowApi) return;
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    await getCurrentWindow().close();
  } catch { windowNotice.value = '窗口关闭失败，请重试或使用系统窗口菜单。'; }
}

function handleHeaderDblClick(e: MouseEvent) {
  if (!hasNativeWindowApi) return;
  if ((e.target as HTMLElement | null)?.closest('button, a, input, select')) return;
  void toggleMaximizeWindow();
}

onMounted(async () => {
  if (!hasNativeWindowApi) return;
  await syncMaximizedState();
  try {
    const { getCurrentWindow } = await import('@tauri-apps/api/window');
    unlistenResize = await getCurrentWindow().onResized(() => {
      void syncMaximizedState();
    });
  } catch {}
});

onBeforeUnmount(() => {
  unlistenResize?.();
  unlistenResize = null;
});

function stepStatus(step: StepItem): 'active' | 'done' | 'locked' | 'available' {
  if (!props.inStartView && props.activeStep === step.id) return 'active';
  if (['已导入','已核对','可播放','有候选','主审已确认'].includes(props.evidence?.[step.id] ?? '')) return 'done';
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
  <header class="step-header" role="banner" data-tauri-drag-region @dblclick="handleHeaderDblClick">
    <div class="header-left" data-tauri-drag-region>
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

    <nav v-if="!inStartView" class="step-nav" aria-label="五步制作进度">
      <ol class="step-list">
        <li v-for="step in STUDIO_STEPS" :key="step.id" class="step-item">
          <button
            type="button"
            class="step-btn"
            :class="stepStatus(step)"
            :disabled="inStartView || step.index > maxUnlockedIndex"
            :title="step.label + '：' + (evidence?.[step.id] || '待处理')"
            :aria-current="!inStartView && activeStep === step.id ? 'step' : undefined"
            @click="handleStepClick(step)"
          >
            <span class="step-circle tabular-nums">{{ step.index }}</span>
            <span class="step-label">{{ step.label }}</span><small class="step-evidence">{{ evidence?.[step.id] }}</small>
          </button>
        </li>
      </ol>
    </nav>

    <div class="header-right" data-tauri-drag-region>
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
      <div v-if="desktopWindow" class="window-controls" role="group" aria-label="窗口控制">
        <button
          type="button"
          class="win-btn"
          title="最小化"
          aria-label="最小化窗口"
          @click="minimizeWindow"
        >
          <img :src="minusIcon" alt="" width="14" height="14" />
        </button>
        <button
          type="button"
          class="win-btn"
          :title="isMaximized ? '还原窗口' : '最大化'"
          :aria-label="isMaximized ? '还原窗口' : '最大化窗口'"
          @click="toggleMaximizeWindow"
        >
          <img :src="isMaximized ? copyIcon : squareIcon" alt="" width="14" height="14" />
        </button>
        <button
          type="button"
          class="win-btn win-close"
          title="关闭"
          aria-label="关闭窗口"
          @click="closeWindow"
        >
          <img :src="xIcon" alt="" width="14" height="14" />
        </button>
      </div>
    </div>
    <span v-if="windowNotice" class="window-note" role="alert">{{ windowNotice }}</span>
  </header>
</template>

<style scoped>
.step-header {
  flex-shrink: 0;
  display: grid;
  grid-template-columns: minmax(180px, 1fr) auto minmax(180px, 1fr);
  align-items: center;
  column-gap: 16px;
  min-height: 60px;
  padding: 6px var(--window-gutter);
  background: var(--surface-chrome);
  border-bottom: 1px solid var(--border-subtle);
}
.header-left {
  justify-self: start;
  min-width: 0;
  max-width: 100%;
}
.brand-home-btn,
.brand-text {
  min-width: 0;
}
.brand-home-btn {
  display: inline-flex;
  align-items: center;
  gap: 12px;
  height: 46px;
  max-width: 100%;
  margin: 0;
  padding: 0 10px 0 4px;
  border: 1px solid transparent;
  border-radius: var(--radius-btn);
  background: transparent;
  text-align: left;
  transition: background var(--motion-fast) var(--ease-standard);
}
.brand-home-btn:hover { background: var(--surface-track); }
.brand-home-btn svg { flex: none; }
.brand-text { display: flex; flex-direction: column; gap: 2px; }
.brand-name { font-size: 17px; font-weight: 700; color: var(--text-primary); line-height: 1.2; }
.project-crumb {
  color: var(--text-secondary);
  font-size: 12px;
  line-height: 1.25;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.step-nav {
  justify-self: center;
  min-width: 0;
  max-width: 100%;
}
.step-list {
  display: inline-flex;
  align-items: center;
  list-style: none;
  gap: 4px;
  margin: 0;
  padding: 3px;
  border-radius: 12px;
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
}
.step-item { min-width: 0; }
.step-btn {
  position: relative;
  display: inline-flex;
  width: 100%;
  min-height: 36px;
  align-items: center;
  justify-content: center;
  gap: 7px;
  padding: 0 11px;
  border: 1px solid transparent;
  border-radius: 9px;
  background: transparent;
  color: var(--text-secondary);
  text-align: left;
  font-size: 13px;
  font-weight: 600;
  transition: background var(--motion-fast) var(--ease-standard),
    border-color var(--motion-fast) var(--ease-standard),
    color var(--motion-fast) var(--ease-standard);
}
.step-btn:disabled { opacity: 0.72; color: var(--text-secondary); cursor: default; }
.step-btn:hover:not(:disabled) { background: var(--surface-panel); color: var(--text-primary); }
.step-btn.active {
  background: var(--surface-active-cue);
  border-color: var(--accent-border);
  color: var(--accent-primary);
  box-shadow: var(--shadow-control);
}
.step-btn.active .step-circle {
  background: var(--accent-primary);
  color: var(--accent-primary-ink);
  border-color: transparent;
}
.step-btn.done { color: var(--text-primary); }
.step-btn.done .step-circle {
  background: var(--surface-active-cue);
  border-color: var(--accent-border);
  color: var(--accent-primary);
}
.step-label { white-space: nowrap; }
.step-circle {
  width: 22px;
  height: 22px;
  flex: none;
  border-radius: 6px;
  border: 1px solid var(--border-subtle);
  background: var(--surface-panel);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-size: 11px;
  font-weight: 700;
}
.header-right {
  justify-self: end;
  display: flex;
  align-items: center;
  gap: 10px;
}
.header-right > button, .header-right > .status-pill { white-space: nowrap; }
.window-controls {
  display: inline-flex;
  align-items: center;
  gap: 2px;
  margin-left: 6px;
  padding-left: 8px;
  border-left: 1px solid var(--border-subtle);
}
.win-btn {
  width: 30px;
  height: 30px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  border: 0;
  border-radius: 7px;
  background: transparent;
  color: var(--text-secondary);
  transition: background var(--motion-fast) var(--ease-standard), color var(--motion-fast) var(--ease-standard);
}
.win-btn:hover {
  background: var(--surface-track);
  color: var(--text-primary);
}
.win-btn.win-close:hover {
  background: var(--status-block);
  color: #ffffff;
}

/* One chrome row; keep longer labels available to keyboard users via title. */
.step-header { position:relative;display:flex;min-height:44px;gap:12px;padding:2px 12px; }
.header-left {flex:1;min-width:0}.brand-home-btn{height:36px}.step-nav{min-width:0}.header-right{margin-left:auto;flex-shrink:0}.step-btn{min-height:32px;padding:2px 5px}
.step-evidence{font-size:11px;color:var(--text-muted)}.step-btn.active .step-evidence {color:inherit}
.window-note{position:absolute;right:8px;top:100%;background:var(--surface-panel);border:1px solid var(--status-block);z-index:10}
@media(max-width:1199px){.step-evidence{position:absolute;clip-path:inset(50%)}.step-header{gap:6px}}
@media(max-width:820px){.step-circle{display:none}.step-header{padding-inline:4px}.header-right{gap:3px}.brand-home-btn{gap:3px}}
@media(max-width:680px){.step-label{font-size:0}.step-circle{display:inline-flex}.header-left{min-width:45px}.brand-text{display:none}}
</style>
