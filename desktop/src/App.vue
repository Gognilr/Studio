<script setup lang="ts">
import { computed, onMounted, ref } from 'vue';
import type { CourseStage, ProjectSummary } from './ipc/types';
import { useStudioStore } from './stores/studio';
import { useImportSessionStore } from './stores/session';
import { useEditorStore } from './stores/editor';
import { useProductionStore } from './stores/production';

import StepHeader from './components/shell/StepHeader.vue';
import StatusFooter from './components/shell/StatusFooter.vue';
import StartView from './views/StartView.vue';
import IntakeView from './views/IntakeView.vue';
import LessonDesk from './views/LessonDesk.vue';
import ProductionView from './views/ProductionView.vue';
import ReviewView from './views/ReviewView.vue';
import AudioOnlyView from './views/AudioOnlyView.vue';
import LibraryView from './views/LibraryView.vue';
import SpeakerSheet from './views/SpeakerSheet.vue';
import ModelSettings from './views/ModelSettings.vue';
import ScopePreview from './views/ScopePreview.vue';
import ExportSheet from './views/ExportSheet.vue';

const studio = useStudioStore();
const session = useImportSessionStore();
const editor = useEditorStore();
const prod = useProductionStore();

const activeSurface = ref<'start' | 'workspace' | 'audio_only' | 'library'>('start');
const theme = ref<'light' | 'dark'>(
  typeof window !== 'undefined' && window.localStorage?.getItem('zhike_theme') === 'dark'
    ? 'dark'
    : 'light'
);

function applyTheme(next: 'light' | 'dark') {
  theme.value = next;
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.theme = next;
  }
  if (typeof window !== 'undefined' && window.localStorage) {
    window.localStorage.setItem('zhike_theme', next);
  }
}

function toggleTheme() {
  applyTheme(theme.value === 'light' ? 'dark' : 'light');
}
const maxUnlockedIndex = ref(1);

const activeModal = ref<'speaker' | 'settings' | 'scope' | 'export' | null>(null);
const modalTriggerEl = ref<HTMLElement | null>(null);

function openModal(kind: 'speaker' | 'settings' | 'scope' | 'export', trigger: HTMLElement | null) {
  modalTriggerEl.value = trigger;
  activeModal.value = kind;
}

function closeModal() {
  activeModal.value = null;
}

function stepToIndex(step: CourseStage): number {
  const map: Record<CourseStage, number> = {
    intake: 1,
    script: 2,
    sample: 3,
    produce: 4,
    review: 5,
    delivered: 5,
  };
  return map[step] ?? 1;
}

function goHome() {
  if (prod.isActiveJob) {
    prod.showCloseGuard = true;
    return;
  }
  activeSurface.value = 'start';
}

function enterStep(step: CourseStage) {
  const idx = stepToIndex(step);
  if (idx > maxUnlockedIndex.value) {
    maxUnlockedIndex.value = idx;
  }
  studio.activeStep = step;
  activeSurface.value = 'workspace';
}

function handleOpenIntake() {
  if (session.demoMode) {
    editor.loadDefaultDemo();
  } else {
    editor.loadFromSlides(session.slides);
  }
  prod.resetReviewAndExport();
  maxUnlockedIndex.value = Math.max(maxUnlockedIndex.value, 1);
  enterStep('intake');
}

function handleResumeProject(project: ProjectSummary) {
  session.loadDemoDeck();
  session.deckTitle = project.title;
  editor.loadDefaultDemo();
  const targetStep = (['intake', 'script', 'sample', 'produce', 'review'].includes(project.last_step)
    ? project.last_step
    : 'script') as CourseStage;
  maxUnlockedIndex.value = Math.max(maxUnlockedIndex.value, stepToIndex(targetStep));
  enterStep(targetStep);
}

function handleEnterVoiceOnly() {
  session.enterVoiceOnlyMode();
  activeSurface.value = 'audio_only';
}

function handleOpenLibrary() {
  activeSurface.value = 'library';
}

function handleJumpToScriptUnit(unitId: string) {
  editor.selectUnit(unitId);
  enterStep('script');
}

const footerConfig = computed(() => {
  if (activeSurface.value === 'start') {
    return {
      statusText: studio.probe
        ? `环境已就绪 · ${studio.probe.os}/${studio.probe.arch} · 项目数 ${studio.projects.length}`
        : '准备就绪：拖入或选择 PPTX 开始新课程',
      statusTone: 'ok' as const,
      backLabel: '项目库与旧课迁移',
      primaryLabel: '载入示例课件',
      primaryDisabled: false,
      secondaryHint: null,
    };
  }

  if (activeSurface.value === 'audio_only') {
    return {
      statusText: session.canSynthesizeVoice
        ? '独立配音模式：已授权讲师声音，可直接执行配音与回执核验'
        : '独立配音模式：请先在声音中心授权讲师',
      statusTone: session.canSynthesizeVoice ? ('ok' as const) : ('warn' as const),
      backLabel: '返回起点',
      primaryLabel: session.canSynthesizeVoice ? '打开声音中心' : '先授权讲师声音',
      primaryDisabled: false,
      secondaryHint: null,
    };
  }

  if (activeSurface.value === 'library') {
    return {
      statusText: `项目库共 ${studio.projects.length} 个项目（支持旧课白名单只读导入）`,
      statusTone: 'normal' as const,
      backLabel: '返回起点',
      primaryLabel: '新建演示课程',
      primaryDisabled: false,
      secondaryHint: null,
    };
  }

  switch (studio.activeStep) {
    case 'intake': {
      const needAuth = session.requiresCloudAuth;
      return {
        statusText: needAuth
          ? '已选择云端讲稿来源，请先确认外发范围'
          : session.canSynthesizeVoice
            ? '课件与讲师声音已就绪，可以进入编排讲稿'
            : '尚未设置讲师（可先编稿，生成样片前需授权声音）',
        statusTone: needAuth ? ('warn' as const) : ('ok' as const),
        backLabel: '返回起点',
        primaryLabel: needAuth ? '确认发送范围' : '进入编排讲稿',
        primaryDisabled: !session.deckLoaded,
        secondaryHint: session.missingImagePages.length > 0 ? `另有 ${session.missingImagePages.length} 页可补图` : null,
      };
    }
    case 'script': {
      const remaining = editor.unreviewedCount;
      return {
        statusText:
          remaining > 0
            ? `还有 ${remaining} 句未核对，可继续逐句检查或进入样片`
            : '全部讲稿已逐句核对完成',
        statusTone: remaining > 0 ? ('warn' as const) : ('ok' as const),
        backLabel: '上一步：导入设置',
        primaryLabel: remaining > 0 ? '查看下一处' : '核对并生成样片',
        primaryDisabled: false,
        secondaryHint: !session.canSynthesizeVoice ? '生成样片前需先授权讲师' : null,
      };
    }
    case 'sample':
      return {
        statusText: session.canSynthesizeVoice
          ? '已确认样片读音与节奏，可进入全课制作'
          : '当前未授权讲师声音，无法合成配音',
        statusTone: session.canSynthesizeVoice ? ('ok' as const) : ('warn' as const),
        backLabel: '上一步：编排讲稿',
        primaryLabel: session.canSynthesizeVoice ? '进入全课制作' : '先授权讲师声音',
        primaryDisabled: false,
        secondaryHint: null,
      };
    case 'produce':
      return {
        statusText:
          prod.state === 'completed'
            ? '模拟制作已完成，可进入检查交付'
            : `当前状态：${prod.currentStage}`,
        statusTone: prod.state === 'interrupted' ? ('block' as const) : ('normal' as const),
        backLabel: '上一步：预览样片',
        primaryLabel: '进入检查交付',
        primaryDisabled: prod.state !== 'completed',
        secondaryHint: prod.state !== 'completed' ? '需完成或推进模拟制作后进入复核' : null,
      };
    case 'review':
    default:
      return {
        statusText: prod.canExport
          ? '阻塞项已清零且全部场景已复看，可预览交付清单'
          : `还有 ${prod.unresolvedBlockingCount} 个阻塞项，${prod.scenes.length - prod.reviewedSceneCount} 个场景待复看`,
        statusTone: prod.canExport ? ('ok' as const) : ('warn' as const),
        backLabel: '上一步：制作全课',
        primaryLabel: '导出交付清单',
        primaryDisabled: !prod.canExport,
        secondaryHint: null,
      };
  }
});

function handleFooterBack() {
  if (activeSurface.value === 'start') {
    handleOpenLibrary();
    return;
  }
  if (activeSurface.value === 'audio_only' || activeSurface.value === 'library') {
    goHome();
    return;
  }
  if (studio.activeStep === 'intake') {
    goHome();
  } else if (studio.activeStep === 'script') {
    enterStep('intake');
  } else if (studio.activeStep === 'sample') {
    enterStep('script');
  } else if (studio.activeStep === 'produce') {
    enterStep('sample');
  } else if (studio.activeStep === 'review') {
    enterStep('produce');
  }
}

function handleFooterPrimary() {
  if (activeSurface.value === 'start' || activeSurface.value === 'library') {
    session.loadDemoDeck();
    handleOpenIntake();
    return;
  }
  if (activeSurface.value === 'audio_only') {
    openModal('speaker', null);
    return;
  }

  switch (studio.activeStep) {
    case 'intake':
      if (session.requiresCloudAuth) {
        openModal('scope', null);
      } else {
        enterStep('script');
      }
      break;
    case 'script':
      if (editor.unreviewedCount > 0) {
        editor.jumpToNextUnreviewed();
      } else if (!session.canSynthesizeVoice) {
        openModal('speaker', null);
      } else {
        enterStep('sample');
      }
      break;
    case 'sample':
      if (!session.canSynthesizeVoice) {
        openModal('speaker', null);
      } else {
        enterStep('produce');
      }
      break;
    case 'produce':
      if (prod.state === 'completed') {
        enterStep('review');
      }
      break;
    case 'review':
      if (prod.canExport) {
        openModal('export', null);
      }
      break;
  }
}

onMounted(async () => {
  await Promise.all([studio.refreshDiagnostics(), studio.refreshProjects()]);
});
</script>

<template>
  <div class="studio-app" :class="{ 'reduced-motion': session.reducedMotion }">
    <StepHeader
      :active-step="studio.activeStep"
      :in-start-view="activeSurface !== 'workspace'"
      :max-unlocked-index="maxUnlockedIndex"
      :demo-mode="session.demoMode"
      :read-only-store="Boolean(studio.probe?.read_only_store)"
      :project-title="session.deckTitle || null"
      :theme="theme"
      @go-home="goHome"
      @select-step="enterStep"
      @open-speaker="(el) => openModal('speaker', el)"
      @open-settings="(el) => openModal('settings', el)"
      @toggle-theme="toggleTheme"
    />

    <main class="studio-main" role="main">
      <StartView
        v-if="activeSurface === 'start'"
        :projects="studio.projects"
        :read-only-store="Boolean(studio.probe?.read_only_store)"
        :last-error="studio.lastError"
        @open-intake="handleOpenIntake"
        @resume-project="handleResumeProject"
        @enter-voice-only="handleEnterVoiceOnly"
        @retry-diagnostics="studio.refreshDiagnostics()"
      />

      <AudioOnlyView v-else-if="activeSurface === 'audio_only'" />

      <LibraryView
        v-else-if="activeSurface === 'library'"
        :projects="studio.projects"
        @resume="handleResumeProject"
      />

      <IntakeView
        v-else-if="studio.activeStep === 'intake'"
        @open-speaker="(el) => openModal('speaker', el)"
        @open-scope-preview="(el) => openModal('scope', el)"
        @open-model-settings="(el) => openModal('settings', el)"
      />

      <LessonDesk
        v-else-if="studio.activeStep === 'script' || studio.activeStep === 'sample'"
        :mode="studio.activeStep"
        @open-speaker="(el) => openModal('speaker', el)"
      />

      <ProductionView v-else-if="studio.activeStep === 'produce'" />

      <ReviewView
        v-else
        @jump-to-script-unit="handleJumpToScriptUnit"
        @open-export="(el) => openModal('export', el)"
      />
    </main>

    <StatusFooter
      :class="{ 'footer-at-start': activeSurface === 'start' }"
      :status-text="footerConfig.statusText"
      :status-tone="footerConfig.statusTone"
      :back-label="footerConfig.backLabel"
      :primary-label="footerConfig.primaryLabel"
      :primary-disabled="footerConfig.primaryDisabled"
      :secondary-hint="footerConfig.secondaryHint"
      @back="handleFooterBack"
      @primary="handleFooterPrimary"
    />

    <SpeakerSheet
      v-if="activeModal === 'speaker'"
      :trigger-el="modalTriggerEl"
      @close="closeModal"
      @enter-voice-only="handleEnterVoiceOnly"
    />

    <ModelSettings
      v-if="activeModal === 'settings'"
      :trigger-el="modalTriggerEl"
      @close="closeModal"
    />

    <ScopePreview
      v-if="activeModal === 'scope'"
      :trigger-el="modalTriggerEl"
      @close="closeModal"
    />

    <ExportSheet
      v-if="activeModal === 'export'"
      :trigger-el="modalTriggerEl"
      @close="closeModal"
      @continue-edit-copy="enterStep('script')"
    />
  </div>
</template>

<style scoped>
.studio-app {
  display: flex;
  flex-direction: column;
  height: 100vh;
  min-height: 0;
  overflow: hidden;
  background: var(--surface-shell);
}

.studio-main {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
}
</style>
