<script setup lang="ts">
import {computed,ref,watch} from 'vue';
import {useEditorStore} from '../stores/editor';
import {useImportSessionStore} from '../stores/session';
defineProps<{expanded?:boolean}>();
const e=useEditorStore(),s=useImportSessionStore();
const course=computed(()=>{void e.contentVersion;return e.buildDraftCoursePayload(s.deckTitle,s.audience,s.deckSha256);});
const selected=computed(()=>e.selectedUnit),chapter=computed(()=>course.value.chapters.find(c=>c.id===selected.value?.chapter));
const tab=ref<'quiz'|'board'|'chapter'>('quiz'),question=ref(''),options=ref(''),answer=ref(''),takeaway=ref(''),qvoice=ref(''),avoice=ref(''),seconds=ref(6),title=ref(''),board=ref(''),lines=ref(''),error=ref(''),status=ref('');
const isPair=computed(()=>['question','answer'].includes(selected.value?.kind??''));const choices=computed(()=>options.value.split(/\r?\n/).map(x=>x.trim()).filter(Boolean));
const readOnly=computed(()=>e.readOnly||selected.value?.locked||e.saveState==='conflict');
watch([()=>selected.value?.id,()=>e.contentVersion],()=>{
 const u=selected.value;if(!u)return;
 const pair=isPair.value?e.units.filter(v=>v.question_id===u.question_id):[];
 const q=pair.find(v=>v.kind==='question'),a=pair.find(v=>v.kind==='answer');
 question.value=q?.card?.question??'';options.value=q?.card?.options.join('\n')??'';answer.value=a?.card?.answer??'';
 takeaway.value=a?.card?.takeaway??'';qvoice.value=q?.narration??'';avoice.value=a?.narration??'';seconds.value=q?q.thinking_ms/1000:6;
 title.value=chapter.value?.title??'';board.value=u.visual?.board?.title??'';lines.value=u.visual?.board?.items.map(i=>i.text+'｜'+(i.anchor??'')).join('\n')??'';
},{immediate:true});
watch(()=>selected.value?.id,()=>{error.value='';});
function run(fn:()=>void,message:string){try{fn();error.value='';status.value=message;}catch(x){status.value='';error.value=x instanceof Error?x.message:'未更改。';}}
function quiz(){const id=selected.value?.id;if(id)run(()=>e.saveManualQuiz(id,{question:question.value,options:choices.value,answer:answer.value,takeaway:takeaway.value,questionVoice:qvoice.value,answerVoice:avoice.value,seconds:seconds.value}),'已写入成对题组。');}
function boardSave(){const id=selected.value?.id;if(id)run(()=>e.saveManualBoard(id,board.value,lines.value.split(/\r?\n/).filter(Boolean).map(l=>{const [text='',anchor='',extra]=l.split('｜');if(extra!==undefined)throw Error('每行只用一次分隔符「｜」。');return {text:text.trim(),anchor:anchor.trim()};})),'本页原句板书已更新。');}
function chapterEdit(op:'split'|'merge'|'rename'){run(()=>e.editChapter(e.selectedPage,op,title.value),'章节已更新。');}
</script>
<template><details v-if="selected" class="inspector" :open="expanded"><summary>教学编排 · 第 {{selected.page}} 页</summary>
 <p v-if="selected.question_id" class="source"><template v-for="c in course.core_items.filter(x=>selected?.core_ids.includes(x.id)&&x.source_id&&x.quote)" :key="c.id">依据 · 第 {{c.page}} 页 · {{c.source_id}}：{{c.quote}} </template></p>
 <nav aria-label="教学工具"><button v-for="tool in (['quiz','board','chapter'] as const)" :key="tool" type="button" class="btn-secondary" :aria-pressed="tab===tool" @click="tab=tool">{{{quiz:'问答',board:'板书',chapter:'分章'}[tool]}}</button></nav>
 <fieldset :disabled="readOnly">
 <template v-if="tab==='quiz'"><legend>{{isPair?'修订本题组':'在原句后创建题组'}}</legend>
 <label>题面<input v-model="question"></label><label>选项（每行一个）<textarea v-model="options" rows="2"/></label>
 <label>正确答案<select v-model="answer"><option value="">请选择</option><option v-for="(o,i) in choices" :key="i" :value="o">{{o}}</option></select></label>
 <label>问题旁白<textarea v-model="qvoice" rows="1"/></label><label>思考秒数<input v-model.number="seconds" type="number" min="0" max="120"></label>
 <label>讲评旁白<textarea v-model="avoice" rows="1"/></label><label>小结（选填）<input v-model="takeaway"></label>
 <button type="button" class="btn-secondary" @click="quiz">保存问题与讲评</button></template>
 <template v-else-if="tab==='board'"><legend>板书绑定当前原句</legend><label>板书标题<input v-model="board"></label>
 <label>每行「短语｜原句唯一触发词」<textarea v-model="lines" rows="3"/></label><button type="button" class="btn-secondary" @click="boardSave">保存板书</button></template>
 <template v-else><legend>从当前页编排章节</legend><ol><li v-for="c in course.chapters" :key="c.id">第 {{course.units.find(u=>u.chapter===c.id)?.page}} 页起 · {{c.title}}</li></ol>
 <label>章节标题<input v-model="title" maxlength="160"></label><div><button type="button" class="btn-secondary" @click="chapterEdit('split')">从本页分章</button>
 <button type="button" class="btn-secondary" @click="chapterEdit('rename')">改本章标题</button>
 <button type="button" class="btn-secondary" @click="chapterEdit('merge')">并入上一章</button></div></template>
 </fieldset><button class="btn-ghost" type="button" :disabled="e.readOnly" @click="run(()=>e.undoTeachingEdit(),'已撤销上次编排。')">撤销上次编排</button>
 <p v-if="error" role="alert">{{error}}</p><p v-if="status" role="status">{{status}}</p>
</details></template>
<style scoped>
.inspector{min-width:0;margin-block:.4rem;border-top:1px solid var(--border-subtle);padding-block:.3rem}.inspector summary{cursor:pointer;font-weight:600}.inspector nav,.inspector fieldset>div{display:flex;gap:4px;flex-wrap:wrap}.inspector fieldset{min-width:0;margin:5px 0;border:0;padding:0;display:grid;gap:5px}.inspector label{display:grid;gap:2px}.inspector input,.inspector textarea,.inspector select{min-width:0;max-width:100%;width:100%;box-sizing:border-box;font:inherit}.inspector [aria-pressed=true]{border-color:var(--accent-primary)}.inspector [role=alert]{color:var(--danger)}
</style>
