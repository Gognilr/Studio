import { defineStore } from 'pinia';
import { computed, ref } from 'vue';
import {
  createDemoSlides,
  createDemoSpeakers,
  type DemoSlideMeta,
  type DemoSpeakerProfile,
} from '../fixtures/demoCourse';
import {
  authorizeOutboundScope,
  importDeckBytes,
  importSpeaker,
  isTauriRuntime,
  revokeSpeaker,
  snapshotDeck,
  storeModelKey,
} from '../ipc/client';

export type ScriptSourceProvider = 'local_notes' | 'deepseek' | 'openai_compatible';

export interface DuplicateConflict {
  fileName: string;
  sha256: string;
  existingProjectId: string;
  existingTitle: string;
}

export interface PageScopeOption {
  page: number;
  title: string;
  includeText: boolean;
  includeImage: boolean;
}

export interface SendAuditRecord {
  id: string;
  at: string;
  provider: string;
  pagesIncluded: number;
  imagesIncluded: number;
  scopeSha?: string;
  mode: 'demo_simulated' | 'real';
}

export const useImportSessionStore = defineStore('importSession', () => {
  // Deck & import state shared between StartView and IntakeView
  const demoMode = ref(false);
  const voiceOnlyMode = ref(false);
  const deckLoaded = ref(false);
  const parsing = ref(false);
  const parsedPages = ref(0);
  const deckFileName = ref('');
  const deckTitle = ref('');
  const deckSha256 = ref('');
  const deckSnapshotPath = ref('');
  const slides = ref<DemoSlideMeta[]>([]);
  const duplicateConflict = ref<DuplicateConflict | null>(null);

  // Course setup fields
  const audience = ref('一线班组长与新入职巡检员');
  const teachingStyle = ref<'practical' | 'concise' | 'interactive'>('practical');
  const scriptSource = ref<ScriptSourceProvider>('local_notes');
  const extraRequirements = ref('');
  const glossaryTerms = ref('MCP, MPa, PPE');
  const outputDir = ref('E:\\StudioOutput\\工业现场安全巡检');

  // Speaker state
  const speakers = ref<DemoSpeakerProfile[]>(createDemoSpeakers());
  const selectedSpeakerId = ref<string | null>(null);
  const speakerDeferred = ref(false);

  // Model settings (never exposes raw API key)
  const offlineMode = ref(false);
  const modelBaseUrl = ref('https://api.deepseek.com/v1');
  const modelName = ref('deepseek-chat');
  const hasApiKey = ref(false);
  const maskedKeyHint = ref('未配置');
  const budgetUsd = ref(1.5);
  const maxCalls = ref(20);
  const connectionTestStatus = ref<'idle' | 'ok' | 'missing_key'>('idle');

  // Scope authorization (reset whenever provider changes!)
  const pageScopes = ref<PageScopeOption[]>([]);
  const authorizedProvider = ref<ScriptSourceProvider | null>(null);
  const lastScopeSha = ref<string | null>(null);
  const sendRecords = ref<SendAuditRecord[]>([]);
  const lastBackendError = ref<string | null>(null);

  // Accessibility preference
  const reducedMotion = ref(false);

  const selectedSpeaker = computed(
    () => speakers.value.find((s) => s.id === selectedSpeakerId.value) ?? null
  );

  const canSynthesizeVoice = computed(
    () => Boolean(selectedSpeaker.value && selectedSpeaker.value.authorized)
  );

  const missingImagePages = computed(() => slides.value.filter((s) => s.missingImage));
  const missingNotePages = computed(() => slides.value.filter((s) => !s.sourceNotes.trim()));
  const chartPages = computed(() => slides.value.filter((s) => s.hasChart));
  const staticizedPages = computed(() => slides.value.filter((s) => s.hasStaticizedAnimation));

  const requiresCloudAuth = computed(() => {
    if (offlineMode.value || scriptSource.value === 'local_notes') return false;
    return authorizedProvider.value !== scriptSource.value;
  });

  function loadDemoDeck(options?: { duplicateOf?: { id: string; title: string } }) {
    const demoSlides = createDemoSlides();
    const sha = 'demo-sha256-9a7c31b2e4d801f6629b7e1c4a558f30';
    if (options?.duplicateOf) {
      duplicateConflict.value = {
        fileName: '工业现场安全巡检与应急处置.pptx',
        sha256: sha,
        existingProjectId: options.duplicateOf.id,
        existingTitle: options.duplicateOf.title,
      };
      return;
    }
    duplicateConflict.value = null;
    demoMode.value = true;
    voiceOnlyMode.value = false;
    deckLoaded.value = true;
    if (!speakers.value.some((sp) => sp.id.startsWith('spk-demo-'))) {
      speakers.value = [...createDemoSpeakers(), ...speakers.value];
    }
    audience.value = '一线班组长与新入职巡检员';
    glossaryTerms.value = 'MCP, MPa, PPE';
    outputDir.value = 'E:\\StudioOutput\\工业现场安全巡检';
    parsing.value = false;
    parsedPages.value = demoSlides.length;
    deckFileName.value = '工业现场安全巡检与应急处置.pptx';
    deckTitle.value = '工业现场安全巡检与应急处置（示例课程）';
    deckSha256.value = sha;
    slides.value = demoSlides;
    pageScopes.value = demoSlides.map((s) => ({
      page: s.page,
      title: s.title,
      includeText: true,
      includeImage: s.hasChart,
    }));
  }

  function startCustomDeckIntake(fileName: string, existingMatch?: { id: string; title: string }) {
    const simulatedSha = `sha256-${fileName.length}-${fileName.slice(0, 8)}`;
    if (existingMatch) {
      duplicateConflict.value = {
        fileName,
        sha256: simulatedSha,
        existingProjectId: existingMatch.id,
        existingTitle: existingMatch.title,
      };
      return;
    }
    duplicateConflict.value = null;
    demoMode.value = !isTauriRuntime();
    voiceOnlyMode.value = false;
    deckLoaded.value = true;
    deckFileName.value = fileName;
    deckTitle.value = fileName.replace(/\.(pptx?|pdf)$/i, '');
    deckSha256.value = simulatedSha;
    const demoSlides = createDemoSlides();
    slides.value = demoSlides;
    parsedPages.value = demoSlides.length;
    pageScopes.value = demoSlides.map((s) => ({
      page: s.page,
      title: s.title,
      includeText: true,
      includeImage: s.hasChart,
    }));
  }

  function arrayBufferToBase64(buffer: ArrayBuffer): string {
    const bytes = new Uint8Array(buffer);
    const chunkSize = 0x8000;
    let binary = '';
    for (let i = 0; i < bytes.length; i += chunkSize) {
      const sub = bytes.subarray(i, i + chunkSize);
      binary += String.fromCharCode(...sub);
    }
    return btoa(binary);
  }

  async function importDeckFile(
    file: File,
    existingMatch?: { id: string; title: string }
  ): Promise<boolean> {
    parsing.value = true;
    lastBackendError.value = null;
    duplicateConflict.value = null;
    try {
      const buf = await file.arrayBuffer();
      const base64 = arrayBufferToBase64(buf);
      const slug = `deck-${Date.now()}`;
      const res = await importDeckBytes(file.name, base64, slug);
      parsing.value = false;
      if (!res.ok) {
        lastBackendError.value = res.error.message;
        return false;
      }
      if (existingMatch) {
        duplicateConflict.value = {
          fileName: file.name,
          sha256: res.data.snapshot.sha256,
          existingProjectId: existingMatch.id,
          existingTitle: existingMatch.title,
        };
        return false;
      }
      demoMode.value = false;
      voiceOnlyMode.value = false;
      deckLoaded.value = true;
      deckFileName.value = res.data.snapshot.original_name;
      deckTitle.value = res.data.snapshot.original_name.replace(/\.(pptx?|pdf)$/i, '');
      deckSha256.value = res.data.snapshot.sha256;
      deckSnapshotPath.value = res.data.snapshot.snapshot_path;
      audience.value = '';
      glossaryTerms.value = '';
      outputDir.value = `E:\\StudioOutput\\${deckTitle.value}`;
      // Clear demo speakers so real imported courses never show fake demo voices
      speakers.value = speakers.value.filter((sp) => !sp.id.startsWith('spk-demo-'));
      if (selectedSpeakerId.value?.startsWith('spk-demo-')) {
        selectedSpeakerId.value = null;
      }
      slides.value = res.data.slides.map((sl) => ({
        page: sl.page,
        title: sl.title,
        sourceNotes: sl.source_notes,
        bodyText: sl.body_text,
        hasChart: sl.has_chart,
        hasStaticizedAnimation: sl.has_staticized_animation,
        missingImage: sl.missing_image,
        sampleGenerated: false,
        imageDataUrl: sl.image_data_url ?? undefined,
      }));
      parsedPages.value = slides.value.length;
      pageScopes.value = slides.value.map((sl) => ({
        page: sl.page,
        title: sl.title,
        includeText: true,
        includeImage: sl.hasChart,
      }));
      return true;
    } catch (err) {
      parsing.value = false;
      lastBackendError.value = err instanceof Error ? err.message : '读取课件文件失败';
      return false;
    }
  }

  async function importDeckFromPath(sourcePath: string, projectSlug = 'course'): Promise<boolean> {
    parsing.value = true;
    lastBackendError.value = null;
    const res = await snapshotDeck(sourcePath, projectSlug);
    parsing.value = false;
    if (!res.ok) {
      lastBackendError.value = res.error.message;
      return false;
    }
    startCustomDeckIntake(res.data.original_name);
    deckSha256.value = res.data.sha256;
    deckSnapshotPath.value = res.data.snapshot_path;
    return true;
  }

  function resolveDuplicateAsCopy() {
    if (!duplicateConflict.value) return;
    const name = duplicateConflict.value.fileName;
    duplicateConflict.value = null;
    startCustomDeckIntake(`${name.replace(/\.pptx$/i, '')}-副本.pptx`);
  }

  function dismissDuplicate() {
    duplicateConflict.value = null;
  }

  function supplementPageImage(page: number) {
    const slide = slides.value.find((s) => s.page === page);
    if (slide) {
      slide.missingImage = false;
    }
  }

  /**
   * Switching model provider immediately clears prior send-scope authorization (ZK-06).
   */
  function setScriptSource(provider: ScriptSourceProvider) {
    if (scriptSource.value !== provider) {
      scriptSource.value = provider;
      authorizedProvider.value = null;
      lastScopeSha.value = null;
      if (provider === 'deepseek') {
        modelBaseUrl.value = 'https://api.deepseek.com/v1';
        modelName.value = 'deepseek-chat';
      } else if (provider === 'openai_compatible') {
        modelBaseUrl.value = 'https://api.openai.com/v1';
        modelName.value = 'gpt-4o-mini';
      }
    }
  }

  function setOfflineMode(val: boolean) {
    offlineMode.value = val;
    if (val) {
      scriptSource.value = 'local_notes';
      authorizedProvider.value = null;
      lastScopeSha.value = null;
    }
  }

  function replaceApiKey(newKey: string) {
    const trimmed = newKey.trim();
    if (!trimmed) return;
    hasApiKey.value = true;
    // Never retain or expose the raw key in store state
    maskedKeyHint.value = `已保存（尾号 ${trimmed.slice(-4)}）`;
    connectionTestStatus.value = 'idle';
    lastBackendError.value = null;

    if (isTauriRuntime()) {
      void storeModelKey(scriptSource.value, modelBaseUrl.value, trimmed).then((res) => {
        if (res.ok) {
          maskedKeyHint.value = `已保存（${res.data.masked_hint} · ${res.data.bound_host}）`;
        } else {
          hasApiKey.value = false;
          maskedKeyHint.value = '配置失败';
          lastBackendError.value = res.error.message;
        }
      });
    }
  }

  function testModelConnection() {
    if (!hasApiKey.value) {
      connectionTestStatus.value = 'missing_key';
      return false;
    }
    connectionTestStatus.value = 'ok';
    return true;
  }

  function authorizeCurrentScope() {
    authorizedProvider.value = scriptSource.value;
    const includedPages = pageScopes.value.filter((p) => p.includeText || p.includeImage).length;
    const includedImages = pageScopes.value.filter((p) => p.includeImage).length;
    const recordId = `rec-${Date.now()}`;
    sendRecords.value.unshift({
      id: recordId,
      at: new Date().toISOString().slice(11, 19),
      provider: scriptSource.value,
      pagesIncluded: includedPages,
      imagesIncluded: includedImages,
      mode: isTauriRuntime() ? 'real' : 'demo_simulated',
    });

    if (isTauriRuntime()) {
      const terms = glossaryTerms.value
        .split(/[,，\n]+/)
        .map((t) => t.trim())
        .filter(Boolean);
      void authorizeOutboundScope({
        provider: scriptSource.value,
        model: modelName.value,
        task: 'course_draft',
        pages: pageScopes.value.map((p) => ({
          page: p.page,
          include_text: p.includeText,
          include_image: p.includeImage,
        })),
        glossary_terms: terms,
        max_calls: maxCalls.value,
        max_retries: 2,
        budget_usd_cents: Math.round(budgetUsd.value * 100),
      }).then((res) => {
        if (res.ok) {
          lastScopeSha.value = res.data.scope_sha;
          const target = sendRecords.value.find((r) => r.id === recordId);
          if (target) target.scopeSha = res.data.scope_sha;
        } else {
          authorizedProvider.value = null;
          lastBackendError.value = res.error.message;
        }
      });
    }
  }

  function addSpeaker(profile: Omit<DemoSpeakerProfile, 'id'>) {
    const id = `spk-${Date.now()}`;
    speakers.value.push({ id, ...profile });
    selectedSpeakerId.value = id;
    speakerDeferred.value = false;
  }

  async function syncSpeakerImportToBackend(
    profile: Omit<DemoSpeakerProfile, 'id'>,
    operatorName: string,
    referenceAudioBytes: number[]
  ): Promise<boolean> {
    const id = `spk-${Date.now()}`;
    const res = await importSpeaker({
      input: {
        id,
        display_name: profile.name,
        external_authorized_flag: profile.authorized,
        reference_text: profile.referenceText,
        reference_duration_ms: profile.sampleDurationMs || 8500,
        reference_audio_bytes: referenceAudioBytes,
      },
      operator_confirmed: profile.authorized,
      operator_name: operatorName,
    });
    if (!res.ok) {
      lastBackendError.value = res.error.message;
      return false;
    }
    speakers.value.push({
      id: res.data.id,
      ...profile,
      authorized: !res.data.revoked,
    });
    selectedSpeakerId.value = res.data.id;
    speakerDeferred.value = false;
    lastBackendError.value = null;
    return true;
  }

  async function revokeSpeakerInBackend(speakerId: string): Promise<boolean> {
    const res = await revokeSpeaker(speakerId);
    if (!res.ok) {
      lastBackendError.value = res.error?.message ?? '撤销讲师授权失败';
      return false;
    }
    const target = speakers.value.find((s) => s.id === speakerId);
    if (target) {
      target.authorized = false;
    }
    if (selectedSpeakerId.value === speakerId) {
      selectedSpeakerId.value = null;
    }
    lastBackendError.value = null;
    return true;
  }

  function deferSpeaker() {
    selectedSpeakerId.value = null;
    speakerDeferred.value = true;
  }

  function enterVoiceOnlyMode() {
    voiceOnlyMode.value = true;
    demoMode.value = true;
    deckLoaded.value = true;
    deckTitle.value = '纯配音工作台（无 PPT 演示）';
    slides.value = [];
  }

  return {
    demoMode,
    voiceOnlyMode,
    deckLoaded,
    parsing,
    parsedPages,
    deckFileName,
    deckTitle,
    deckSha256,
    deckSnapshotPath,
    slides,
    duplicateConflict,
    audience,
    teachingStyle,
    scriptSource,
    extraRequirements,
    glossaryTerms,
    outputDir,
    speakers,
    selectedSpeakerId,
    speakerDeferred,
    selectedSpeaker,
    canSynthesizeVoice,
    offlineMode,
    modelBaseUrl,
    modelName,
    hasApiKey,
    maskedKeyHint,
    budgetUsd,
    maxCalls,
    connectionTestStatus,
    pageScopes,
    authorizedProvider,
    lastScopeSha,
    requiresCloudAuth,
    sendRecords,
    lastBackendError,
    reducedMotion,
    missingImagePages,
    missingNotePages,
    chartPages,
    staticizedPages,
    loadDemoDeck,
    startCustomDeckIntake,
    importDeckFile,
    importDeckFromPath,
    resolveDuplicateAsCopy,
    dismissDuplicate,
    supplementPageImage,
    setScriptSource,
    setOfflineMode,
    replaceApiKey,
    testModelConnection,
    authorizeCurrentScope,
    addSpeaker,
    syncSpeakerImportToBackend,
    revokeSpeakerInBackend,
    deferSpeaker,
    enterVoiceOnlyMode,
  };
});
