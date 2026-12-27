<script setup lang="ts">
import {computed, reactive, ref, nextTick, watch, onMounted, onBeforeUnmount} from 'vue';
import type {ProjectSummary} from '../../ipc/types';
import {getActivePinia} from 'pinia';
import {useStudioStore} from '../../stores/studio';
const props=defineProps<{rows:ProjectSummary[];library?:boolean;busy?:boolean;readOnly?:boolean}>();
const emit=defineEmits<{open:[p:ProjectSummary];archive:[p:ProjectSummary,flag:boolean]}>();
const state=getActivePinia()?useStudioStore().listView[props.library?'library':'home']:reactive({query:'',archived:false,selected:'',top:0,restore:false});
const list=ref<HTMLElement|null>(null);
const filtered=computed(()=>props.rows.filter(p=>(state.archived || !p.archived_at) && p.title.toLocaleLowerCase().includes(state.query.trim().toLocaleLowerCase())));
const stage:Record<string,string>={intake:'导入课件',script:'编排讲稿',sample:'预览样片',produce:'制作全课',review:'检查交付',delivered:'历史交付'};
function open(p:ProjectSummary){state.selected=p.id;state.top=list.value?.scrollTop||0;state.restore=true;emit('open',p)}
let returning = false;
async function restorePosition() {
  await nextTick();
  if (!list.value || !returning || props.busy) return;
  const button = Array.from(list.value.querySelectorAll<HTMLButtonElement>('[data-open]')).find(el=>el.dataset.open===state.selected);
  const focused = document.activeElement;
  if (!button || (focused && focused !== document.body && focused !== button)) return;
  list.value.scrollTop=state.top;
  button.focus({preventScroll:true});
}
onMounted(async()=>{returning = state.restore;state.restore=false;await nextTick();if(list.value)list.value.scrollTop=state.top;await restorePosition()});
// Opening places a row first in memory; the authoritative reload may move it back.
// A moved DOM node loses keyboard focus. Restore only if no other control received focus.
watch(()=>[props.rows,props.busy],()=>{void restorePosition()},{flush:'post'});
onBeforeUnmount(()=>{if(list.value)state.top=list.value.scrollTop});
</script>
<template><section class="resume-section" :aria-label="library?'项目列表':'最近项目'">
<div class="table-head"><h2>{{library?'全部项目':'最近项目'}} <small>{{rows.filter(p=>!p.archived_at).length}} 个活动项目<span v-if="library"> · {{rows.filter(p=>p.archived_at).length}} 个归档</span></small></h2>
<input v-if="library || rows.length>6 || state.query" v-model="state.query" class="resume-search search" type="search" aria-label="筛选课程标题" placeholder="筛选课程标题" />
<label v-if="library" class="chk"><input type="checkbox" v-model="state.archived" /> 显示已归档</label></div>
<p v-if="!filtered.length" class="empty" role="status">{{state.query?'没有符合条件的课程。':'没有可显示的课程。'}} <button v-if="state.query" class="btn-ghost" @click="state.query=''">清空筛选</button></p>
<ul ref="list" class="resume-list"><li v-for="p in filtered" :key="p.id" class="resume-row row" :class="{selected:state.selected===p.id}">
<div class="info"><strong :title="p.title">{{p.title}}</strong><span class="meta">版本 {{p.active_rev}} · {{stage[p.last_step] || '待核对'}} · {{p.updated_at.slice(0,16).replace('T',' ')}}</span></div><small v-if="p.archived_at" class="archive-badge">已归档</small>
<div class="row-actions"><button v-if="!p.archived_at" :data-open="p.id" class="btn-secondary" :disabled="busy" @click="open(p)">{{library?'打开':'继续'}}</button>
<button v-if="library" type="button" class="btn-ghost" :disabled="busy || readOnly" :title="readOnly?'当前项目库只读':undefined" @click="emit('archive',p,!p.archived_at)">{{p.archived_at?'恢复':'归档'}}</button></div></li></ul>
</section></template>
<style scoped>
.resume-section{background:var(--surface-panel);border:1px solid var(--border-subtle);border-radius:8px;min-width:0;padding:12px 16px}
.table-head,.row,.row-actions,.chk{display:flex;align-items:center;gap:8px}.table-head{flex-wrap:wrap}.table-head h2{margin:0 auto 0 0;font-size:16px}.table-head small,.meta{color:var(--text-muted);font-size:12px;font-weight:400}
.resume-list{margin:8px 0 0;padding:0;list-style:none;max-height:52vh;overflow:auto;scrollbar-gutter:stable}.row{border-top:1px solid var(--border-subtle);padding:8px 4px}.row.selected{background:var(--surface-active-cue)}.info{display:grid;min-width:0;flex:1}.info strong{overflow:hidden;white-space:nowrap;text-overflow:ellipsis}.row-actions{flex:none}.resume-search{border:1px solid var(--border-control);border-radius:4px;max-width:100%;padding:4px 8px}.empty{color:var(--text-secondary)}
</style>
