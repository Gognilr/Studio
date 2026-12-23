<script setup lang="ts">
import { computed, onBeforeUnmount, ref } from 'vue';
import { forkProjectRevision, rebindProjectSource, type OpenProjectResult, type ProductionLock } from '../../ipc/client';
import { useEditorStore } from '../../stores/editor';
import { useImportSessionStore } from '../../stores/session';
import { useProductionStore } from '../../stores/production';
const editor = useEditorStore(), session = useImportSessionStore(), prod = useProductionStore();
const props = defineProps<{ storeReadOnly?: boolean }>();
const emit = defineEmits<{ restore: [data:OpenProjectResult,seq:number]; busy:[value:boolean] }>();
const busy = ref(false), error = ref(''), confirmFork = ref(false);
const input = ref<HTMLInputElement|null>(null);
let generation = 0;
onBeforeUnmount(()=>{ ++generation; emit('busy',false); });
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
      <button v-if="session.sourceMissing" class="btn-secondary" type="button" :disabled="!mayRebind" @click="input?.click()">重绑原课件</button>
      <button class="btn-secondary" type="button" :disabled="!allowed" @click="confirmFork = !confirmFork">创建新版本</button>
    </div>
    <div v-if="confirmFork" class="confirm-row">
      <span>复制当前已保存讲稿至新版本，保留旧版本和旧产物，不迁移审核与音色授权。</span>
      <button class="btn-ghost" type="button" @click="confirmFork=false">取消</button>
      <button class="btn-primary" type="button" :disabled="!allowed" @click="operate('fork')">确认复制到新版本</button>
    </div>
    <p v-if="busy" role="status">正在等待本机版本操作回执…</p>
    <p v-if="error" role="alert">{{ error }}</p>
  </div>
</template>
<style scoped>
.version-actions{display:flex;align-items:center;justify-content:space-between;gap:8px 16px;flex-wrap:wrap;padding:8px 18px;border-bottom:1px solid var(--border-subtle);background:var(--surface-panel);font-size:var(--text-aux);}
.version-context,.actions,.confirm-row{display:flex;align-items:center;flex-wrap:wrap;gap:8px 12px;min-width:0;}
.version-context{color:var(--text-secondary);flex:1 1 240px;}
.confirm-row{flex:1 1 100%;padding:5px 0;}
.version-actions p{margin:0;flex:1 1 100%;overflow-wrap:anywhere;}
.version-actions p[role=alert]{color:var(--status-block);}
</style>
