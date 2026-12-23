<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { editions, groups, validateEdition, teachingUnitId, type TeachingProposal, type Edition, type Group, type Adoption, type Box } from '../ipc/teachingPlan';
import TeachingMark from './TeachingMark.vue';

const props=defineProps<{teaching:TeachingProposal; requestId:string; stale?:boolean}>();
const editor=useEditorStore(),session=useImportSessionStore();
const edits=ref<Edition[]>([]), checks=ref<Record<number,string>>({}), feedback=ref(''), stamp=ref<Adoption>();
const catalog=computed(()=>groups(props.teaching));
const names={lecture:'讲解',question:'互动题',answer:'讲评',summary:'小结'};
const markNames={underline:'下划线',circle:'圈画',bracket:'括号',check:'对勾'};
const fields:Record<string,string>={title:'标题',body:'正文',notes:'备注'};
watch(()=>[props.requestId,props.teaching] as const,()=>{
  edits.value=editions(props.teaching);checks.value={};feedback.value='';
  stamp.value={project:editor.projectId,revision:editor.activeRevision,request:props.requestId,source:session.deckSha256};
},{immediate:true,flush:'sync'});
const blocked=computed(()=>props.stale||editor.readOnly||editor.saveState==='conflict'||!editor.projectId||editor.projectId!==stamp.value?.project||editor.activeRevision!==stamp.value?.revision||session.deckSha256!==stamp.value?.source);
function accepted(group:Group){return group.indices.every(i=>editor.units.some(u=>u.id===teachingUnitId(props.requestId,i)));}
function sig(g:Group){return JSON.stringify(g.indices.map(i=>edits.value[i]));}
function checked(g:Group){return checks.value[g.key]===sig(g);}
function approve(g:Group){if(checked(g))delete checks.value[g.key];else checks.value[g.key]=sig(g);}
function sources(g:Group){const keys=new Set(g.indices.flatMap(i=>props.teaching.units[i]!.core_keys));return props.teaching.core_items.filter(c=>keys.has(c.key));}
function notes(g:Group){return props.teaching.review_notes.filter(n=>n.unit_index!==null&&g.indices.includes(n.unit_index));}
function image(page:number){const slide=session.slides.find(s=>s.page===page);return !slide?.missingImage&&slide?.imageDataUrl?.startsWith('data:image/png;base64,')&&session.slideImages[page]?slide.imageDataUrl:'';}
function box(i:number, page:number,v:Box|null){const e=edits.value[i]!;e.box=v;e.imageHash=v?session.slideImages[page]??null:null;}
function chooseMark(i:number,enabled:boolean){const e=edits.value[i]!;e.useMark=enabled;if(enabled)e.useBoard=false;}
function chooseBoard(i:number,enabled:boolean){const e=edits.value[i]!;e.useBoard=enabled;if(enabled)e.useMark=false;}
function accept(g:Group){if(blocked.value||!checked(g)||accepted(g)||!stamp.value)return;try{
    editor.adoptTeachingGroup(stamp.value,props.teaching,g.key,edits.value); feedback.value='已加入本页讲稿末尾，原稿未替换；新增内容仍待审核。';
  }catch(e){feedback.value=e instanceof Error?e.message:'未写入讲稿。';}}
function undo(g:Group){if(!stamp.value||editor.readOnly)return;try{editor.undoTeachingGroup(stamp.value,g.key);delete checks.value[g.key];feedback.value='已撤销本组，保留其他改动。';}catch(e){feedback.value=e instanceof Error?e.message:'无法撤销。';}}
</script>
<template>
 <section class="teaching-plan" aria-label="教学建议审阅">
  <header><div><h3>教学建议</h3><p>{{teaching.chapters.length}} 个建议章节 · {{catalog.length}} 组候选 · {{teaching.gaps.length}} 处材料缺口</p></div></header>
  <p v-if="stale" class="warning">此建议的依据已变，只可对照，不再写入。</p>
  <details v-if="teaching.chapters.length" class="outline"><summary>查看建议章节</summary><ol><li v-for="c in teaching.chapters" :key="c.key">{{c.title}}</li></ol><p>分章仅供参考。单组采纳保留已有章节和讲稿。</p></details>
  <div v-if="teaching.gaps.length" class="gap"><strong>请补材料或人工核对</strong><p v-for="gap in teaching.gaps" :key="gap.page">第 {{gap.page}} 页 · {{gap.reason}}</p></div>
  <p v-for="(n,idx) in teaching.review_notes.filter(x=>x.unit_index===null)" :key="idx" class="warning">第 {{n.page}} 页 · {{n.message}}</p>
  <details v-for="g in catalog" :key="requestId+':'+g.key" class="group">
   <summary><span>第 {{teaching.units[g.key]!.page}} 页 · {{names[teaching.units[g.key]!.kind]}}</span><span class="sub">{{teaching.chapters.find(c=>c.key===teaching.units[g.key]!.chapter)?.title}}</span><span class="state">{{accepted(g)?'已加入讲稿':'待核对'}}</span></summary>
   <div class="contents"><div class="evidence"><strong>依据原句</strong><div v-for="c in sources(g)" :key="c.key"><span>第 {{c.page}} 页 · {{fields[c.source_id.split('_').at(-1)!]||c.source_id}} · {{c.text}}</span><blockquote>{{c.quote}}</blockquote></div></div>
    <p v-for="(n,j) in notes(g)" :key="j" class="warning">{{n.message}}</p>
    <fieldset :disabled="!!blocked||accepted(g)"><legend>校订候选</legend>
     <template v-for="i in g.indices" :key="i">
      <label class="field">{{names[teaching.units[i]!.kind]}}旁白<textarea v-model="edits[i]!.narration" maxlength="2000" rows="3"/></label>
      <template v-if="teaching.units[i]!.kind==='question'">
       <label class="field">建议题题干<input v-model="edits[i]!.question" maxlength="2000"></label>
       <label v-for="(_,k) in edits[i]!.options" :key="k" class="field">选项 {{k+1}}<input v-model="edits[i]!.options[k]" maxlength="2000"></label>
       <label class="field">讲评时揭示的答案<select v-model="edits[i]!.answer"><option value="" disabled>请选择</option><option v-for="(opt,k) in edits[i]!.options" :key="k" :value="opt">{{opt}}</option></select></label>
       <label class="field">讲评小结<input v-model="edits[i]!.takeaway" maxlength="2000"></label>
       <label class="field">思考留白（秒）<input v-model.number="edits[i]!.thinkSeconds" type="number" min="0" max="120"></label>
      </template>
      <template v-if="edits[i]!.mark"><label class="choice"><input type="checkbox" :checked="edits[i]!.useMark" @change="chooseMark(i,($event.target as HTMLInputElement).checked)">加入圈画：{{edits[i]!.mark!.target}}</label>
       <template v-if="edits[i]!.useMark">
        <label class="field">标注目标<input v-model="edits[i]!.mark!.target" maxlength="160"></label><label class="field">圈画触发词<input v-model="edits[i]!.mark!.anchor" maxlength="160"></label>
        <label class="field">笔形<select v-model="edits[i]!.mark!.kind"><option v-for="(name,k) in markNames" :key="k" :value="k">{{name}}</option></select></label>
        <TeachingMark v-if="image(teaching.units[i]!.page)" :image="image(teaching.units[i]!.page)" :page="teaching.units[i]!.page" :value="edits[i]!.box" @change="box(i,teaching.units[i]!.page,$event)"/><p v-else class="warning">没有本页可核对的原图。请补充原图，或取消圈画只采纳旁白。</p>
       </template>
      </template>
      <template v-if="edits[i]!.board"><label class="choice"><input type="checkbox" :checked="edits[i]!.useBoard" @change="chooseBoard(i,($event.target as HTMLInputElement).checked)">加入逐笔板书：{{edits[i]!.board!.title}}</label>
       <template v-if="edits[i]!.useBoard"><label class="field">板书标题<input v-model="edits[i]!.board!.title" maxlength="120"></label>
        <div v-for="(item,k) in edits[i]!.board!.items" :key="k" class="board-item"><label class="field">短语 {{k+1}}<input v-model="item.text" maxlength="12"></label><label class="field">讲稿触发词<input v-model="item.anchor" maxlength="160"></label></div>
        <small>最终笔顺和时间由制作时校验。</small>
       </template>
      </template>
     </template>
     <p v-if="validateEdition(teaching,g,edits)" class="warning">{{validateEdition(teaching,g,edits)}}</p>
     <label class="choice"><input type="checkbox" :checked="checked(g)" @change="approve(g)">我已对照本组原句与修改内容</label>
     <button type="button" class="btn-secondary" :disabled="!checked(g)||!!validateEdition(teaching,g,edits)" @click="accept(g)">{{g.indices.length===2?'成对加入问题和讲评':'加入本页讲稿'}}</button>
    </fieldset>
    <button v-if="stamp&&accepted(g)&&editor.canUndoTeachingGroup(stamp,g.key)" type="button" class="btn-ghost" :disabled="editor.readOnly" @click="undo(g)">撤销本组采纳</button>
   </div>
  </details>
  <p v-if="feedback" role="status">{{feedback}}</p>
 </section>
</template>
<style scoped>
.teaching-plan{margin-top:12px;color:var(--text-primary);font-size:var(--text-aux);line-height:1.5;overflow-wrap:anywhere}.teaching-plan h3,.teaching-plan p{margin:4px 0}.teaching-plan header,.evidence,.gap{padding:8px 12px}.teaching-plan header p,.sub,.outline p{color:var(--text-secondary)}.teaching-plan details{margin:6px 0}.teaching-plan summary{cursor:pointer;padding:8px 10px}.group{border:1px solid var(--border-subtle);border-radius:var(--radius-input)}.group summary span+span{margin-left:8px}.state{font-weight:500;color:var(--accent-primary)}.contents{padding:4px 12px 12px}.warning,.gap{color:var(--status-warn);background:var(--status-warn-bg);border-radius:4px;padding:4px 8px}.evidence{border-left:2px solid var(--accent-border);background:var(--surface-chrome)}.evidence span,.evidence strong{display:block}.evidence blockquote{margin:2px 0 8px}.teaching-plan .contents fieldset{display:grid;gap:8px;border:none;margin:8px 0 0;padding:0;min-width:0}.field{display:grid;gap:3px}.teaching-plan .field input,.teaching-plan .field textarea,.teaching-plan .field select{max-width:none;width:100%;min-width:0}.choice{display:flex;gap:6px;align-items:center}.board-item{display:grid;grid-template-columns:1fr 1fr;gap:8px}.contents button{justify-self:start}
</style>
