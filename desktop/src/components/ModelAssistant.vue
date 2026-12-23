<script setup lang="ts">
import { computed,onBeforeUnmount,ref,watch } from 'vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { prepare,local,cropForPreview,type Crop,type Quote,type Answer,type Rates,type Suggestion } from '../ipc/modelDispatch';
import type { ScopeDraft } from '../ipc/scope';
const session=useImportSessionStore(),editor=useEditorStore();
const rates=ref<Rates>({max_context:0,input_cents_per_million:0,output_cents_per_million:0,effective_date:'',image_cents_each:null});
const crop=ref<Crop>({left:0,top:0,width:50,height:50});
const quote=ref<Quote|null>(null),snapshot=ref<ScopeDraft|null>(null),answer=ref<Answer|null>(null),busy=ref(false),notice=ref('');
const target=ref<Record<number,string>>({});const applied=ref<Record<number,string>>({});
const money=(n:number)=>(n/100).toFixed(2);
const selected=computed(()=>session.scopeDraft?.pages.filter(p=>p.image!==null||p.text!==null)??[]);
const fromPage=ref(1), toPage=ref(Math.min(24,session.parsedPages||24));
const includeFields=ref([true,true,true]);
const inWindow=(n:number)=>n>=fromPage.value&&n<=toPage.value;
const pictureCount=computed(()=>selected.value.filter(p=>inWindow(p.page)&&p.image!==null).length);
const titles:Record<string,string>={title:'标题',body:'正文',notes:'备注',image:'裁切图片，需人工核实'};
let epoch=0,dead=false; let baseUnits=new Map<string,string>();
function discard(){
  epoch++;
  if(quote.value)void local('model_drop_ticket',{ticket:quote.value.ticket}).catch(()=>{});
  quote.value=null;snapshot.value=null;answer.value=null;applied.value={};target.value={};busy.value=false;
}
watch(()=>[session.scopeDraft,session.lastScopeSha,session.hasApiKey,editor.projectId,editor.activeRevision,
  session.requiresCloudAuth,editor.readOnly,JSON.stringify(rates.value),JSON.stringify(crop.value),fromPage.value,toPage.value,includeFields.value.join()],()=>{discard();notice.value='';},{flush:'sync'});
watch(()=>[editor.contentVersion,editor.draftSeq],()=>{
  if (!answer.value) {discard();notice.value='';}
},{flush:'sync'});
onBeforeUnmount(()=>{dead=true;discard();});
async function preview(){
  if(busy.value)return;
  if(!session.hasApiKey||session.requiresCloudAuth){notice.value='请先在课件设置保存 Key 并确认材料范围。';return;}
  if(editor.hasUnsavedChanges || !editor.projectId){
    if(!await editor.saveCurrentDraft()){notice.value='请先成功保存本机讲稿。';return;}
  }
  const raw=session.scopeDraft;if(!raw||raw.demo||editor.readOnly||session.offlineMode)return;
  if(!Number.isInteger(fromPage.value)||!Number.isInteger(toPage.value)||fromPage.value<1||toPage.value>raw.pages.length||fromPage.value>toPage.value||toPage.value-fromPage.value>=24) {
    notice.value='请选择当前课件内连续的 1 至 24 页；长课可逐窗处理。';return;
  }
  discard();const ticket=epoch;busy.value=true;notice.value='';
  const current=()=>!dead&&ticket===epoch;
  try{
    const pages:ScopeDraft['pages']=[];
    for(const p of raw.pages){
      if(!inWindow(p.page)){pages.push({page:p.page,text:null,image:null});continue;}
      const text=p.text&&includeFields.value.some(Boolean)?p.text.map((t,i)=>includeFields.value[i]?t:''):null;
      pages.push({page:p.page,text,image:p.image?await cropForPreview(p.image,crop.value):null});if(!current())return;
    }
    const draft={...raw,pages};const q=await prepare(draft,{project:editor.projectId,revision:editor.activeRevision,seq:editor.draftSeq},rates.value,current);
    if(!current()){void local('model_drop_ticket',{ticket:q.ticket}).catch(()=>{});return;}
    snapshot.value=draft;quote.value=q;
  }catch(e){if(current())notice.value=e instanceof Error?e.message:'预览失败。';}
  finally{if(current())busy.value=false;}
}
async function send(){
  if(busy.value||!quote.value||!snapshot.value||session.requiresCloudAuth||editor.readOnly||session.offlineMode)return;
  baseUnits=new Map(editor.units.map(u=>[u.id,u.narration]));
  const q=quote.value,ticket=epoch;quote.value=null;busy.value=true;notice.value='';
  try{
    const a=await local<Answer>('model_dispatch',{ticket:q.ticket});
    if(ticket!==epoch||dead)return;
    answer.value=a;for(const s of a.pages)target.value[s.page]=editor.units.find(u=>u.page===s.page&&!u.locked)?.id??'';
    notice.value=a.actual_cents===null?'用量未知，按预留金额计入课程上限。':'已收到建议；讲稿仍未改动。';
  }catch(e){if(ticket===epoch&&!dead)notice.value=e instanceof Error?e.message:'发送失败，不会自动重试。';}
  finally{if(ticket===epoch&&!dead)busy.value=false;}
}
function stage(s:Suggestion){
  const u=editor.units.find(x=>x.id===target.value[s.page]&&x.page===s.page);
  if(!u||u.locked||editor.readOnly||!answer.value)return;
  if(baseUnits.get(u.id)!==u.narration){notice.value='该段在发送后已变更，保留当前稿，不装入旧建议。';return;}
  u.ai_suggestion={narration:s.narration,reason:`第 ${s.page} 页 · ${titles[s.source]}「${s.quote||'无可核实文字'}」 · ${s.outline}`,
    base_text:u.narration,source_ref:`${answer.value.request_id}:P${s.page}`};
  editor.selectUnit(u.id);applied.value[s.page]=u.id;
}
</script>
<template>
 <details class="assist"><summary>模型备课与逐页稿</summary>
  <p>先核对范围和费用，再单独确认发送。没有 Key 可照常用本机稿。</p>
  <fieldset :disabled="busy"><legend>从已经确认的材料中再缩小范围</legend>
   <label>起始页<input v-model.number="fromPage" type="number" min="1" :max="session.parsedPages"></label>
   <label>结束页<input v-model.number="toPage" type="number" min="1" :max="session.parsedPages"></label>
   <label v-for="(field,i) in ['标题','正文','备注']" :key="field"><span><input v-model="includeFields[i]" type="checkbox"> {{field}}</span></label>
  </fieldset>
  <fieldset class="model-rates" :disabled="busy"><legend>本次模型费率上限（按服务商公布值）</legend>
   <label>费率日期<input v-model="rates.effective_date" type="date"></label>
   <label>模型最大上下文（token）<input v-model.number="rates.max_context" type="number" min="2048"></label>
   <label>输入（美分/百万 token）<input v-model.number="rates.input_cents_per_million" type="number" min="1"></label>
   <label>输出（美分/百万 token）<input v-model.number="rates.output_cents_per_million" type="number" min="1"></label>
   <template v-if="pictureCount"><label>图片额外上限（美分/张）<input v-model.number="rates.image_cents_each" type="number" min="1"></label>
    <label v-for="(_,k) in crop" :key="k">{{ {left:'左',top:'上',width:'宽',height:'高'}[k] }}（%）<input v-model.number="crop[k]" type="number" min="0" max="100"></label>
   </template>
  </fieldset>
  <button type="button" class="btn-secondary" :disabled="busy||editor.readOnly" @click="preview">预览本次发送与费用</button>
  <div v-if="quote&&snapshot" class="summary">
   <strong>{{snapshot.provider}} · {{snapshot.model}}</strong><p>{{snapshot.baseUrl}} · 不自动重试 · 授权五分钟有效</p>
   <p>本次最多保留 USD {{money(quote.worst_cents)}}；本课累计已用/预留 USD {{money(quote.already_cents)}}，已调用 {{quote.calls_used}} 次。</p>
   <p>附加内容：{{ [snapshot.audience,snapshot.teachingStyle,snapshot.requirements,snapshot.glossary].filter(Boolean).join('；') }}</p>
   <details v-for="p in snapshot.pages.filter(x=>x.text!==null||x.image!==null)" :key="p.page" :open="!!p.image">
    <summary>第 {{p.page}} 页 · {{p.text?'文字备注':''}} {{p.image?'裁切图片':''}}</summary>
    <p v-for="(v,i) in p.text||[]" :key="i">{{v}}</p><img v-if="p.image" :src="p.image" :alt="'第 '+p.page+' 页实际外发区域'">
   </details>
   <button class="btn-primary" type="button" @click="send">确认发送一次（可能计费）</button>
   <button class="btn-ghost" type="button" @click="discard">撤回</button>
  </div>
  <p v-if="notice" role="status">{{notice}}</p>
  <article v-for="s in answer?.pages||[]" :key="s.page">
   <strong>第 {{s.page}} 页 · {{s.outline}}</strong><p>来源：{{titles[s.source]}} {{s.quote}}</p>
   <p v-if="s.visual_note">图像提示（待核）：{{s.visual_note}}</p><p>候选讲稿：{{s.narration}}</p>
   <select v-model="target[s.page]" :aria-label="'第 '+s.page+' 页目标语段'"><option v-for="u in editor.units.filter(x=>x.page===s.page&&!x.locked)" :key="u.id" :value="u.id">{{u.narration}}</option></select>
   <button type="button" class="btn-secondary" :disabled="!target[s.page]||!!applied[s.page]" @click="stage(s)">送入语段对照（不改原稿）</button>
  </article>
 </details>
</template>
<style scoped>
.assist{padding:8px 12px;background:var(--surface-panel);border:1px solid var(--border-subtle);border-radius:8px;overflow:auto;max-height:48vh;flex:none}.assist summary{cursor:pointer}.assist fieldset{display:flex;flex-wrap:wrap;gap:6px 12px}.assist label{display:grid;font-size:12px}.assist input{max-width:12em}.assist img{max-width:100%;max-height:180px}.assist article,.summary{margin-top:8px;padding:8px;border-top:1px solid var(--border-subtle)}.assist p{white-space:pre-wrap;overflow-wrap:anywhere}
</style>
