<script setup lang="ts">
import { displayStage } from './productionDisplay';
import { nextTick, computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import {canLocate,type ReviewAnchor} from './ipc/reviewAnchor';
import type { CourseStage, ProjectSummary } from './ipc/types';
import { resumeProjectMedia, type OpenProjectResult } from './ipc/client';
import { useVoiceDraftStore } from './stores/voiceDraft';
import { useStudioStore } from './stores/studio';
import { useImportSessionStore } from './stores/session';
import { useEditorStore } from './stores/editor';
import { useNativeSampleStore } from './stores/sample';
import { usePreviewAudioStore } from './stores/previewAudio';
import { useProductionStore } from './stores/production';

import StepHeader from './components/shell/StepHeader.vue';
import StatusFooter from './components/shell/StatusFooter.vue';
import ProjectVersionActions from './components/shell/ProjectVersionActions.vue';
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
const nativeSample = useNativeSampleStore();
const previewAudio = usePreviewAudioStore();
const voiceDraft = useVoiceDraftStore();

const activeSurface = ref<'start' | 'workspace' | 'audio_only' | 'library'>('start');
if (typeof document !== 'undefined') document.documentElement.dataset.theme = 'light';
const projectOrigin = ref<'start' | 'library'>('start');
const startView = ref<InstanceType<typeof StartView> | null>(null);

const stepEvidence = computed<Record<string,string>>(() => ({
  intake: session.sourceMissing ? '缺原件' : session.deckLoaded ? '已导入' : '待导入',
  script: editor.hasUnsavedChanges ? '未保存' : editor.unreviewedCount ? '待核' : editor.units.length ? '已核对' : '待编排',
  sample: nativeSample.playable ? '可播放' : nativeSample.status === 'skipped' ? '已跳过' : '待试听',
  produce: prod.isActiveJob ? '制作中' : prod.canReview ? (prod.isDemo ? '演示结果' : '有候选') : '待制作',
  review: prod.canExportNative ? '主审已确认' : '待复核'
}));
const maxUnlockedIndex = ref(1);

const activeModal = ref<'speaker' | 'settings' | 'scope' | 'export' | null>(null);
const speakerPurpose = ref<'production' | 'delivery'>();
const modalTriggerEl = ref<HTMLElement | null>(null);

function openModal(kind: 'speaker' | 'settings' | 'scope' | 'export', trigger: HTMLElement | null, purpose?: 'production'|'delivery') {
  speakerPurpose.value = purpose ?? (activeSurface.value === 'audio_only' ? 'delivery' : undefined);
  if (kind === 'export' && !prod.canPreviewDemo && !prod.canExportNative) return;
  const focused = document.activeElement;
  modalTriggerEl.value = trigger ?? (
    focused instanceof HTMLElement && focused !== document.body
      ? focused : null
  );
  activeModal.value = kind;
}

watch(() => prod.canPreviewDemo || prod.canExportNative, allowed => { if (!allowed && activeModal.value === 'export') activeModal.value = null; });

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

const leaving = ref(false);
const versionActionBusy = ref(false);
const opening = computed(() => session.parsing || studio.opening || studio.updatingArchive || leaving.value || versionActionBusy.value);

function resetProgress() {
  nativeSample.reset();
  maxUnlockedIndex.value = 1;
  studio.activeStep = 'intake';
  studio.jobStreams = {};
  prod.resetForProject(session.demoMode);
  activeModal.value = null;
  modalTriggerEl.value = null;
}

async function canLeaveProject(allowDiscard = true) {
  if (opening.value || nativeSample.busy || voiceDraft.working) return false;
  if (prod.isActiveJob) {
    prod.showCloseGuard = true;
    return false;
  }
  if (activeSurface.value === 'audio_only') {
    leaving.value = true;
    try {
      return await voiceDraft.flush() && !voiceDraft.dirty;
    } finally {
      leaving.value = false;
    }
  }
  if (!editor.hasUnsavedChanges) return true;
  leaving.value = true;
  try {
    if (await editor.saveCurrentDraft() && !editor.hasUnsavedChanges) return true;
    return allowDiscard && window.confirm('当前课程仍有未保存的修改。放弃这些修改并离开吗？取消可返回继续编辑或复制讲稿。');
  } finally {
    leaving.value = false;
  }
}

async function goHome() {
  if (!await canLeaveProject()) return;
  activeSurface.value = activeSurface.value === 'workspace' ? projectOrigin.value : 'start';
  editor.clearProject();
  session.resetProject();
  projectOrigin.value = 'start';
  resetProgress();
  studio.openError = '';
  await studio.refreshProjects();
}

function enterStep(step: CourseStage) {
  if (versionActionBusy.value) return;
  const idx = stepToIndex(step);
  if (prod.isActiveJob && step !== 'produce') { prod.showCloseGuard = true; return; }
  if (nativeSample.busy && step === 'produce') return;
  if (idx === 5 && !prod.canReview) return;
  if (idx > 2 && (editor.readOnly || session.sourceMissing || editor.unreviewedCount > 0 || (!session.demoMode && editor.annotationTriggerProblems.length > 0))) return;
  if (idx > maxUnlockedIndex.value) maxUnlockedIndex.value = idx;
  if (step === 'produce' && studio.activeStep === 'sample' && !nativeSample.playable) nativeSample.skip();
  studio.activeStep = step;
  activeSurface.value = 'workspace';
}

function handleOpenIntake() {
  if (prod.isActiveJob) { prod.showCloseGuard=true; return; }
  if (studio.opening || !session.deckLoaded) return;
  resetProgress();
  studio.openError = '';
  if (session.demoMode) editor.loadDefaultDemo();
  else editor.loadFromSlides(session.slides);
  enterStep('intake');
  if (!session.demoMode && !editor.readOnly) void editor.saveCurrentDraft();
}

async function handleResumeProject(project: ProjectSummary) {
  if (prod.isActiveJob) { prod.showCloseGuard=true; return; }
  if (opening.value) return;
  const loaded = await studio.loadProject(project.id);
  if (!loaded) return;
  projectOrigin.value = activeSurface.value === 'library' ? 'library' : 'start';
  session.restoreProject(loaded.data);
  resetProgress();
  editor.restoreProject(loaded.data, loaded.seq);
  // Old list labels do not establish a playable sample or finished candidate.
  const initial = loaded.data.workspace?.last_step === 'intake' && !session.sourceMissing ? 'intake' : 'script';
  enterStep(initial);
  // An older draft's interrupted launch must remain recoverable even when the
  // newly opened editor is read-only or its teaching material is no longer ready.
  if(prod.restoreStartIntent(project.id)){
    maxUnlockedIndex.value=Math.max(maxUnlockedIndex.value,4);
    activeSurface.value='workspace';studio.activeStep='produce';
    await prod.refreshNativeJob();return;
  }
  if (session.sourceMissing || editor.readOnly || editor.unreviewedCount > 0) return;
  const lock = { project_id: editor.projectId, base_revision: editor.activeRevision, draft_seq: editor.draftSeq };
  const current = () => editor.projectId === lock.project_id && editor.activeRevision === lock.base_revision &&
    editor.draftSeq === lock.draft_seq && !editor.hasUnsavedChanges && !session.sourceMissing && !editor.readOnly &&
    activeSurface.value === 'workspace';
  if (!current()) return;
  try {
    const restored = await resumeProjectMedia(lock);
    if (!current() || studio.activeStep !== initial || !restored.ok ||
        restored.revision !== lock.base_revision || restored.draft_seq !== lock.draft_seq) return;
    if (restored.data.sample) nativeSample.restore(lock, restored.data.sample);
    if (restored.data.production && await prod.restoreBackendJob(lock, restored.data.production) && current()) {
      if (studio.activeStep !== initial) return;
      enterStep('produce');
      if (prod.canReview) enterStep('review');
    } else if (current() && studio.activeStep === initial && nativeSample.playable) enterStep('sample');
  } catch {
    // Native verification unavailable: leave the saved project at its safe
    // editable stage, without asserting any previous media or sign-off.
  }
}

function applyVersionReceipt(data: OpenProjectResult, seq: number) {
  // A proven successor with the same source can keep the editing cursor, never the
  // QC receipt, old-authority scope, or the right to return to the reviewed candidate.
  const predecessor=finding.value && matchesFinding(finding.value) && data.project.id===finding.value.project &&
    data.project.active_rev===finding.value.revision+1 && data.draft.source_sha256===session.deckSha256
    ? {...finding.value}:null;
  versionActionBusy.value = false;
  session.restoreProject(data);
  resetProgress();
  editor.restoreProject(data, seq);
  if(predecessor && editor.units.some(u=>u.id===predecessor.unit&&u.page===predecessor.page))editor.selectUnit(predecessor.unit);
  studio.rememberProject(data.project);
  // No historical media, reviewed flags or speaker state is carried here.
  enterStep('script');
}

async function handleEnterVoiceOnly() {
  if (activeSurface.value === 'audio_only' || !await canLeaveProject(false)) return;
  activeSurface.value = 'audio_only';
  editor.clearProject();
  session.enterVoiceOnlyMode();
  resetProgress();
}

function handleOpenLibrary() {
  if (prod.isActiveJob) { prod.showCloseGuard=true; return; }
  if (opening.value) return;
  studio.openError = '';
  studio.archiveNotice = '';
  session.dismissDuplicate();
  activeSurface.value = 'library';
}

watch(() => [session.audience, session.teachingStyle], () => {
  if (activeSurface.value === 'workspace' && !session.demoMode) editor.markDirty();
}, { flush: 'sync' });

watch(() => editor.contentVersion, () => {
  if (activeSurface.value !== 'workspace') return;
  if (prod.isActiveJob) return; // Keep the original production console and its recovery controls.
  const correctingVoice = studio.activeStep === 'produce' && activeModal.value === 'speaker' &&
    !prod.unresolvedJob && !editor.unreviewedCount && !editor.readOnly && !session.sourceMissing;
  prod.resetForProject(session.demoMode);
  studio.jobStreams = {};
  if (correctingVoice) return; // Drop old candidate; keep the authorized operator at preflight.
  const stayInSample = studio.activeStep === 'sample' && editor.unreviewedCount === 0 && !editor.readOnly && !session.sourceMissing;
  maxUnlockedIndex.value = Math.min(maxUnlockedIndex.value, stayInSample ? 3 : 2);
  if (stepToIndex(studio.activeStep) > 2 && !stayInSample) enterStep('script');
}, { flush: 'sync' });

const workspaceWarning = computed(() => {
  if (activeSurface.value !== 'workspace') return '';
  if (editor.lastBackendSyncError) return editor.lastBackendSyncError;
  const warnings = [];
  if (editor.readOnly) warnings.push('只读：项目库版本较高或当前版本已冻结');
  if (session.sourceMissing) warnings.push('原课件快照缺失或校验失败，仅显示已恢复的讲稿');
  if (session.workspaceMissing) warnings.push('编排尚未确认，请保存并重新核对语段');
  return warnings.join('；');
});

const finding=ref<ReviewAnchor|null>(null);
function matchesFinding(a:ReviewAnchor){return !editor.hasUnsavedChanges&&prod.canReview&&canLocate(a,{project:editor.projectId,revision:editor.activeRevision,seq:editor.draftSeq,
  job:prod.activeJobId??'',receipt:prod.nativeReceipt?.qc_receipt_id??''},editor.units,prod.nativeReceipt?.scene_ids??[]);}
function locateFinding(a:ReviewAnchor){if(!matchesFinding(a))return;finding.value=a;editor.selectUnit(a.unit);enterStep('script');}
function returnToFinding(){if(finding.value&&matchesFinding(finding.value))enterStep('review');}
watch(()=>editor.projectId,()=>{finding.value=null;});
function handleJumpToScriptUnit(unitId: string) {
  editor.selectUnit(unitId);
  enterStep('script');
}

const footerConfig = computed(() => {
  if (activeSurface.value === 'start') {
    const probe = studio.probe;
    const capabilities = probe?.capabilities ?? [];
    const unavailable = capabilities.filter(({ status }) => status === 'missing' || status === 'degraded');
    const unchecked = capabilities.length === 0 || capabilities.some(({ status }) => status !== 'ok');
    const projectCount = `项目数 ${studio.projects.length}`;
    const statusText = !probe
      ? '正在检查环境，可选择 PPTX 开始新课程'
      : probe.read_only_store
        ? `本机库以只读方式打开 · ${projectCount}`
        : studio.runtimeMode === 'browser_preview'
          ? `浏览器预览 · 未验证本机功能 · ${projectCount}`
          : unavailable.length
            ? `${unavailable.length} 项环境能力不可用 · ${projectCount}`
            : unchecked
              ? `部分环境能力未验证 · ${projectCount}`
              : `环境检查通过 · ${projectCount}`;
    const statusTone = !probe || studio.runtimeMode === 'browser_preview'
      ? ('normal' as const)
      : probe.read_only_store || unavailable.length
        ? ('warn' as const)
        : unchecked
          ? ('normal' as const)
          : ('ok' as const);
    return {
      statusText,
      statusTone,
      backLabel: '项目库与旧课迁移',
      primaryLabel: '载入示例课件',
      primaryDisabled: false,
      secondaryHint: null,
    };
  }

  if (activeSurface.value === 'audio_only') {
    return {
      statusText: session.canDeliverVoice
        ? '独立配音模式：已授权讲师声音，生成后逐段核听再导出'
        : '独立配音需单独选用允许本机导出的声音，可先编稿',
      statusTone: session.canDeliverVoice ? ('ok' as const) : ('warn' as const),
      backLabel: '返回起点',
      primaryLabel: session.canDeliverVoice ? '打开声音中心' : '选择独立配音讲师',
      primaryDisabled: false,
      secondaryHint: null,
    };
  }

  if (activeSurface.value === 'library') {
    return {
      statusText: `${studio.projects.length} 个活动项目 · ${studio.libraryRows.length - studio.projects.length} 个已归档`,
      statusTone: 'normal' as const,
      backLabel: '返回起点',
      primaryLabel: '选择课件',
      primaryDisabled: opening.value,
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
      const invalidMark = !session.demoMode ? editor.annotationTriggerProblems[0] : undefined;
      return {
        statusText: invalidMark
          ? `第 ${invalidMark.page} 页有无效标注触发词：${invalidMark.reason}，请编辑或留空设为段首`
          : remaining > 0
            ? `还有 ${remaining} 句未核对，请逐句核对后再进入样片`
            : '全部讲稿已逐句核对完成',
        statusTone: remaining > 0 || invalidMark ? ('warn' as const) : ('ok' as const),
        backLabel: '上一步：导入设置',
        primaryLabel: invalidMark ? '查看无效标注' : remaining > 0 ? '查看下一处' : '核对并生成样片',
        primaryDisabled: editor.readOnly || (!remaining && session.sourceMissing),
        secondaryHint: !session.canSynthesizeVoice ? '生成样片和制作全课前需先授权讲师' : null,
      };
    }
    case 'sample': {
      const generated = previewAudio.generatedPages.length;
      const played = previewAudio.auditionedPages.length;
      const incomplete = Boolean(previewAudio.batchResult?.failed.length || previewAudio.batchResult?.pending.length);
      const parts: string[] = [];
      if (generated) parts.push(`试听语音已生成 ${generated} 页，已播放完整 ${played} 页`);
      if (nativeSample.playable) parts.push('本机代表片可播放');
      const statusText = !session.canProduceVoice && session.canSynthesizeVoice ? session.productionPermissionHint : !session.canSynthesizeVoice
        ? (nativeSample.playable ? '已核验旧代表片可播放；制作新媒体需重新授权讲师' : '未选择已授权讲师，不能制作全课')
        : parts.length
          ? `${parts.join(' · ')}${incomplete ? ' · 抽查未全部完成' : ''}；可继续核对或进入制作`
          : '可先抽查试听或制作代表片，也可直接进入全课制作';
      return {
        statusText,
        statusTone: session.canProduceVoice && !incomplete ? ('ok' as const) : ('warn' as const),
        backLabel: '上一步：编排讲稿',
        primaryLabel: session.canProduceVoice ? '进入全课制作' : session.canSynthesizeVoice ? '查看制作授权要求' : '先授权讲师声音',
        primaryDisabled: nativeSample.busy,
        secondaryHint: null,
      };
    }
    case 'produce':
      return {
        statusText: !prod.isDemo ? displayStage(prod.currentStage)
          : prod.canReview ? '模拟制作已完成，可演示检查交付' : `演示：${prod.currentStage}`,
        statusTone: !prod.isDemo || prod.state === 'interrupted' ? ('warn' as const) : ('normal' as const),
        backLabel: '上一步：预览样片',
        primaryLabel: '进入检查交付',
        primaryDisabled: !prod.canReview,
        secondaryHint: prod.isDemo && !prod.canReview ? '请先完成制作演示' : null,
      };
    case 'review':
    default:
      return {
        statusText: !prod.isDemo ? (prod.canExportNative ? '当前候选主审已确认' : '等待真实成片的人工复核')
          : !prod.canReview ? '暂无当前版本可核验的成片'
          : prod.canPreviewDemo ? '演示复核完成，可预览模拟清单'
          : !prod.demoRechecked ? '演示：待重新制作与复检'
          : `演示：还有 ${prod.unresolvedBlockingCount} 个阻塞项，${prod.scenes.length - prod.reviewedSceneCount} 个场景待复看`,
        statusTone: (prod.canPreviewDemo || prod.canExportNative) ? ('ok' as const) : ('warn' as const),
        backLabel: '上一步：制作全课',
        primaryLabel: prod.isDemo ? '预览模拟清单' : '导出交付清单',
        primaryDisabled: !prod.canPreviewDemo && !prod.canExportNative,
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
  if (opening.value) return;
  if (activeSurface.value === 'start' || activeSurface.value === 'library') {
    activeSurface.value = 'start';
    void nextTick(() => startView.value?.triggerFileSelect());
    return;
  }
  if (activeSurface.value === 'audio_only') {
    openModal('speaker', null, 'delivery');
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
      if (!session.demoMode && editor.annotationTriggerProblems.length) {
        const mark = editor.annotationTriggerProblems[0]!;
        editor.selectUnit(mark.unitId);
        editor.selectedAnnotationId = mark.id;
      } else if (editor.unreviewedCount > 0) {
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
      if (prod.canReview) {
        enterStep('review');
      }
      break;
    case 'review':
      if (prod.canPreviewDemo || prod.canExportNative) {
        openModal('export', null);
      }
      break;
  }
}

function beforeUnload(event: BeforeUnloadEvent) {
  if (!editor.hasUnsavedChanges && !voiceDraft.dirty && !prod.isActiveJob && !nativeSample.busy) return;
  event.preventDefault();
  event.returnValue = true;
}

let removeNativeClose: (()=>void)|undefined;
let closeBusy=false, disposed=false;
onBeforeUnmount(() => { disposed=true; removeNativeClose?.(); window.removeEventListener('beforeunload', beforeUnload); });
onMounted(async () => {
  window.addEventListener('beforeunload', beforeUnload);
  const initial=Promise.all([studio.refreshDiagnostics(), studio.refreshProjects(), session.refreshSpeakers()]);
  if ('__TAURI_INTERNALS__' in window) {
    try {
      const {getCurrentWindow}=await import('@tauri-apps/api/window');
      const off=await getCurrentWindow().onCloseRequested(async event=>{
        if (disposed) return;
        if(closeBusy || voiceDraft.working || nativeSample.busy || opening.value){ event.preventDefault(); return; }
        if(prod.isActiveJob){event.preventDefault();prod.showCloseGuard=true;return;}
        if(activeSurface.value==='audio_only'){
          if(!voiceDraft.dirty)return;
          closeBusy=true;
          try{if(!await voiceDraft.flush() || voiceDraft.dirty)event.preventDefault();}
          catch{event.preventDefault();}
          finally{closeBusy=false;}
          return;
        }
        if(!editor.hasUnsavedChanges)return;
        closeBusy=true;
        try {if(!await editor.saveCurrentDraft() || editor.hasUnsavedChanges)event.preventDefault();}
        catch {event.preventDefault();}
        finally {closeBusy=false;}
      });
      if(disposed)off();else removeNativeClose=off;
    } catch { /* beforeunload fallback remains active */ }
  }
  await initial;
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
      :evidence="stepEvidence"
      @go-home="goHome"
      @select-step="enterStep"
      @open-speaker="(el) => openModal('speaker', el)"
      @open-settings="(el) => openModal('settings', el)"
    />

    <ProjectVersionActions v-if="activeSurface === 'workspace' && ['intake','script'].includes(studio.activeStep) && !session.demoMode"
      :store-read-only="Boolean(studio.probe?.read_only_store)" @busy="versionActionBusy = $event" @restore="applyVersionReceipt" />

    <main class="studio-main" role="main">
      <div v-if="previewAudio.waitingFor" role="status">正在等前一项试听结束，再开始{{ previewAudio.waitingFor }}。
        <button type="button" @click="previewAudio.cancelWaiting()">取消排队</button>
        <button type="button" @click="previewAudio.stopAfterCurrent()">本句结束后停止试听</button>
      </div>
      <p v-if="studio.listError && (activeSurface === 'start' || activeSurface === 'library')" role="alert">项目库未能读取：{{ studio.listError }} <button class="btn-secondary" @click="studio.refreshProjects()">重试</button></p>
      <StartView ref="startView"
        v-if="activeSurface === 'start'"
        :projects="studio.projects"
        :read-only-store="Boolean(studio.probe?.read_only_store)"
        :last-error="studio.lastError"
        :opening="opening"
        :open-error="studio.openError"
        @open-intake="handleOpenIntake"
        @resume-project="handleResumeProject"
        @enter-voice-only="handleEnterVoiceOnly"
        @retry-diagnostics="studio.refreshDiagnostics()"
      />

      <AudioOnlyView v-else-if="activeSurface === 'audio_only'" />

      <LibraryView
        v-else-if="activeSurface === 'library'"
        :projects="studio.libraryRows"
        :read-only="Boolean(studio.probe?.read_only_store)"
        :archive-notice="studio.archiveNotice"
        @change-archive="studio.changeArchive"
        :opening="opening"
        :open-error="studio.openError"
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
        @edit-script="enterStep('script')"
      />

      <ProductionView
        v-else-if="studio.activeStep === 'produce'"
        @jump-to-script-unit="handleJumpToScriptUnit"
        @open-speaker="(el) => openModal('speaker', el, 'production')"
      />

      <ReviewView
        :return-to="finding" @locate-finding="locateFinding"
        v-else
        @jump-to-script-unit="handleJumpToScriptUnit"
        @open-export="(el) => openModal('export', el)"
      />
    </main>

    <aside v-if="finding && studio.activeStep==='script' && activeSurface==='workspace'" aria-label="复核问题原句">
      第 {{finding.page}} 页 · {{finding.label}} · 原成片 {{(finding.time/1000).toFixed(2)}} 秒
      <button v-if="matchesFinding(finding)" class="btn-secondary" @click="returnToFinding">未改稿，返回此处复核</button>
      <span v-else role="status">已改稿；旧问题位置仅供参考，请重新核验制作。</span>
    </aside>
    <StatusFooter
      :class="{ 'footer-at-start': activeSurface === 'start' }"
      :status-text="workspaceWarning || (opening ? '正在读取或保存项目…' : footerConfig.statusText)"
      :status-tone="workspaceWarning ? 'warn' : footerConfig.statusTone"
      :back-label="footerConfig.backLabel"
      :primary-label="footerConfig.primaryLabel"
      :primary-disabled="opening || footerConfig.primaryDisabled"
      :secondary-hint="footerConfig.secondaryHint"
      @back="handleFooterBack"
      @primary="handleFooterPrimary"
    />

    <SpeakerSheet
      v-if="activeModal === 'speaker'"
      :trigger-el="modalTriggerEl"
      :purpose="speakerPurpose"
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
      v-if="activeModal === 'export' && (prod.canPreviewDemo || prod.canExportNative)"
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
