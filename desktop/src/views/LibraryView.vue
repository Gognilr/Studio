<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from 'vue';
import { inspectLegacyProject, pickLegacyFolder, importLegacyProject, listLegacyCopies, openLegacyCopy, forkLegacyCopy, isTauriRuntime, type LegacyInspectionResult, type LegacyCopySummary, type LegacyCopy } from '../ipc/client';
import type { ProjectSummary } from '../ipc/types';

const props = defineProps<{
  projects: ProjectSummary[];
  opening?: boolean;
  readOnly?: boolean;
  archiveNotice?: string;
  openError?: string;
}>();

const emit = defineEmits<{
  resume: [project: ProjectSummary];
  changeArchive: [project: ProjectSummary, archived: boolean];
}>();

const query = ref('');
const showArchived = ref(false);
const legacyDirPath = ref(''); // opaque, short-lived native permission token; never rendered
const legacyDisplayName = ref('');
const desktop = isTauriRuntime();
const inspectingLegacy = ref(false);
const legacyResult = ref<LegacyInspectionResult | null>(null);
const legacyError = ref<string | null>(null);
const legacyNotice = ref('');
const legacyCopies = ref<LegacyCopySummary[]>([]);
const openCopy = ref<LegacyCopy | null>(null);
const legacyBusy = ref(false);
const copiesError = ref('');
const checkedDir = ref('');
let generation = 0, listTicket = 0, disposed = false;
const canImport = computed(() => !props.readOnly && !legacyBusy.value && !inspectingLegacy.value &&
  !!legacyResult.value?.source_sha256 && /^[a-f0-9]{64}$/i.test(legacyResult.value.source_sha256) &&
  ['ready_for_read_only_copy','read_only_lossy_warning'].includes(legacyResult.value.status) &&
  checkedDir.value === legacyDirPath.value.trim());
onBeforeUnmount(() => { disposed = true; ++generation; ++listTicket; });

function priorState(state: string) {
  return ({unverified:'未核实',unbound:'未绑定审阅',invalid:'旧回执失效',machine_pass_claim_waiting_review:'旧机检通过，待主审',historical_delivery:'历史已交付'} as Record<string,string>)[state] ?? '未识别的历史声明';
}
function formatName(value:string){return value==='legacy_v3'?'专用 V3':value==='legacy_course'?'通用旧课':'旧课';}
function validCopy(copy: LegacyCopySummary) {
  return copy?.status === 'imported_read_only_copy' && !!copy.project_id && !!copy.title &&
    /^[a-f0-9]{64}$/i.test(copy.source_sha256) && typeof copy.can_fork === 'boolean' &&
    Number.isSafeInteger(copy.page_count) && copy.page_count >= 0 &&
    Number.isSafeInteger(copy.unit_count) && copy.unit_count >= 0 &&
    (!copy.can_fork || (copy.unit_count > 0 && copy.page_count > 0 && typeof copy.pptx_sha256 === 'string' && /^[a-f0-9]{64}$/i.test(copy.pptx_sha256)));
}
async function refreshLegacy() {
  if (!isTauriRuntime()) return;
  const ticket = ++listTicket;
  copiesError.value = '';
  try {
    const reply = await listLegacyCopies();
    if (disposed || ticket !== listTicket) return;
    if (!reply.ok) throw Error(reply.error.message);
    if (!Array.isArray(reply.data) || reply.data.some(copy => !validCopy(copy))) throw Error('旧课只读副本清单未通过验证。');
    legacyCopies.value = reply.data;
  } catch(e) { if (!disposed && ticket === listTicket) copiesError.value = e instanceof Error ? e.message : '无法读取旧课只读副本。'; }
}
onMounted(() => void refreshLegacy());

async function saveLegacyCopy() {
  if (!canImport.value || !legacyResult.value?.source_sha256) return;
  const dir = checkedDir.value, sha = legacyResult.value.source_sha256, ticket = generation;
  legacyBusy.value = true;
  legacyError.value = null;
  try {
    const reply = await importLegacyProject(dir,sha);
    if (disposed || ticket !== generation) return;
    if (!reply.ok) throw Error(reply.error.message);
    if (!validCopy(reply.data) || reply.data.source_sha256 !== sha) throw Error('未收到本次检查目录的只读副本回执。');
    legacyCopies.value = [reply.data,...legacyCopies.value.filter(x => x.project_id !== reply.data.project_id)];
    legacyNotice.value = '已保存独立的只读副本，旧目录保持不变；不包含审核、配音授权或成片放行。';
    legacyResult.value = null;
    checkedDir.value = '';
    await refreshLegacy();
  } catch(e) { if (!disposed && ticket === generation) legacyError.value = e instanceof Error ? e.message : '保存未获确认。'; }
  finally { legacyBusy.value = false; }
}

async function viewLegacyCopy(copy: LegacyCopySummary) {
  if (legacyBusy.value) return;
  const ticket = generation;
  legacyBusy.value = true;
  copiesError.value = '';
  openCopy.value = null;
  try {
    const res = await openLegacyCopy(copy.project_id);
    if (disposed || ticket !== generation) return;
    if (!res.ok) throw Error(res.error.message);
    const c = res.data;
    if (!validCopy(c) || c.project_id !== copy.project_id || c.source_sha256 !== copy.source_sha256 ||
        !Array.isArray(c.units) || c.units.length > c.unit_count || (c.can_fork && c.units.length !== c.unit_count) || !Array.isArray(c.warnings) ||
        c.units.some(u => typeof u.id !== 'string' || !u.id || typeof u.narration !== 'string' ||
          !Number.isSafeInteger(u.page) || u.page < 1 || u.page > c.page_count) ||
        new Set(c.units.map(u=>u.id)).size !== c.units.length) throw Error('只读副本内容不属于当前选择。');
    openCopy.value = c;
  } catch(e) { if (!disposed && ticket === generation) copiesError.value = e instanceof Error ? e.message : '读取旧课失败。'; }
  finally { legacyBusy.value = false; }
}

async function forkSelectedCopy() {
  const copy = openCopy.value;
  if (!copy?.can_fork || props.readOnly || legacyBusy.value || !copy.unit_count || !copy.units.length) return;
  const ticket = generation;
  legacyBusy.value = true;
  copiesError.value = '';
  try {
    const res = await forkLegacyCopy(copy.project_id,copy.source_sha256);
    if (disposed || ticket !== generation || openCopy.value !== copy) return;
    if (!res.ok) throw Error(res.error.message);
    const p = res.data;
    if (!p?.id || p.id === copy.project_id || p.source_sha !== copy.pptx_sha256 || !Number.isSafeInteger(p.active_rev) || p.active_rev < 1 || p.archived_at ||
        (res.revision !== null && res.revision !== p.active_rev) || (res.draft_seq !== null && (!Number.isSafeInteger(res.draft_seq) || res.draft_seq < 1))) throw Error('未收到新编辑项目的有效回执。');
    legacyNotice.value = '已创建编辑副本，请重新绑定原课件并核对讲稿；原只读副本仍保留。';
    emit('resume',p);
  } catch(e) { if (!disposed && ticket === generation) copiesError.value = e instanceof Error ? e.message : '创建编辑副本未获确认。'; }
  finally { legacyBusy.value = false; }
}

const filtered = computed(() => {
  const q = query.value.trim().toLowerCase();
  return props.projects.filter((p) => {
    if (!showArchived.value && p.archived_at) return false;
    if (!q) return true;
    return p.title.toLowerCase().includes(q);
  });
});

async function chooseLegacyFolder() {
  if (!desktop || legacyBusy.value || inspectingLegacy.value) return;
  const ticket=++generation;
  legacyBusy.value=true;
  legacyDirPath.value=legacyDisplayName.value=checkedDir.value='';
  legacyResult.value=null;
  legacyError.value=null;
  legacyNotice.value='';
  try {
    const res=await pickLegacyFolder();
    if(disposed || ticket!==generation)return;
    if(!res.ok) {
      if(res.error.code==='CANCELLED')return;
      throw Error(res.error.message);
    }
    if (!res.data?.dir_path && !res.data?.display_name) return; // native cancellation
    if(typeof res.data.dir_path!=='string' || !res.data.dir_path || typeof res.data.display_name!=='string' ||
       !res.data.display_name || /[\\/]/.test(res.data.display_name))throw Error('目录选择未取得有效的本机授权。');
    legacyDirPath.value=res.data.dir_path;
    legacyDisplayName.value=res.data.display_name;
  }catch(e){if(!disposed&&ticket===generation)legacyError.value=e instanceof Error?e.message:'无法选择旧课目录。';}
  finally{if(ticket===generation)legacyBusy.value=false;}
}
async function handleInspectLegacy() {
  const dir = legacyDirPath.value.trim();
  if (!dir || inspectingLegacy.value || legacyBusy.value) return;
  const ticket = ++generation;
  inspectingLegacy.value = true;
  legacyResult.value = null;
  legacyError.value = null;
  legacyNotice.value = '';
  checkedDir.value = '';
  try {
    const res = await inspectLegacyProject(dir);
    if (disposed || ticket !== generation) return;
    if (!res.ok) throw Error(res.error.message);
    if (!['ready_for_read_only_copy','read_only_lossy_warning','unrecognized'].includes(res.data.status) ||
        !Number.isSafeInteger(res.data.unit_count) || !Number.isSafeInteger(res.data.page_count)) throw Error('检查回执格式无效。');
    legacyResult.value = res.data;
    checkedDir.value = dir;
  } catch(e) { if (!disposed && ticket === generation) legacyError.value = e instanceof Error ? e.message : '无法检查旧目录。'; }
  finally { if (ticket === generation) inspectingLegacy.value = false; }
}
</script>

<template>
  <section class="library-view studio-page" aria-labelledby="lib-heading">
    <div class="lib-head">
      <h1 id="lib-heading" class="step-title">项目库与旧课迁移</h1>
      <div class="lib-controls">
        <input v-model="query" type="search" class="search" aria-label="搜索课程标题" placeholder="搜索课程标题…" />
        <label class="chk">
          <input v-model="showArchived" type="checkbox" />
          <span>显示已归档</span>
        </label>
      </div>
    </div>

    <div class="legacy-panel studio-panel">
      <div class="legacy-row">
        <span class="legacy-label">旧版 / V3 课程目录（只读白名单核验）</span>
        <div class="legacy-input-group">
          <span v-if="legacyDisplayName" class="legacy-input selected-folder">{{ legacyDisplayName }}</span>
          <span v-else class="legacy-input meta">{{ desktop ? '尚未选择目录' : 'browser_preview：请在桌面端选择旧课目录' }}</span>
          <button type="button" class="btn-secondary" :disabled="!desktop || legacyBusy || inspectingLegacy" @click="chooseLegacyFolder()">选择旧课目录</button>
          <button type="button" class="btn-secondary" :disabled="!legacyDirPath || inspectingLegacy || legacyBusy" @click="handleInspectLegacy()">{{ inspectingLegacy ? '检查中…' : '只读检查旧目录' }}</button>
        </div>
      </div>
      <div v-if="legacyResult" class="legacy-result">
        <span class="status-pill demo">{{ formatName(legacyResult.format) }} · {{ legacyResult.status === 'unrecognized' ? '未识别' : legacyResult.status === 'read_only_lossy_warning' ? '可保存有缺口的只读副本' : '可保存只读副本' }}</span>
        <span class="meta">{{ legacyResult.title }}：{{ legacyResult.explanation }} · {{ legacyResult.page_count }} 页 / {{ legacyResult.unit_count }} 段</span>
        <p class="meta">仅检查目录，尚未创建任何项目或副本。保存后独立保留可识别内容，不迁移审核、音色或成片授权。</p>
        <span v-if="legacyResult.receipt_state" class="meta">旧回执状态：{{ priorState(legacyResult.receipt_state) }}（历史声明，不代表当前审核）</span>
        <span v-if="legacyResult.pptx_sha256" class="meta">已识别原课件指纹（独立于旧目录指纹）：{{ legacyResult.pptx_sha256 }}</span>
        <button v-if="canImport" type="button" class="btn-primary" @click="saveLegacyCopy()">确认保存只读副本</button>
      </div>
      <div v-if="legacyError" class="legacy-result" role="alert">
        <span class="status-pill warn">{{ legacyError }}</span>
      </div>
    </div>

    <section class="studio-panel legacy-copies" aria-labelledby="legacy-copies-title">
      <h2 id="legacy-copies-title">旧课只读副本</h2>
      <p class="meta">保存的独立迁移记录；不会冒充普通项目或已核对课程。</p>
      <p v-if="legacyNotice" class="meta" role="status">{{ legacyNotice }}</p>
      <p v-if="copiesError" class="legacy-result" role="alert">{{ copiesError }}</p>
      <p v-if="!legacyCopies.length" class="meta">暂无已保存的只读副本。</p>
      <ul v-else class="list">
        <li v-for="copy in legacyCopies" :key="copy.project_id" class="row">
          <div class="info"><strong>{{ copy.title }}</strong><span class="meta">{{ formatName(copy.format) }} · {{ copy.page_count }} 页 / {{ copy.unit_count }} 段 · 只读</span></div>
          <button class="btn-secondary" type="button" :disabled="legacyBusy" @click="viewLegacyCopy(copy)">查看只读副本</button>
        </li>
      </ul>
      <div v-if="openCopy" class="legacy-copy-reader">
        <header class="row"><div><strong>{{ openCopy.title }}</strong><p class="meta">只读讲稿 · 未继承历史审核或配音授权</p></div>
          <button type="button" class="btn-secondary" :disabled="legacyBusy" @click="openCopy = null">关闭副本</button></header>
        <p v-if="openCopy.receipt_state" class="meta">旧回执：{{ priorState(openCopy.receipt_state) }}（仅历史声明）</p>
        <p v-for="warning in openCopy.warnings" :key="warning" class="meta">{{ warning }}</p>
        <p v-if="!openCopy.units.length" class="meta">未提取到可显示的讲稿，不能创建完整编辑项目。</p>
        <ol v-else class="copy-units">
          <li v-for="unit in openCopy.units" :key="unit.id"><strong>第 {{ unit.page }} 页 · {{ unit.title || unit.id }}</strong><p>{{ unit.narration }}</p></li>
        </ol>
        <p class="meta">创建编辑副本保留原只读副本，进入五步流程后必须重新绑定原课件、核对讲稿及授权录音。</p>
        <button v-if="openCopy.can_fork" class="btn-primary" type="button" :disabled="legacyBusy || readOnly || !openCopy.units.length" @click="forkSelectedCopy()">创建独立编辑副本</button>
        <p v-else class="meta">此格式或内容不支持完整可编辑迁移，保持只读。</p>
      </div>
    </section>

    <p v-if="archiveNotice" role="status" class="meta">{{ archiveNotice }}</p>
    <div v-if="openError" class="legacy-result" role="alert">{{ openError }}</div>
    <div v-if="filtered.length === 0" class="empty studio-panel">{{ query.trim() ? '没有符合条件的课程。' : '没有可显示的课程。可勾选「显示已归档」查找历史项目。' }}</div>

    <ul v-else class="list studio-panel">
      <li v-for="proj in filtered" :key="proj.id" class="row">
        <div class="info">
          <strong>{{ proj.title }} <small v-if="proj.archived_at" class="archive-badge">已归档</small></strong>
          <span class="meta tabular-nums">
            Rev {{ proj.active_rev }} · 更新于 {{ proj.updated_at.slice(0, 16) }}
          </span>
        </div>
        <div class="row-actions">
          <button v-if="!proj.archived_at" type="button" class="btn-secondary" :disabled="opening" @click="emit('resume', proj)">打开</button>
          <button type="button" class="btn-secondary" :disabled="opening || readOnly"
            :title="readOnly ? '当前项目库只读' : proj.archived_at ? '恢复到最近项目' : '仅从最近项目移出，不删除文件'"
            @click="emit('changeArchive', proj, !proj.archived_at)">{{ proj.archived_at ? '恢复' : '归档' }}</button>
        </div>
      </li>
    </ul>
  </section>
</template>

<style scoped>
.library-view { --studio-page-max: 1280px; display: grid; align-content: start; }
.lib-head { display: flex; justify-content: space-between; flex-wrap: wrap; align-items: center; gap: 12px 16px; }
.step-title { margin: 0; font-size: var(--text-step); line-height: 1.3; }
.lib-controls, .legacy-input-group { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
.search { min-width: 0; min-height: 42px; padding: 6px 12px; border-radius: var(--radius-input); border: 1px solid var(--border-subtle); background: var(--surface-panel); }
.legacy-panel, .legacy-copies, .legacy-copy-reader { display: grid; gap: 8px; }
.legacy-copies h2{margin:0;font-size:var(--text-heading);}
.legacy-copy-reader{border-top:1px solid var(--border-subtle);padding-top:12px;}
.copy-units{max-height:320px;overflow:auto;margin:0;padding:8px 24px;overflow-wrap:anywhere;}
.copy-units p{white-space:pre-wrap;margin:4px 0 12px;}
.legacy-row { display: grid; gap: 8px; }
.legacy-label { font-size: 14px; font-weight: 600; }
.legacy-input { flex: 1 1 240px; }
.selected-folder{padding:8px 12px;background:var(--surface-chrome);border-radius:var(--radius-input);overflow-wrap:anywhere;}
.legacy-result { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 8px; overflow-wrap: anywhere; }
.legacy-result[role="alert"] { color: var(--status-warn); }
.chk { display: inline-flex; align-items: center; gap: 6px; font-size: var(--text-aux); }
.empty { color: var(--text-secondary); border-style: dashed; }
.list { list-style: none; margin: 0; padding: 6px 16px; }
.row { display: flex; align-items: center; justify-content: space-between; gap: 8px 12px; padding: 12px 0; }
.row + .row { border-top: 1px solid var(--border-subtle); }
.row-actions { display: flex; gap: 8px; flex-shrink: 0; }
.archive-badge { color: var(--text-secondary); font-size: var(--text-aux); font-weight: 500; }
.info, .meta { min-width: 0; overflow-wrap: anywhere; }
.info { display: grid; gap: 4px; }
.meta { font-size: var(--text-aux); color: var(--text-secondary); }
@media (max-width: 560px) {
  .lib-controls, .lib-controls .search { width: 100%; }
  .legacy-input-group > button { margin-inline-start: auto; }
}
</style>
