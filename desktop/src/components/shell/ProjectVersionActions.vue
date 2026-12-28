<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { recoverDeliveryHistory, forkProjectRevision, rebindProjectSource, fetchProjectDeliveryHistory, type OpenProjectResult, type ProductionLock, type ProjectDeliveryHistoryEntry } from '../../ipc/client';
import { useEditorStore } from '../../stores/editor';
import { useImportSessionStore } from '../../stores/session';
import { useProductionStore } from '../../stores/production';
const editor = useEditorStore(), session = useImportSessionStore(), prod = useProductionStore();
const props = defineProps<{ storeReadOnly?: boolean }>();
const emit = defineEmits<{ restore: [data:OpenProjectResult,seq:number]; busy:[value:boolean] }>();
const busy = ref(false), error = ref(''), confirmFork = ref(false);
const input = ref<HTMLInputElement|null>(null);
let generation = 0;
const historyOpen = ref(false), historyBusy = ref(false), historyError = ref('');
const historyRows = ref<ProjectDeliveryHistoryEntry[]>([]);
let historyTicket = 0;
const historyScope = computed(()=>!editor.hasUnsavedChanges && !session.demoMode && editor.projectId && editor.activeRevision>0 && editor.draftSeq>0
  ? JSON.stringify([editor.projectId,editor.activeRevision,editor.draftSeq]) : '');
function clearHistory() {++historyTicket;historyOpen.value=false;historyBusy.value=false;historyError.value='';historyRows.value=[];}
watch(historyScope,clearHistory,{flush:'sync'});
onBeforeUnmount(()=>{ ++generation; clearHistory(); emit('busy',false); });

function validRelativePath(path:string) {
  return typeof path==='string' && path.length>0 && !/^[\\/]|^[A-Za-z][A-Za-z0-9+.-]*:/.test(path) &&
    !path.split(/[\\/]/).some(part=>part==='..'||part==='.') && !/[\u0000-\u001f]/.test(path);
}
async function toggleHistory() {
  if(historyOpen.value){clearHistory();return;}
  if(!historyScope.value)return;
  const ticket=++historyTicket,scope=historyScope.value;
  historyOpen.value=historyBusy.value=true;
  historyError.value='';
  historyRows.value=[];
  const lock={project_id:editor.projectId,base_revision:editor.activeRevision,draft_seq:editor.draftSeq};
  const current=()=>ticket===historyTicket&&scope===historyScope.value&&historyOpen.value;
  try{
    const res=await fetchProjectDeliveryHistory(lock);
    if(!current())return;
    if(!res.ok)throw Error(res.error.message);
    if(res.revision!==lock.base_revision||res.draft_seq!==lock.draft_seq||!Array.isArray(res.data)||
       res.data.some(row=>typeof row.delivered_at!=='string'||!Number.isFinite(Date.parse(row.delivered_at))||
       !Number.isSafeInteger(row.version)||row.version<1||!Number.isSafeInteger(row.seq)||row.seq<1||
       !validRelativePath(row.delivery_name)||!Array.isArray(row.files)||!row.files.length||row.files.some(path=>!validRelativePath(path))))
      throw Error('未取得当前项目有效的本机导出历史。');
    historyRows.value=res.data;
  }catch(e){if(current())historyError.value=e instanceof Error?e.message:'无法读取本机导出历史。';}
  finally{if(current())historyBusy.value=false;}
}
async function recoverHistory(){
  if(!historyScope.value || historyBusy.value || props.storeReadOnly)return;
  const scope=historyScope.value,ticket=++historyTicket,lock={project_id:editor.projectId,base_revision:editor.activeRevision,draft_seq:editor.draftSeq};
  historyBusy.value=true;historyError.value='';
  try{
    const r=await recoverDeliveryHistory(lock);if(scope!==historyScope.value||ticket!==historyTicket)return;
    if(!r.ok||r.data!==true||r.revision!==lock.base_revision||r.draft_seq!==lock.draft_seq)throw Error(r.ok?'未确认历史登记。':r.error.message);
    historyOpen.value=false;await toggleHistory();
  }catch(e){if(scope===historyScope.value&&ticket===historyTicket)historyError.value=e instanceof Error?e.message:'未确认历史登记。';}
  finally{if(scope===historyScope.value&&ticket===historyTicket)historyBusy.value=false;}
}
const allowed = computed(()=>!props.storeReadOnly && !busy.value && !session.demoMode && !!editor.projectId &&
  editor.activeRevision > 0 && editor.draftSeq > 0 && !editor.hasUnsavedChanges && !prod.isActiveJob);
const mayRebind = computed(()=>allowed.value && session.sourceMissing && !editor.readOnly);
function setBusy(value:boolean) {busy.value=value;emit('busy',value);}
function lockCurrent(lock:ProductionLock, stamp:number) {
  return generation===stamp && editor.projectId===lock.project_id && editor.activeRevision===lock.base_revision &&
    editor.draftSeq===lock.draft_seq && !editor.hasUnsavedChanges && !prod.isActiveJob;
}
function encode(buffer:ArrayBuffer) {
  const bytes=new Uint8Array(buffer);
  let str='';
  for(let i=0;i<bytes.length;i+=0x8000)str+=String.fromCharCode(...bytes.subarray(i,i+0x8000));
  return btoa(str);
}
async function operate(mode:'rebind'|'fork', file?:File) {
  if (!allowed.value || (mode==='rebind' && (!mayRebind.value || !file)) || (mode==='fork' && !confirmFork.value)) return;
  if (mode==='rebind' && file && (!/\.pptx$/i.test(file.name) || !file.size || file.size>200*1024*1024)) {
    error.value='请选择不超过 200 MiB 的原始 PPTX。';
    return;
  }
  const stamp=++generation, source=session.deckSha256;
  const lock={project_id:editor.projectId,base_revision:editor.activeRevision,draft_seq:editor.draftSeq};
  const before=editor.units.map(u=>[u.id,u.page,u.chapter,u.narration,u.tts_input ?? '']);
  const pageCount=session.slides.length;
  setBusy(true);error.value='';confirmFork.value=false;
  try {
    let res;
    if(mode==='rebind' && file){
      const bytes=await file.arrayBuffer();
      if(!lockCurrent(lock,stamp))return;
      res=await rebindProjectSource(lock,{file_name:file.name,bytes_base64:encode(bytes),expected_source_sha256:source});
    } else res=await forkProjectRevision(lock);
    if (!lockCurrent(lock,stamp)) {
      if(stamp===generation)error.value='当前项目已改变，未替换当前编辑。请保存并从项目库重新核对。';
      return;
    }
    if(!res.ok)throw Error(res.error.message);
    const d=res.data, rev=res.revision, seq=res.draft_seq;
    if(!rev || !seq || !Number.isSafeInteger(rev) || !Number.isSafeInteger(seq) || seq<1 ||
        d.project.id!==lock.project_id || d.project.active_rev!==rev ||
        d.project.source_sha!==source || d.draft.source_sha256!==source ||
        d.draft.page_count!==pageCount ||
        JSON.stringify(d.draft.units.map(u=>[u.id,u.page,u.chapter,u.narration,u.tts_input??'']))!==JSON.stringify(before) ||
        d.read_only || !d.workspace || d.workspace.reviewed_ids.length || d.workspace.speaker_id || d.workspace.speaker_rev ||
        (mode==='fork' ? rev<=lock.base_revision : rev!==lock.base_revision || seq<lock.draft_seq ||
          !d.deck || d.deck.snapshot.sha256!==source || d.deck.page_count!==pageCount)) throw Error('版本操作未取得保留原讲稿且清除旧审核/音色的有效回执。当前编辑未替换。');
    setBusy(false);
    emit('restore',d,seq);
  } catch(e) {if(stamp===generation)error.value=e instanceof Error ? e.message : '本机版本操作未获确认。'; }
  finally {if(stamp===generation)setBusy(false);}
}
function onFile(e:Event) {
  const target=e.target as HTMLInputElement;
  const file=target.files?.[0];
  target.value='';
  if(file)void operate('rebind',file);
}
</script>
<template>
  <div v-if="editor.projectId && !session.demoMode" class="version-actions" aria-label="已保存课程版本操作">
    <div class="version-context">
      <span>当前版本 R{{ editor.activeRevision }} · 草稿 #{{ editor.draftSeq }}</span>
      <span v-if="editor.hasUnsavedChanges">请等待当前讲稿保存完成</span>
      <span v-if="session.sourceMissing">原课件缺失；重绑必须使用同一原稿，讲稿保留。</span>
    </div>
    <div class="actions">
      <input ref="input" type="file" accept=".pptx,application/vnd.openxmlformats-officedocument.presentationml.presentation" hidden aria-label="选择原课件PPTX" @change="onFile" />
      <button v-if="session.sourceMissing" class="btn-secondary version-btn" type="button" :disabled="!mayRebind" @click="input?.click()">重绑原课件</button>
      <button class="btn-secondary version-btn" type="button" :disabled="!allowed" @click="confirmFork = !confirmFork">创建新版本</button>
      <button class="btn-secondary version-btn" type="button" :disabled="!historyScope" :aria-expanded="historyOpen" @click="toggleHistory()">{{ historyOpen ? '收起导出历史' : '查看导出历史' }}</button>
    </div>
    <div v-if="confirmFork" class="confirm-row">
      <span>复制当前已保存讲稿至新版本，保留旧版本和旧产物，不迁移审核与音色授权。</span>
      <button class="btn-ghost version-btn" type="button" @click="confirmFork=false">取消</button>
      <button class="btn-primary version-btn" type="button" :disabled="!allowed" @click="operate('fork')">确认复制到新版本</button>
    </div>
    <section v-if="historyOpen" class="delivery-history" aria-label="本机导出历史">
      <strong>本机导出历史</strong>
      <button type="button" class="btn-secondary version-btn" :disabled="historyBusy || props.storeReadOnly" @click="recoverHistory">核对已写出的交付包并补记（不重写文件）</button>
      <p class="history-note">历史交付不代表当前版本已经审核，也不会迁移授权。</p>
      <p v-if="historyBusy" role="status">正在读取本机导出记录…</p>
      <p v-else-if="historyError" role="alert">{{ historyError }}</p>
      <p v-else-if="!historyRows.length">暂无本机导出历史。以后成功导出的记录将在此显示。</p>
      <ul v-else>
        <li v-for="(row,i) in historyRows" :key="i">
          <strong>{{ row.delivery_name }}</strong>
          <span class="history-note">{{ row.delivered_at }} · R{{ row.version }} / 草稿 #{{ row.seq }}</span>
          <span>{{ row.files.join('、') }}</span>
        </li>
      </ul>
    </section>
    <p v-if="busy" role="status">正在等待本机版本操作回执…</p>
    <p v-if="error" role="alert">{{ error }}</p>
  </div>
</template>
<style scoped>
.version-actions{display:flex;align-items:center;justify-content:space-between;gap:6px 12px;flex-wrap:wrap;min-height:34px;padding:3px var(--window-gutter);border-bottom:1px solid var(--border-subtle);background:var(--surface-track);font-size:12px;}
.version-context,.actions,.confirm-row{display:flex;align-items:center;flex-wrap:wrap;gap:6px 8px;min-width:0;}
.version-context{color:var(--text-secondary);flex:1 1 220px;line-height:1.3;}
.version-btn{min-height:26px;height:26px;padding:0 10px;font-size:12px;border-radius:7px;}
.confirm-row{flex:1 1 100%;padding:3px 0;}
.delivery-history{flex:1 1 100%;display:grid;gap:6px;padding:8px 0;border-top:1px solid var(--border-subtle);min-width:0;}
.delivery-history ul{list-style:none;margin:0;padding:0;max-height:180px;overflow:auto;display:grid;gap:4px;}
.delivery-history li{display:grid;gap:4px;overflow-wrap:anywhere;border-bottom:1px solid var(--border-subtle);padding:6px 0;}
.history-note{color:var(--text-secondary);}
.version-actions p{margin:0;flex:1 1 100%;overflow-wrap:anywhere;}
.version-actions p[role=alert]{color:var(--status-block);}
</style>
