import { local as modelIpc } from '../ipc/modelDispatch';
import { defineStore } from 'pinia';
import { computed, ref, watch } from 'vue';
import { buildScope, scopeProblem, scopeSha, serviceHost, type ScopeDraft } from '../ipc/scope';
import {
  createDemoSlides,
  type DemoSlideMeta,
  type DemoSpeakerProfile,
} from '../fixtures/demoCourse';
import {
  authorizeOutboundScope,
  importDeckBytes,
  listProjects,
  importSpeaker,
  isTauriRuntime,
  listSpeakers, playbackPermission,
  revokeSpeaker,
  snapshotDeck,
  stageDeckImage, originalDeckImage, readPagePack, savePagePack, type RecoveredPage,
  storeModelKey,
  type LocalVoiceGrant,
  type OpenProjectResult,
  type ParsedDeckResult,
} from '../ipc/client';

import type { ProjectSummary } from '../ipc/types';

export type ScriptSourceProvider = 'local_notes' | 'deepseek' | 'qwen' | 'openai_compatible';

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
  const sourceSlug = ref<string | null>(null);
  const slideIds = new Map<number, number>();
  const slideImages = ref<Record<number, string>>({});
  const stagingPage = ref<number | null>(null);
  const imageNotice = ref('');
  const sourceMissing = ref(false);
  const workspaceMissing = ref(false);
  const readOnly = ref(false);
  let generation = 0;
  let pendingImport: { file: File; sha256: string } | null = null;
  const duplicateProject = ref<ProjectSummary | null>(null);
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
  // These are in-memory desktop attestations, not fixtures or project data.
  const speakers = ref<Array<DemoSpeakerProfile & { speakerRev: number; grant?: LocalVoiceGrant }>>([]);
  const selectedSpeakerId = ref<string | null>(null);
  const speakerDeferred = ref(false);
  let speakerListEpoch = 0;
  let savedBinding: {id:string; rev:number} | null = null;
  const historicPlayback = ref<{id:string;rev:number}|null>(null);
  const withdrawnPlayback = ref(new Set<string>());
  const playbackKey=(id:string,rev:number)=>JSON.stringify(['sample_playback',id,rev]);
  const blocksSamplePlayback=(id:string,rev:number)=>withdrawnPlayback.value.has(playbackKey(id,rev));
  const pendingHistoricRetries = new Set<string>();
  const failedHistoricWithdrawal=ref<{id:string;rev:number}|null>(null);
  let permissionEpoch=0;
  function invalidatePermission() {permissionEpoch++;historicPlayback.value=null;}
  async function inspectHistoricPlayback() {
    invalidatePermission();
    const binding=savedBinding, ticket=permissionEpoch, project=generation;
    failedHistoricWithdrawal.value=binding && pendingHistoricRetries.has(playbackKey(binding.id,binding.rev)) ? binding : null;
    if(!binding || selectedSpeakerId.value || !isTauriRuntime()) return;
    const result=await playbackPermission(binding.id,binding.rev);
    if(ticket===permissionEpoch && generation===project && savedBinding===binding && !selectedSpeakerId.value && result.ok && result.data===true && !blocksSamplePlayback(binding.id,binding.rev)) historicPlayback.value=binding;
  }
  const clock = ref(Math.floor(Date.now()/1000));
  let expiryTimer: ReturnType<typeof setTimeout> | undefined;
  function observeExpiry() {
    clearTimeout(expiryTimer); clock.value=Math.floor(Date.now()/1000);
    const next = speakers.value.map(x=>x.grant?.expires_unix).filter((v):v is number=>typeof v==='number'&&v>clock.value);
    if(next.length) expiryTimer=setTimeout(observeExpiry, Math.min(2147483000,Math.max(1,Math.min(...next)*1000-Date.now())));
  }
  function validGrant(g: LocalVoiceGrant | undefined) {
    return !!g && ['audition','production','delivery'].includes(g.scope) && typeof g.keep_playback==='boolean' &&
      (g.expires_unix===null || (Number.isSafeInteger(g.expires_unix)&&g.expires_unix>clock.value));
  }
  function selectSpeaker(id:string) {
    const profile=speakers.value.find(x=>x.id===id&&x.authorized&&validGrant(x.grant)&&!blocksSamplePlayback(x.id,x.speakerRev));
    if (!profile) return;
    invalidatePermission(); speakerListEpoch++; savedBinding=null; selectedSpeakerId.value=id; speakerDeferred.value=false;
  }


  // Model settings (never exposes raw API key)
  const offlineMode = ref(false);
  const modelBaseUrl = ref('https://api.deepseek.com/v1');
  const modelName = ref('deepseek-chat');
  const hasApiKey = ref(false);
  const maskedKeyHint = ref('未配置');
  const budgetUsd = ref(1.5);
  const maxCalls = ref(20);
  const connectionTestStatus = ref<'idle' | 'metadata' | 'missing_key'>('idle');
  const keyPending = ref(false);
  let keyEpoch = 0;

  // A scope grant is volatile and never a send receipt. Dispatch requires a separate, single-use native ticket.
  const pageScopes = ref<PageScopeOption[]>([]);
  const authorizedProvider = ref<ScriptSourceProvider | null>(null);
  const lastScopeSha = ref<string | null>(null);
  const sendRecords=ref<Array<{request_id:string;created_at:string;provider:string;model:string;held:number;actual:number|null;state:string;scope_sha:string}>>([]);
  const receiptError=ref('');
  const historyProject=ref(''), historyReady=ref(false), dispatchNote=ref('');
  const receiptTotals=computed(()=>sendRecords.value.reduce((t,r)=>{
    if(r.actual===null)t.held+=r.held;else t.settled+=r.actual;
    t.calls++;return t;
  },{settled:0,held:0,calls:0}));
  const ledgerStatus=computed(()=>{
    if(!historyProject.value)return '尚未绑定项目账本';
    if(receiptError.value)return '账本待核对';
    if(!historyReady.value)return '正在核对本课账本';
    const r=sendRecords.value[0];if(!r)return '本课无外发回执';
    const text:Record<string,string>={completed:'已发送 · 已按用量结算',usage_unknown:'已发送 · 费用待核',response_invalid:'已发送 · 结果无效',service_rejected:'已发送 · 服务拒绝',cancelled_unknown:'已请求中止 · 送达未知',reserved:'已预留 · 送达待核'};
    return text[r.state]??'送达和费用待核';
  });
  let historyEpoch=0;
  async function loadReceipts(project:string) {
    const n=++historyEpoch;
    if(historyProject.value!==project){historyProject.value=project;sendRecords.value=[];dispatchNote.value='';historyReady.value=false;}
    receiptError.value='';
    if (!isTauriRuntime()||demoMode.value||!project)return;
    try {const rows=await modelIpc<typeof sendRecords.value>('model_receipts',{project});
      if(n===historyEpoch){sendRecords.value=[...new Map(rows.map(r=>[r.request_id,r])).values()];historyReady.value=true;}
    }catch{if(n===historyEpoch){receiptError.value='无法读取本课外发回执。';historyReady.value=false;}}
  }
  const scopePending = ref(false);
  const scopeError = ref<string | null>(null);
  const confirmedSha = ref<string | null>(null);
  let scopeEpoch = 0;
  const lastBackendError = ref<string | null>(null);

  // Accessibility preference
  const reducedMotion = ref(false);

  const selectedSpeaker = computed(
    () => speakers.value.find((s) => s.id === selectedSpeakerId.value) ?? null
  );

  const canSynthesizeVoice = computed(
    () => Boolean(isTauriRuntime() && selectedSpeaker.value?.authorized && selectedSpeaker.value.speakerRev > 0 && validGrant(selectedSpeaker.value.grant))
  );

  const canProduceVoice = computed(()=>canSynthesizeVoice.value && selectedSpeaker.value?.grant?.scope!=='audition');
  const canDeliverVoice = computed(()=>canSynthesizeVoice.value && selectedSpeaker.value?.grant?.scope==='delivery');
  const productionPermissionHint = computed(() => {
    if (canProduceVoice.value) return '已获全课制作用途授权';
    if (canSynthesizeVoice.value) return '当前讲师仅限试听，不能制作全课';
    if (historicPlayback.value) return '旧片仅可回放，不能制作新课';
    return '尚无有效的全课制作授权';
  });
  const missingImagePages = computed(() => slides.value.filter((s) => s.missingImage));
  const missingNotePages = computed(() => slides.value.filter((s) => !s.sourceNotes.trim()));
  const chartPages = computed(() => slides.value.filter((s) => s.hasChart));
  const staticizedPages = computed(() => slides.value.filter((s) => s.hasStaticizedAnimation));

  // Snapshot only selected data. Copy primitives before any asynchronous hashing
  // so in-place page edits cannot change the request while it is being checked.
  const scopeDraft = computed<ScopeDraft | null>(() => {
    if (offlineMode.value || scriptSource.value === 'local_notes' || readOnly.value ||
        !deckLoaded.value || parsing.value || voiceOnlyMode.value || sourceMissing.value ||
        !parsedPages.value || slides.value.length !== parsedPages.value ||
        pageScopes.value.length !== parsedPages.value) return null;
    const pages: ScopeDraft['pages'] = [];
    for (const [index, policy] of pageScopes.value.entries()) {
      const slide = slides.value[index];
      if (!slide || policy.page !== slide.page || policy.title !== slide.title ||
          typeof policy.includeText !== 'boolean' || typeof policy.includeImage !== 'boolean') return null;
      pages.push({
        page: policy.page,
        text: policy.includeText ? [slide.title, slide.bodyText, slide.sourceNotes] : null,
        image: policy.includeImage ? (slide.missingImage ? '' : slide.imageDataUrl ?? '') : null,
      });
    }
    return {
      demo: demoMode.value, source: deckSha256.value, provider: scriptSource.value,
      baseUrl: modelBaseUrl.value, model: modelName.value, audience: audience.value,
      teachingStyle: teachingStyle.value, requirements: extraRequirements.value,
      glossary: glossaryTerms.value, maxCalls: maxCalls.value, budgetUsd: budgetUsd.value, pages,
    };
  });
  const scopeIssue = computed(() => keyPending.value ? '正在核对密钥信息。' : scopeProblem(scopeDraft.value));
  const requiresCloudAuth = computed(() => {
    if (offlineMode.value || scriptSource.value === 'local_notes') return false;
    // Restoring public fields alone must never reconstitute approval.
    return !!scopeIssue.value || !confirmedSha.value || confirmedSha.value !== lastScopeSha.value ||
      authorizedProvider.value !== scriptSource.value;
  });

  function revokeScope() {
    scopeEpoch++;
    scopePending.value = false;
    scopeError.value = null;
    confirmedSha.value = lastScopeSha.value = null;
    authorizedProvider.value = null;
  }

  // Synchronous invalidation catches A -> B -> A mutations in the same tick.
  watch([scopeDraft, sourceSlug, deckSnapshotPath], revokeScope, { flush: 'sync' });
  watch([scriptSource, modelBaseUrl, offlineMode], clearKeyStatus, { flush: 'sync' });

  // Selection is a session-local preference, never an authorization receipt.
  let independentChoice: { id: string; rev: number } | null = null;
  function resetProject() {
    if (voiceOnlyMode.value) {
      const chosen = selectedSpeaker.value;
      independentChoice = chosen && canSynthesizeVoice.value ? {id: chosen.id, rev: chosen.speakerRev} : null;
    }
    generation++;
    invalidatePermission(); savedBinding=null; failedHistoricWithdrawal.value=null;
    pendingImport = null;
    parsing.value = false;
    duplicateConflict.value = null;
    duplicateProject.value = null;
    historyEpoch++;historyProject.value='';historyReady.value=false;dispatchNote.value='';sendRecords.value=[];receiptError.value='';
    demoMode.value = voiceOnlyMode.value = deckLoaded.value = false;
    parsedPages.value = 0;
    deckFileName.value = deckTitle.value = deckSha256.value = deckSnapshotPath.value = '';
    sourceSlug.value = null;
    slideIds.clear();
    slideImages.value = {};
    stagingPage.value = null;
    imageNotice.value = '';
    sourceMissing.value = workspaceMissing.value = readOnly.value = false;
    slides.value = [];
    audience.value = glossaryTerms.value = extraRequirements.value = outputDir.value = '';
    teachingStyle.value = 'practical';
    scriptSource.value = 'local_notes';
    selectedSpeakerId.value = null;
    speakerDeferred.value = false;
    pageScopes.value = [];
    revokeScope();
    lastBackendError.value = null;
  }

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
    resetProject();
    demoMode.value = true;
    voiceOnlyMode.value = false;
    deckLoaded.value = true;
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
      includeImage: s.hasChart && !!s.imageDataUrl && !s.missingImage,
    }));
  }

  function setSlides(items: DemoSlideMeta[]) {
    slides.value = items;
    parsedPages.value = items.length;
    pageScopes.value = items.map((sl) => ({
      page: sl.page,
      title: sl.title,
      includeText: true,
      includeImage: sl.hasChart && !sl.missingImage,
    }));
  }

  function setParsedDeck(deck: ParsedDeckResult, slug: string, copy = false) {
    resetProject();
    deckFileName.value = deck.snapshot.original_name;
    deckTitle.value = deckFileName.value.replace(/\.pptx$/i, '') + (copy ? '-副本' : '');
    deckSha256.value = deck.snapshot.sha256;
    deckSnapshotPath.value = deck.snapshot.snapshot_path;
    sourceSlug.value = slug;
    setSlides(deck.slides.map((sl) => {
      if (sl.slide_id) slideIds.set(sl.page, sl.slide_id);
      const imageDataUrl = !sl.missing_image && sl.image_data_url?.startsWith('data:image/png;base64,iVBORw0KGgo')
        ? sl.image_data_url : undefined;
      return {
        page: sl.page,
        title: sl.title,
        sourceNotes: sl.source_notes,
        bodyText: sl.body_text,
        hasChart: sl.has_chart,
        hasStaticizedAnimation: sl.has_staticized_animation,
        missingImage: !imageDataUrl,
        sampleGenerated: false,
        imageDataUrl,
      };
    }));
    deckLoaded.value = true;
  }

  function restoreProject(data: OpenProjectResult) {
    const { draft, workspace, deck } = data;
    if (deck && workspace?.source_slug && deck.snapshot.sha256 === draft.source_sha256) {
      setParsedDeck(deck, workspace.source_slug);
    } else {
      resetProject();
      sourceMissing.value = true;
      sourceSlug.value = workspace?.source_slug ?? null;
      deckFileName.value = '课件快照缺失或校验失败，仅恢复讲稿';
      deckSha256.value = draft.source_sha256;
      // Only the verified draft is available. Neither core items nor narration
      // are presented to the user as original PowerPoint notes or rendered pages.
      const titles = new Map<number, string>();
      for (const item of draft.core_items) {
        if (!titles.has(item.page)) titles.set(item.page, item.text);
      }
      setSlides(Array.from({ length: draft.page_count }, (_, idx) => ({
        page: idx + 1,
        title: titles.get(idx + 1) || `第 ${idx + 1} 页`,
        bodyText: '',
        sourceNotes: '',
        hasChart: false,
        hasStaticizedAnimation: false,
        missingImage: true,
        sampleGenerated: false,
      })));
      deckLoaded.value = true;
    }
    // Selection is durable identity; a missing preview (even a missing deck) is not a revert.
    slideImages.value = { ...workspace?.slide_images };
    deckTitle.value = draft.title;
    audience.value = draft.audience;
    teachingStyle.value = workspace?.teaching_style ?? 'practical';
    readOnly.value = data.read_only;
    workspaceMissing.value = !workspace || data.workspace_recovery === true;
    // A saved binding is not itself a voice authorization. Restore only a
    // matching locally verified profile; otherwise require explicit selection.
    savedBinding = workspace?.speaker_id && workspace.speaker_rev ? {id:workspace.speaker_id,rev:workspace.speaker_rev} : null;
    const verified = speakers.value.find(s => s.id === workspace?.speaker_id &&
      s.speakerRev === workspace?.speaker_rev && s.authorized && validGrant(s.grant) && !blocksSamplePlayback(s.id,s.speakerRev));
    selectedSpeakerId.value = verified?.id ?? null;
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

  async function importPreparedDeck(file: File, buf: ArrayBuffer, sha: string, ticket: number, copy: boolean): Promise<boolean> {
    const slug = `deck-${crypto.randomUUID()}`;
    const res = await importDeckBytes(file.name, arrayBufferToBase64(buf), slug);
    if (ticket !== generation) return false;
    if (!res.ok) {
      lastBackendError.value = res.error.message;
      return false;
    }
    if (res.data.snapshot.sha256 !== sha || !res.data.slides.length ||
        res.data.page_count !== res.data.slides.length ||
        res.data.slides.some((slide, index) => slide.page !== index + 1)) {
      lastBackendError.value = '未获得与所选文件一致的完整课件页面，未创建项目。';
      return false;
    }
    setParsedDeck(res.data, slug, copy);
    return true;
  }

  async function fileSha(buffer: ArrayBuffer): Promise<string> {
    const hash = new Uint8Array(await crypto.subtle.digest('SHA-256', buffer));
    return Array.from(hash, b => b.toString(16).padStart(2, '0')).join('');
  }

  async function importDeckFile(file: File): Promise<boolean> {
    if (parsing.value) return false;
    const ticket = ++generation;
    parsing.value = true;
    lastBackendError.value = null;
    dismissDuplicate();
    try {
      if (!isTauriRuntime()) {
        lastBackendError.value = '浏览器预览不能解析或保存真实课件，请使用桌面端。';
        return false;
      }
      if (file.size > 200 * 1024 * 1024) {
        lastBackendError.value = '课件超过 200 MiB，请先压缩课件。';
        return false;
      }
      const buf = await file.arrayBuffer();
      const sha = await fileSha(buf);
      if (ticket !== generation) return false;
      const library = await listProjects(false);
      if (ticket !== generation) return false;
      if (!library.ok) {
        lastBackendError.value = '无法核对项目库，未保存课件：' + library.error.message;
        return false;
      }
      const existing = library.data.find(p => !p.archived_at && p.source_sha === sha);
      if (existing) {
        // No deck_import_bytes call before the user expressly chooses a copy.
        // Opening the existing project or dismissing the dialog releases only
        // this File reference; we never remove a deck directory by hash.
        pendingImport = { file, sha256: sha };
        duplicateProject.value = existing;
        duplicateConflict.value = {
          fileName: file.name, sha256: sha,
          existingProjectId: existing.id, existingTitle: existing.title,
        };
        return false;
      }
      return await importPreparedDeck(file, buf, sha, ticket, false);
    } catch (err) {
      if (ticket === generation) lastBackendError.value = err instanceof Error ? err.message : '读取课件文件失败';
      return false;
    } finally {
      if (ticket === generation) parsing.value = false;
    }
  }

  // This IPC only makes a snapshot; callers must not treat that as parsed slides.
  async function importDeckFromPath(sourcePath: string, projectSlug = 'course'): Promise<boolean> {
    resetProject();
    const ticket = generation;
    parsing.value = true;
    try {
      if (!isTauriRuntime()) {
        lastBackendError.value = '浏览器预览无法建立本机课件快照。';
        return false;
      }
      const res = await snapshotDeck(sourcePath, projectSlug);
      if (ticket !== generation) return false;
      if (!res.ok) {
        lastBackendError.value = res.error.message;
        return false;
      }
      deckSha256.value = res.data.sha256;
      deckSnapshotPath.value = res.data.snapshot_path;
      deckFileName.value = res.data.original_name;
      lastBackendError.value = '已创建快照，尚未解析页面；请通过选择课件导入。';
      return true;
    } catch (err) {
      if (ticket === generation) lastBackendError.value = String(err);
      return false;
    } finally {
      if (ticket === generation) parsing.value = false;
    }
  }

  async function resolveDuplicateAsCopy(): Promise<boolean> {
    const pending = pendingImport;
    if (parsing.value || !duplicateConflict.value || !pending) return false;
    const ticket = ++generation;
    parsing.value = true;
    lastBackendError.value = null;
    try {
      const buf = await pending.file.arrayBuffer();
      const sha = await fileSha(buf);
      if (ticket !== generation) return false;
      if (sha !== pending.sha256) {
        dismissDuplicate();
        lastBackendError.value = '所选课件已变化，请重新选择文件。';
        return false;
      }
      return await importPreparedDeck(pending.file, buf, sha, ticket, true);
    } catch (err) {
      if (ticket === generation) lastBackendError.value = err instanceof Error ? err.message : '创建副本失败';
      return false;
    } finally {
      if (ticket === generation) parsing.value = false;
    }
  }

  function canStageImage(page: number) {
    return Boolean(isTauriRuntime() && deckLoaded.value && sourceSlug.value && slideIds.has(page)
      && !demoMode.value && !sourceMissing.value && !readOnly.value && stagingPage.value === null
      && slides.value[page - 1]?.page === page);
  }

  async function addSlideImage(page: number, file: File): Promise<boolean> {
    const ticket = generation;
    const slug = sourceSlug.value;
    const slide = slides.value[page - 1];
    const slideId = slideIds.get(page);
    if (!slug || !slideId || !slide || !canStageImage(page)) return false;
    stagingPage.value = page;
    imageNotice.value = '';
    try {
      if (!/\.png$/i.test(file.name) || !file.size || file.size > 8 * 1024 * 1024) {
        throw new Error('请选择不超过 8 MiB 的 PNG 图片。');
      }
      const existingSize = slides.value.reduce((sum, s) => {
        if(s.page===page) return sum;
        const b64 = s.imageDataUrl?.slice('data:image/png;base64,'.length);
        return b64 ? sum + b64.length * 3 / 4 - (b64.endsWith('==') ? 2 : b64.endsWith('=') ? 1 : 0) : sum;
      }, 0);
      if (existingSize + file.size > 64 * 1024 * 1024) throw new Error('页面图合计超过 64 MiB，请压缩图片后重试。');
      const buffer = await file.arrayBuffer();
      const digest = new Uint8Array(await crypto.subtle.digest('SHA-256', buffer));
      const hash = Array.from(digest, (b) => b.toString(16).padStart(2, '0')).join('');
      if (ticket !== generation || readOnly.value) return false;
      const encoded = arrayBufferToBase64(buffer);
      const result = await stageDeckImage({
        source_slug: slug, source_sha256: deckSha256.value,
        page, slide_id: slideId, bytes_base64: encoded,
      });
      if (ticket !== generation || readOnly.value || sourceSlug.value !== slug || slides.value[page-1] !== slide) return false;
      if (!result.ok) throw new Error(result.error.message);
      const info = result.data;
      if (info.source_sha256 !== deckSha256.value || info.page !== page || info.slide_id !== slideId ||
          info.sha256 !== hash || !(info.width > 0 && info.height > 0)) {
        throw new Error('页面或文件校验不一致，未应用补图。');
      }
      // Only a verified receipt changes the thumbnail and the workspace map.
      if (slideImages.value[page] === hash || slide.imageDataUrl === 'data:image/png;base64,' + encoded) {
        // The native receipt also repairs damaged bytes at the same immutable identity.
        slide.imageDataUrl = 'data:image/png;base64,' + encoded;
        slide.missingImage = false;
        imageNotice.value = '已核验同一张图，选图未改变。'; return false;
      }
      revokeScope();
      slideImages.value[page] = hash;
      slide.imageDataUrl = 'data:image/png;base64,' + encoded;
      slide.missingImage = false;
      slide.sampleGenerated = false;
      const notes = [info.aspect_mismatch ? '与课件比例不一致' : '',
        info.width < 1280 || info.height < 720 ? '分辨率偏低' : ''].filter(Boolean);
      imageNotice.value = '第 ' + page + ' 页已补图（' + info.width + ' × ' + info.height + '）'
        + (notes.length ? '，' + notes.join('，') + '，请核对画面。' : '。');
      return true;
    } catch (err) {
      if (ticket === generation) imageNotice.value = err instanceof Error ? err.message : '读取 PNG 失败，请重试。';
      return false;
    } finally {
      if (ticket === generation) stagingPage.value = null;
    }
  }

  async function restoreOriginalImage(page:number):Promise<boolean> {
    if(!canStageImage(page)||!sourceSlug.value||!slideImages.value[page]) return false;
    const gen=generation,slide=slides.value[page-1]!,slug=sourceSlug.value;
    stagingPage.value=page;
    try{
      const r=await originalDeckImage({source_slug:slug,source_sha256:deckSha256.value,page,slide_id:slideIds.get(page)!});
      if(gen!==generation || slug!==sourceSlug.value || readOnly.value || slides.value[page-1]!==slide)return false;
      if(!r.ok)throw Error('原件校验失败，保留现有图。');
      const size=(u?:string)=>{const b=u?.split(',')[1];return b?b.length*3/4-(b.endsWith('==')?2:b.endsWith('=')?1:0):0};
      if(slides.value.reduce((n,s)=>n+size(s.page===page?r.data??undefined:s.imageDataUrl),0)>64*1024*1024)throw Error('原图会超出整课 64 MiB，请先更换其他页。');
      revokeScope();delete slideImages.value[page];slide.imageDataUrl=r.data??undefined;
      slide.missingImage=!r.data;imageNotice.value=r.data?'已恢复导入时的原图。':'该页导入时缺图，已恢复待补状态。';return true;
    }catch(e){if(gen===generation)imageNotice.value=e instanceof Error?e.message:'回退失败';return false}
    finally{if(gen===generation)stagingPage.value=null}
  }
  const packRows=ref<RecoveredPage[]>([]);
  watch(sourceSlug,()=>{packRows.value=[]},{flush:'sync'});
  async function offerPack(file:File){
    const gen=generation,slug=sourceSlug.value;packRows.value=[];
    if(!slug||readOnly.value||!deckLoaded.value)return;
    try {
      if(file.size>65*1024*1024 || file.size<9)throw Error('不是有效的页图包或文件过大。');
      const pack=arrayBufferToBase64(await file.arrayBuffer());
      if(gen!==generation)return;
      const r=await readPagePack({source_slug:slug,source_sha256:deckSha256.value,pack});
      if(gen!==generation)return;
      if(!r.ok)throw Error(r.error.message);
      if(r.data.length!==slides.value.length||r.data.some((a,i)=>a.page!==i+1||slideIds.get(a.page)!==a.slide_id))throw Error('页图清单与当前课件不相符。');
      packRows.value=r.data;imageNotice.value='页图包已核验，请逐页选择应用；尚未更改页图。';
    }catch(e){if(gen===generation)imageNotice.value=e instanceof Error?e.message:'页图包导入失败';}
  }
  async function applyPackPage(page:number){
    const a=packRows.value.find(p=>p.page===page);
    if(!a||!canStageImage(page)||slideIds.get(page)!==a.slide_id)return false;
    // The native verifier staged this content-addressed bytes object. Use the same
    // per-page / combined-size / unchanged-selection policy as a file replacement.
    const bin=atob(a.image.split(',')[1]!);const data=new Uint8Array(bin.length);
    for(let i=0;i<bin.length;i++)data[i]=bin.charCodeAt(i);
    return addSlideImage(page,new File([data], 'verified-page.png',{type:'image/png'}));
  }
  async function exportPagePack(){
    const gen=generation,slug=sourceSlug.value;if(!slug)return;
    try{
      const r=await savePagePack({source_slug:slug,source_sha256:deckSha256.value});
      if(gen!==generation)return;if(!r.ok)throw Error(r.error.message);
      const b=atob(r.data),bytes=new Uint8Array(b.length);for(let i=0;i<b.length;i++)bytes[i]=b.charCodeAt(i);
      const url=URL.createObjectURL(new Blob([bytes],{type:'application/octet-stream'}));
      const a=document.createElement('a');a.download='Studio-页图.studiopages';a.href=url;a.click();
      setTimeout(()=>URL.revokeObjectURL(url),60000);imageNotice.value='已请求保存页图包，请确认系统下载。';
    }catch(e){if(gen===generation)imageNotice.value=e instanceof Error?e.message:'页图导出失败';}
  }
  function dismissDuplicate() {
    pendingImport = null;
    duplicateConflict.value = null;
    duplicateProject.value = null;
  }

  function setScriptSource(provider: ScriptSourceProvider) {
    if (offlineMode.value && provider !== 'local_notes') return;
    if (scriptSource.value !== provider) {
      scriptSource.value = provider;
      if (provider === 'deepseek') {
        modelBaseUrl.value = 'https://api.deepseek.com/v1';
        modelName.value = 'deepseek-chat';
      } else if (provider === 'qwen') {
        modelBaseUrl.value = 'https://dashscope.aliyuncs.com/compatible-mode/v1';
        modelName.value = 'qwen-plus';
      } else if (provider === 'openai_compatible') {
        modelBaseUrl.value = 'https://api.openai.com/v1';
        modelName.value = 'gpt-4o-mini';
      }
    }
  }

  function setOfflineMode(val: boolean) {
    offlineMode.value = val;
    if (val) scriptSource.value = 'local_notes';
  }

  function clearKeyStatus() {
    keyEpoch++;
    keyPending.value = hasApiKey.value = false;
    maskedKeyHint.value = '未配置';
    connectionTestStatus.value = 'idle';
  }

  async function replaceApiKey(newKey: string): Promise<boolean> {
    if (!newKey.trim() || keyPending.value || offlineMode.value || scriptSource.value === 'local_notes') return false;
    clearKeyStatus();
    revokeScope();
    const host = serviceHost(modelBaseUrl.value);
    if (!host) {
      maskedKeyHint.value = '请检查 HTTPS 服务地址';
      return false;
    }
    const ticket = keyEpoch;
    keyPending.value = true;
    try {
      const res = await storeModelKey(scriptSource.value, modelBaseUrl.value, newKey.trim());
      if (ticket !== keyEpoch) return false;
      if (res.ok === true && res.data.profile_id === scriptSource.value && res.data.bound_host === host) {
        hasApiKey.value = true;
        maskedKeyHint.value = (isTauriRuntime() ? '已绑定 · ' : '仅预览 · ') + host;
        return true;
      }
    } catch {
      // Never render an IPC exception or raw secret in settings.
    } finally {
      if (ticket === keyEpoch) {
        keyPending.value = false;
        if (!hasApiKey.value) maskedKeyHint.value = '未能核对密钥信息';
      }
    }
    return false;
  }

  async function clearSavedKey() {
    if (offlineMode.value || keyPending.value || scriptSource.value === 'local_notes' || !isTauriRuntime()) return false;
    const n = ++keyEpoch; keyPending.value = true;
    try {
      const removed = await modelIpc<boolean>('model_clear_key', {profile:scriptSource.value,base_url:modelBaseUrl.value});
      if (n !== keyEpoch || !removed) return false;
      revokeScope(); clearKeyStatus(); return true;
    } catch { return false; }
    finally { if(n === keyEpoch) keyPending.value = false; }
  }
  async function useSavedKey() {
    if (offlineMode.value||keyPending.value||scriptSource.value==='local_notes'||!serviceHost(modelBaseUrl.value))return;
    const n=++keyEpoch; keyPending.value=true;
    try{const saved=await modelIpc<boolean>('model_saved_key',{profile:scriptSource.value,base_url:modelBaseUrl.value});
      if(n===keyEpoch){hasApiKey.value=saved;maskedKeyHint.value=saved?'Windows 用户凭据库已绑定':'未配置';}}
    catch {if(n===keyEpoch){hasApiKey.value=false;maskedKeyHint.value='未找到已存密钥';}}
    finally{if(n===keyEpoch)keyPending.value=false;}
  }

  function testModelConnection() {
    if (offlineMode.value || keyPending.value) return;
    connectionTestStatus.value = hasApiKey.value ? 'metadata' : 'missing_key';
  }

  async function authorizeCurrentScope(): Promise<boolean> {
    if (scopePending.value) return false;
    revokeScope();
    const snapshot = scopeDraft.value;
    if (!snapshot || scopeIssue.value) return false;
    const ticket = scopeEpoch;
    const project = generation;
    const current = () => ticket === scopeEpoch && project === generation && snapshot === scopeDraft.value;
    scopePending.value = true;
    try {
      const request = await buildScope(snapshot, current);
      const expected = await scopeSha(request);
      if (!current()) return false;
      const res = await authorizeOutboundScope(request);
      if (!current()) return false;
      if (res.ok !== true || res.data.preview_only !== true || res.data.revoked !== false ||
          res.data.provider !== snapshot.provider || res.data.model !== snapshot.model ||
          res.data.scope_sha !== expected) {
        scopeError.value = '未取得匹配的本机授权，请核对范围后重试。没有发送任何内容。';
        return false;
      }
      confirmedSha.value = lastScopeSha.value = expected;
      authorizedProvider.value = scriptSource.value;
      return true;
    } catch {
      if (current()) scopeError.value = '本机授权校验失败，请重试。没有发送任何内容。';
      return false;
    } finally {
      if (ticket === scopeEpoch) scopePending.value = false;
    }
  }

  async function refreshSpeakers(): Promise<void> {
    if (!isTauriRuntime()) return;
    const epoch=++speakerListEpoch, observedProject=generation;
    const res = await listSpeakers();
    if(epoch!==speakerListEpoch || generation!==observedProject) return;
    if(!res.ok || !Array.isArray(res.data)) {
      speakers.value=[]; selectedSpeakerId.value=null;
      lastBackendError.value='未能读取本机授权。可先编稿，或重新打开声音中心。'; return;
    }
    clock.value=Math.floor(Date.now()/1000);
    const next=res.data.filter(p=>!p.revoked && !p.id.startsWith('preset-') && p.speaker_rev>=1)
      .map(p=>({id:p.id,name:p.display_name,role:'本机登记',grant:p.grant,authorized:validGrant(p.grant)&&!blocksSamplePlayback(p.id,p.speaker_rev),
        referenceText:'',noiseWarning:false,speakerRev:p.speaker_rev,sampleDurationMs:p.reference_duration_ms}));
    const wanted=selectedSpeaker.value ? {id:selectedSpeaker.value.id,rev:selectedSpeaker.value.speakerRev}:savedBinding;
    speakers.value=next; observeExpiry();
    selectedSpeakerId.value=!speakerDeferred.value && wanted ? next.find(x=>x.authorized&&x.id===wanted.id&&x.speakerRev===wanted.rev)?.id??null : null;
  }

  async function syncSpeakerImportToBackend(
    profile: Omit<DemoSpeakerProfile, 'id' | 'sampleDurationMs'>,
    operatorName: string,
    referenceAudioBytes: number[],
    grant: LocalVoiceGrant
  ): Promise<boolean> {
    const id = 'spk-' + crypto.randomUUID();
    const ticket = generation;
    const res = await importSpeaker({
      input: {
        id,
        display_name: profile.name,
        external_authorized_flag: false,
        reference_text: profile.referenceText,
        reference_audio_bytes: referenceAudioBytes,
      },
      operator_confirmed: profile.authorized,
      operator_name: operatorName, grant,
    });
    if (generation !== ticket) {
      if (res.ok) await revokeSpeaker(id,res.data.speaker_rev);
      return false;
    }
    if (!res.ok) {
      lastBackendError.value = res.error.message;
      return false;
    }
    if (!validGrant(res.data.grant) || res.data.grant.scope!==grant.scope || res.data.grant.keep_playback!==grant.keep_playback ||
        res.data.grant.expires_unix!==grant.expires_unix || res.data.id !== id || res.data.revoked || !Number.isInteger(res.data.speaker_rev) ||
        res.data.speaker_rev < 1 || res.data.reference_text !== profile.referenceText ||
        !/^[0-9a-f]{64}$/.test(res.data.reference_audio_sha256) ||
        !(res.data.reference_duration_ms >= 3000 && res.data.reference_duration_ms <= 10000)) {
      lastBackendError.value = '讲师授权结果无效，请重新核对录音。';
      await revokeSpeaker(id,res.data.speaker_rev);
      return false;
    }
    speakerListEpoch++; savedBinding=null;
    speakers.value.push({
      id, ...profile, grant:res.data.grant, authorized: true, speakerRev: res.data.speaker_rev,
      sampleDurationMs: res.data.reference_duration_ms,
    });
    observeExpiry();
    selectedSpeakerId.value = id;
    speakerDeferred.value = false;
    lastBackendError.value = null;
    return true;
  }

  async function revokeSpeakerInBackend(speakerId: string, requestedRev?:number): Promise<boolean> {
    speakerListEpoch++;
    const existing=speakers.value.find(x=>x.id===speakerId);
    const historic=[historicPlayback.value,failedHistoricWithdrawal.value,savedBinding].find(b=>b?.id===speakerId && (!requestedRev || b.rev===requestedRev));
    const revision=requestedRev ?? existing?.speakerRev ?? historic?.rev;
    if(!revision || (existing?.speakerRev!==revision && historic?.rev!==revision)) return false;
    withdrawnPlayback.value.add(playbackKey(speakerId,revision));
    const sameProject=generation;
    if(existing?.speakerRev===revision) {
      existing.authorized=false;
      if(selectedSpeakerId.value===speakerId) selectedSpeakerId.value=null;
    }
    if(historic) invalidatePermission();
    const res = await revokeSpeaker(speakerId,revision).catch(()=>null);
    if (!res?.ok || !Number.isSafeInteger(res.data) || res.data < revision) {
      if(historic) {
        pendingHistoricRetries.add(playbackKey(speakerId,revision));
        if(sameProject===generation) failedHistoricWithdrawal.value={id:speakerId,rev:revision};
      }
      lastBackendError.value = (res && !res.ok && res.error?.message) || '撤销讲师授权未获本机确认，请重试。';
      return false;
    }
    const target = speakers.value.find((s) => s.id === speakerId);
    if (target?.speakerRev===revision) {
      target.authorized = false;
      speakers.value = speakers.value.filter((s) => s.id !== speakerId);
    }
    if (target?.speakerRev===revision && selectedSpeakerId.value === speakerId) {
      selectedSpeakerId.value = null;
    }
    pendingHistoricRetries.delete(playbackKey(speakerId,revision));
    if(savedBinding?.id===speakerId && savedBinding.rev===revision) savedBinding=null;
    if(failedHistoricWithdrawal.value?.id===speakerId && failedHistoricWithdrawal.value.rev===revision) failedHistoricWithdrawal.value=null;
    lastBackendError.value = null;
    return true;
  }

  function deferSpeaker() {
    savedBinding=null;
    selectedSpeakerId.value = null;
    speakerDeferred.value = true;
  }

  function enterVoiceOnlyMode() {
    resetProject();
    const choice = independentChoice;
    const profile = choice && speakers.value.find(p => p.id === choice.id && p.speakerRev === choice.rev);
    if (profile && !blocksSamplePlayback(profile.id, profile.speakerRev)) selectSpeaker(profile.id);
    voiceOnlyMode.value = true;
    deckLoaded.value = true;
    deckTitle.value = '纯配音工作台（无 PPT）';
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
    sourceSlug,
    slideImages,
    stagingPage,
    imageNotice,
    canStageImage,
    addSlideImage,restoreOriginalImage,packRows,offerPack,applyPackPage,exportPagePack,
    sourceMissing,
    workspaceMissing,
    readOnly,
    slides,
    duplicateConflict,
    duplicateProject,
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
    historicPlayback, failedHistoricWithdrawal, blocksSamplePlayback, inspectHistoricPlayback, invalidatePermission, canSynthesizeVoice, canProduceVoice, canDeliverVoice, productionPermissionHint, selectSpeaker,
    offlineMode,
    modelBaseUrl,
    modelName,
    hasApiKey,
    maskedKeyHint,
    budgetUsd,
    maxCalls,
    connectionTestStatus,
    keyPending,
    scopePending,
    scopeError,
    scopeIssue,
    scopeDraft,
    revokeScope,
    pageScopes,
    authorizedProvider,
    lastScopeSha,
    requiresCloudAuth,
    sendRecords,receiptError,receiptTotals,ledgerStatus,historyReady,dispatchNote,loadReceipts,useSavedKey,clearSavedKey,
    lastBackendError,
    reducedMotion,
    missingImagePages,
    missingNotePages,
    chartPages,
    staticizedPages,
    loadDemoDeck,
    resetProject,
    restoreProject,
    importDeckFile,
    importDeckFromPath,
    resolveDuplicateAsCopy,
    dismissDuplicate,
    setScriptSource,
    setOfflineMode,
    replaceApiKey,
    testModelConnection,
    authorizeCurrentScope,
    syncSpeakerImportToBackend,
    refreshSpeakers,
    revokeSpeakerInBackend,
    deferSpeaker,
    enterVoiceOnlyMode,
  };
});
