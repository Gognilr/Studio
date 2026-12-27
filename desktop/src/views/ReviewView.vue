<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import type { ReviewAnchor } from '../ipc/reviewAnchor';
import { endReviewFrames, fetchReviewScene, type ReviewSceneFrame } from '../ipc/client';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { useProductionStore } from '../stores/production';

const prod = useProductionStore();
const editor = useEditorStore();
const session = useImportSessionStore();
function sceneLabel(id: string) {
  const unit = editor.units.find(u => u.id === id);
  return unit ? `第 ${unit.page} 页 · ${id} · ${unit.narration}` : id;
}
// Only one scene's verified stills are retained; opening another scene, closing
// the row, changing the project or receiving a new QC receipt revokes the old UI response.
const expandedScene = ref<string | null>(null);
const frames = ref<ReviewSceneFrame[]>([]);
const cues=ref<{scene_id:string;start_ms:number;end_ms:number;text:string}[]>([]);
const frameBusy = ref(false);
const frameError = ref('');
let frameTicket = 0;
const frameScope = computed(() => {
  if (!prod.canReview || prod.isDemo || !prod.nativeReceipt || !prod.activeJobId ||
      editor.hasUnsavedChanges || !editor.projectId) return '';
  return JSON.stringify([editor.projectId, editor.activeRevision, editor.draftSeq,
    prod.activeJobId, prod.nativeReceipt.qc_receipt_id]);
});
function clearSceneFrames() {
  ++frameTicket;
  expandedScene.value = null;
  frames.value = []; cues.value=[];
  frameBusy.value = false;
  frameError.value = '';
}
let endLease: (() => void) | undefined;
function leaveReview() { clearSceneFrames(); endLease?.(); endLease = undefined; }
watch(frameScope, leaveReview, { flush: 'sync' });
onBeforeUnmount(leaveReview);

async function toggleSceneFrames(sceneId: string) {
  if (expandedScene.value === sceneId) { clearSceneFrames(); return; }
  clearSceneFrames();
  if (!frameScope.value || !prod.activeJobId || !prod.nativeReceipt?.scene_ids.includes(sceneId)) return;
  const ticket = frameTicket, scope = frameScope.value, jobId = prod.activeJobId;
  const lock = { project_id: editor.projectId, base_revision: editor.activeRevision, draft_seq: editor.draftSeq };
  endLease = () => { void endReviewFrames(lock, jobId).catch(() => {}); };
  const current = () => frameTicket === ticket && frameScope.value === scope &&
    expandedScene.value === sceneId && prod.nativeReceipt?.scene_ids.includes(sceneId);
  expandedScene.value = sceneId;
  frameBusy.value = true;
  try {
    const reply = await fetchReviewScene(lock, jobId, sceneId);
    if (!current()) return;
    if (!reply.ok) throw Error(reply.error.message);
    if (reply.revision !== lock.base_revision || reply.draft_seq !== lock.draft_seq ||
        reply.data.scene_id !== sceneId || !Array.isArray(reply.data.frames) ||
        reply.data.frames.length < 2 || reply.data.frames.length > 4 ||
        reply.data.frames.some(frame => typeof frame.label !== 'string' || !frame.label.trim() ||
          !Number.isSafeInteger(frame.time_ms) || frame.time_ms < 0 ||
          typeof frame.jpeg_base64 !== 'string' || frame.jpeg_base64.length > 2_000_000 ||
          !/^\/9j\/[A-Za-z0-9+/]*={0,2}$/.test(frame.jpeg_base64) || frame.jpeg_base64.length % 4 !== 0)) {
      throw Error('未取得当前语段有效的实帧回执。');
    }
    frames.value = reply.data.frames; cues.value=(reply.data.cues??[]).filter(c=>c.scene_id===sceneId);
  } catch (e) {
    if (current()) frameError.value = e instanceof Error ? e.message : '本机实帧提取未获得确认。';
  } finally { if (current()) frameBusy.value = false; }
}
const props=defineProps<{returnTo?:ReviewAnchor|null}>();
function backToSentence(id:string,frame:ReviewSceneFrame){
  const unit=editor.units.find(u=>u.id===id);
  if(!unit||!frameScope.value||expandedScene.value!==id||!frames.value.includes(frame)||!prod.activeJobId||!prod.nativeReceipt)return;
  emit('locateFinding',{project:editor.projectId,revision:editor.activeRevision,seq:editor.draftSeq,
    job:prod.activeJobId,receipt:prod.nativeReceipt.qc_receipt_id,page:unit.page,unit:id,time:frame.time_ms,label:frame.label});
}
watch(()=>props.returnTo,a=>{if(a&&a.project===editor.projectId&&a.revision===editor.activeRevision&&a.seq===editor.draftSeq&&
 a.job===prod.activeJobId&&a.receipt===prod.nativeReceipt?.qc_receipt_id)void toggleSceneFrames(a.unit);},{immediate:true});
const reviewer = ref('');
const listened = ref(false);
const watched = ref(false);
watch(() => prod.nativeReceipt?.qc_receipt_id, () => {
  listened.value = watched.value = false;
  reviewer.value = '';
});

const emit = defineEmits<{
  locateFinding:[anchor:ReviewAnchor];
  jumpToScriptUnit: [unitId: string];
  openExport: [trigger: HTMLElement | null];
}>();

function severityLabel(sev: 'blocking' | 'audio' | 'visual'): string {
  if (sev === 'blocking') return '阻塞（硬失败）';
  if (sev === 'audio') return '待听（语音疑点）';
  return '待看（画面/板书）';
}

function sceneKindLabel(kind: string): string {
  const map: Record<string, string> = {
    ink_end: '笔迹终点',
    board: '板书帧',
    quiz_question: '互动题提问帧',
    quiz_answer: '互动题答案帧',
  };
  return map[kind] ?? kind;
}
</script>

<template>
  <section class="review-view studio-page" aria-labelledby="review-heading">
    <div v-if="!prod.canReview" class="alert-block" role="alert">
      <h1 id="review-heading" class="step-title">暂无可核验成片</h1>
      <span>{{ prod.lastBackendError || '没有当前版本的制作和机器检查回执，不能复核或交付。' }}</span>
    </div>
    <template v-else-if="!prod.isDemo">
      <div class="review-header">
        <div>
          <h1 id="review-heading" class="step-title">检查与交付复核</h1>
          <p class="review-sub">当前候选机检已通过。请在本机连续播放窗口完整观看、聆听当前成片，并按场景逐项复核。提交后还需在本机弹出的独立确认框中签署。</p>
          <p v-if="!session.canDeliverVoice" class="review-sub">仅可核看已获准的原片。签署和导出需要该版本声音的有效本机交付授权。</p>
        </div>
        <div class="review-header-actions">
          <button type="button" class="btn-secondary" :disabled="prod.nativeBusy" @click="prod.playNativeCandidate()">完整播放候选成片</button>
          <button type="button" class="btn-primary" :disabled="!prod.canExportNative || prod.nativeBusy" @click="emit('openExport', $event.currentTarget as HTMLElement)">导出交付清单</button>
        </div>
      </div>
      <p v-if="prod.lastBackendError" class="alert-block" role="alert">{{ prod.lastBackendError }}</p>
      <div class="review-grid">
        <div class="panel-box studio-panel">
          <h2 class="box-title">逐场景核对</h2>
          <ul class="scene-list">
            <li v-for="id in prod.nativeReceipt?.scene_ids ?? []" :key="id" class="scene-row">
              <span class="scene-info">{{ sceneLabel(id) }}</span>
              <button type="button" class="btn-secondary" :aria-expanded="expandedScene === id"
                @click="toggleSceneFrames(id)">{{ expandedScene === id ? '收起语段实帧' : '查看此语段实帧' }}</button>
              <button type="button" class="btn-secondary" :aria-pressed="prod.canExportNative || prod.nativeSceneChecks.includes(id)"
                :disabled="!prod.candidateOpened || prod.canExportNative || prod.nativeBusy"
                @click="prod.toggleNativeScene(id)">{{ prod.canExportNative || prod.nativeSceneChecks.includes(id) ? '已复看' : '标记已复看' }}</button>
              <div v-if="expandedScene === id" class="scene-frames">
                <p class="muted">语段 {{ id }} · 实帧仅供辅助核对，不能替代完整播放及人工签署。</p>
                <p>原句：{{editor.units.find(u=>u.id===id)?.narration}}</p>
                <ul v-if="cues.length" aria-label="成片实际字幕"><li v-for="cue in cues" :key="cue.start_ms">{{(cue.start_ms/1000).toFixed(2)}} – {{(cue.end_ms/1000).toFixed(2)}} 秒 · {{cue.text}}</li></ul>
                <p v-if="frameBusy" class="muted" role="status">正在读取候选成片实帧…</p>
                <p v-if="frameError" class="alert-block" role="alert">{{ frameError }}</p>
                <div v-if="frames.length" class="frame-grid">
                  <figure v-for="(frame, i) in frames" :key="i">
                    <img :src="'data:image/jpeg;base64,' + frame.jpeg_base64" :alt="id + ' · ' + frame.label" />
                    <button type="button" class="btn-secondary" @click="backToSentence(id,frame)">此处有问题，回到原句</button>
                    <figcaption>{{ frame.label }} · {{ (frame.time_ms / 1000).toFixed(2) }} 秒</figcaption>
                  </figure>
                </div>
              </div>
            </li>
          </ul>
        </div>
        <details class="panel-box studio-panel" :open="prod.canExportNative || undefined">
          <summary>最后一步：人工签收</summary>
<div class="panel-box studio-panel">
          <h2 class="box-title">主审回执</h2>
          <p class="muted">机检回执：{{ prod.nativeReceipt?.qc_receipt_id }}</p>
          <div v-if="prod.canExportNative"><span class="status-pill ok">本机已确认主审</span>
            <button type="button" class="btn-secondary" :disabled="prod.nativeBusy" @click="prod.verifyNativeCandidate()">撤回签收并重新机检</button></div>
          <template v-else>
            <p v-if="!prod.candidateOpened" class="muted">请先完整播放当前候选。提前关闭不产生播放完成记录。</p>
            <label>复核人员 <input v-model="reviewer" class="native-text" type="text" maxlength="64" :disabled="prod.nativeBusy" /></label>
            <label><input v-model="listened" type="checkbox" :disabled="!prod.candidateOpened || prod.nativeBusy" /> 已完整连续聆听</label>
            <label><input v-model="watched" type="checkbox" :disabled="!prod.candidateOpened || prod.nativeBusy" /> 已完整连续观看</label>
            <button type="button" class="btn-primary" :disabled="!prod.canSubmitNative || !reviewer.trim() || !listened || !watched || prod.nativeBusy" @click="prod.confirmNativeReview(reviewer, listened, watched)">提交本次主审回执</button>
          </template>
        </div>
        </details>
      </div>
    </template>
    <template v-else>
    <div class="review-header">
      <div>
        <h1 id="review-heading" class="step-title">检查与交付复核（演示）</h1>
        <p class="review-sub">
          仅演示处理流程，不产生真实机检或主审回执。复检后仍需逐场景核对。
        </p>
      </div>
      <div class="review-header-actions">
        <button v-if="!prod.demoRechecked" type="button" class="btn-secondary" @click="prod.simulateRepairAndRecheck()">
          演示修复后重新制作与复检
        </button>
        <button type="button" class="btn-ghost" @click="prod.simulateStaleReportInvalidation()">
          演示旧报告失效
        </button>
        <button
          type="button"
          class="btn-primary"
          :disabled="!prod.canPreviewDemo"
          @click="emit('openExport', $event.currentTarget as HTMLElement)"
        >
          预览模拟清单
        </button>
      </div>
    </div>

    <div v-if="prod.staleReportInvalidated" class="alert-block" role="alert">
      <strong>待重新制作与复检，旧复核证据已失效</strong>
      <span>修改讲稿、申请重配音都不代表已修复。复检通过后才能重新核对场景。</span>
    </div>

    <div v-if="prod.activeReviewSeekMs !== null" class="seek-banner tabular-nums" role="status">
      已定位至疑点前后 2 秒窗口：起点 {{ (prod.activeReviewSeekMs / 1000).toFixed(1) }}s
    </div>

    <div class="review-grid">
      <!-- Left: Sorted Issue Queue -->
      <div class="panel-box studio-panel">
        <div class="box-head">
          <h2 class="box-title">问题清单（按严重度排序）</h2>
          <span class="tabular-nums muted">阻塞未解决：{{ prod.unresolvedBlockingCount }}</span>
        </div>

        <ul class="issue-list">
          <li
            v-for="issue in prod.sortedIssues"
            :key="issue.id"
            class="issue-card"
            :class="{ resolved: issue.resolved, blocking: issue.hardFailure && !issue.resolved }"
          >
            <div class="issue-top">
              <span
                class="status-pill"
                :class="issue.hardFailure ? 'block' : issue.severity === 'audio' ? 'warn' : 'demo'"
              >
                {{ severityLabel(issue.severity) }}
              </span>
              <span class="tabular-nums muted">第 {{ issue.page }} 页 · {{ (issue.timestampMs / 1000).toFixed(1) }}s</span>
            </div>
            <div class="issue-title">{{ issue.title }}</div>
            <span v-if="issue.resolved" class="status-pill ok">演示已处理</span>
            <span v-else-if="issue.resolution" class="status-pill warn">待复检</span>
            <p class="issue-detail">{{ issue.detail }}</p>
            <div class="issue-actions">
              <button type="button" class="btn-ghost" @click="prod.selectIssueForReview(issue)">
                听 / 看前后 2 秒
              </button>
              <button
                type="button"
                class="btn-secondary"
                @click="prod.requestRepair(issue.id, 'edit_script'); emit('jumpToScriptUnit', issue.unitId)"
              >
                修改讲稿
              </button>
              <button
                v-if="issue.severity === 'audio'"
                type="button"
                class="btn-secondary"
                @click="prod.requestRepair(issue.id, 'redub')"
              >
                重新配音
              </button>
              <!-- Machine hard failure NEVER exposes "confirm ok" bypass (UI.md / ZK-08) -->
              <button
                v-if="!issue.hardFailure && !issue.resolution"
                type="button"
                class="btn-ghost"
                @click="prod.confirmOriginal(issue.id)"
              >
                确认原音无误
              </button>
            </div>
          </li>
        </ul>
      </div>

      <!-- Right: Per-page Scene Strip (no one-click all-pass) -->
      <div class="panel-box studio-panel">
        <div class="box-head">
          <h2 class="box-title">逐页场景复看</h2>
          <span class="tabular-nums muted">
            已复看 {{ prod.reviewedSceneCount }} / {{ prod.scenes.length }} 场景
          </span>
        </div>

        <ul class="scene-list">
          <li v-for="sc in prod.scenes" :key="sc.id" class="scene-row">
            <div class="scene-info">
              <div class="scene-label">
                <span>{{ sc.label }}</span>
                <span class="status-pill">{{ sceneKindLabel(sc.kind) }}</span>
                <span v-if="sc.stale" class="status-pill block">旧证据失效</span>
              </div>
              <span class="tabular-nums muted">
                第 {{ sc.page }} 页 · {{ sc.unitId }} · {{ (sc.timestampMs / 1000).toFixed(1) }}s
              </span>
            </div>
            <button
              type="button"
              class="btn-secondary"
              :aria-pressed="sc.reviewed && !sc.stale"
              :disabled="sc.stale || !prod.demoRechecked"
              @click="prod.toggleSceneReviewed(sc.id)"
            >
              {{ sc.reviewed && !sc.stale ? '已复看' : '标记已复看' }}
            </button>
          </li>
        </ul>
      </div>
    </div>
    </template>
  </section>
</template>

<style scoped>
.native-text { min-width:0; border:1px solid var(--border-subtle); border-radius:var(--radius-input); padding:8px; background:var(--surface-panel);color:var(--text-primary); }
.review-view { --studio-page-max: 1500px; display: grid; align-content: start; }
.review-header { display: flex; align-items: flex-start; justify-content: space-between; flex-wrap: wrap; gap: 12px 16px; }
.review-header > div:first-child { flex: 1 1 275px; }
.step-title { margin: 0; font-size: var(--text-step); line-height: 1.3; }
.review-sub { margin: 6px 0 0; max-width: 68ch; color: var(--text-secondary); }
.review-header-actions, .issue-actions { display: flex; flex-wrap: wrap; gap: 8px; }
.alert-block, .seek-banner { padding: 12px 16px; border: 1px solid; border-radius: var(--radius-input); font-size: var(--text-aux); }
.alert-block { display: grid; gap: 6px; color: var(--status-block); border-color: var(--status-block-border); background: var(--status-block-bg); }
.seek-banner { color: var(--accent-primary); border-color: var(--accent-border); background: var(--surface-active-cue); }
.review-grid { display: grid; align-items: start; grid-template-columns: minmax(0, 1.12fr) minmax(0, 1fr); gap: 16px; }
.panel-box { display: grid; gap: 12px; }
.box-head, .issue-top { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 6px 12px; }
.box-title { margin: 0; font-size: var(--text-heading); }
.issue-list, .scene-list { list-style: none; margin: 0; padding: 0; display: grid; gap: 8px; }
.issue-card { display: grid; gap: 8px; padding: 12px; border: 1px solid var(--border-subtle); border-inline-start: 3px solid var(--accent-border); border-radius: var(--radius-input); background: var(--surface-panel); }
.issue-card.blocking { border-inline-start-color: var(--status-block); }
.issue-card.resolved { background: var(--surface-chrome); border-inline-start-color: var(--status-ok); }
.issue-card > .status-pill { justify-self: start; }
.issue-title, .scene-label { font-weight: 600; font-size: 14px; }
.issue-detail { margin: 0; font-size: var(--text-aux); color: var(--text-secondary); overflow-wrap: anywhere; }
.scene-row { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 8px 12px; padding: 10px 0; border-bottom: 1px solid var(--border-subtle); }
.scene-frames { flex: 1 1 100%; min-width: 0; display: grid; gap: 8px; }
.scene-frames > p { margin: 0; }
.frame-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
.frame-grid figure { margin: 0; min-width: 0; }
.frame-grid img { display: block; width: 100%; height: auto; aspect-ratio: 16/9; object-fit: contain; border-radius: var(--radius-input); background: var(--surface-track); border: 1px solid var(--border-subtle); }
.frame-grid figcaption { font-size: var(--text-aux); color: var(--text-secondary); margin-top: 4px; overflow-wrap: anywhere; }
.scene-row:last-child { border-bottom: 0; }
.scene-info { flex: 1 1 150px; min-width: 0; overflow-wrap: anywhere; }
.scene-label { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
.scene-row .btn-secondary[aria-pressed="true"] { background: var(--surface-active-cue); border-color: var(--accent-border); color: var(--accent-primary); }
.muted { font-size: var(--text-aux); color: var(--text-secondary); }
@media (max-width: 850px) { .review-grid { grid-template-columns: minmax(0, 1fr); } }
</style>
