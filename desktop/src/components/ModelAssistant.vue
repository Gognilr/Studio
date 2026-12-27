<script setup lang="ts">
import { computed,onBeforeUnmount,ref,watch } from 'vue';
import TeachingPlan from './TeachingPlan.vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { prepare,local,cropForPreview,type Crop,type Quote,type Answer,type Rates,type Suggestion,type ReviewUnit,type ReviewIssue } from '../ipc/modelDispatch';
import {windows,contextHash,redact} from '../ipc/windowPlan';
import type { ScopeDraft } from '../ipc/scope';
const props=defineProps<{area?:'intake'|'review'}>();
const session=useImportSessionStore(),editor=useEditorStore();
const rates=ref<Rates>({max_context:0,input_cents_per_million:0,output_cents_per_million:0,effective_date:'',image_cents_each:null});
const redactText=ref(''),includeImages=ref(true),visionCap=ref(false),maskOn=ref(false);const mask=ref<Crop>({left:0,top:0,width:15,height:15});
const crop=ref<Crop>({left:0,top:0,width:50,height:50});
type WindowItem={scope:ScopeDraft;quote:Quote;pages:number[];reviewUnits:ReviewUnit[];answer?:Answer};
const batch=ref<WindowItem[]>([]),busy=ref(false),notice=ref(''),active=ref(''),done=ref(0);
const planKind=ref(props.area==='review'?'course_review':'course_draft'),long=ref(false),perWindow=ref(4),retry=ref(false);
const first=computed(()=>batch.value[0]);
const missing=computed(()=>batch.value.filter(w=>!w.answer));
const total=computed(()=>missing.value.reduce((n,w)=>n+w.quote.worst_cents,0));
const results=computed(()=>batch.value.flatMap(w=>w.answer?[w.answer]:[]));
const entries=computed(()=>results.value.flatMap(a=>a.pages.map(s=>({a,s}))));
const budgetExceeded=computed(()=>Boolean(batch.value[0]&&(total.value+batch.value[0].quote.already_cents>Math.round(batch.value[0].scope.budgetUsd*100)||missing.value.length+batch.value[0].quote.calls_used>batch.value[0].scope.maxCalls)));

const target=ref<Record<number,string>>({});const applied=ref<Record<number,string>>({});
const money=(n:number)=>(n/100).toFixed(2);
const selected=computed(()=>session.scopeDraft?.pages.filter(p=>p.image!==null||p.text!==null)??[]);
const fromPage=ref(1), toPage=ref(Math.min(24,session.parsedPages||24));
const includeFields=ref([true,true,true]);
const inWindow=(n:number)=>n>=fromPage.value&&n<=toPage.value;
const pictureCount=computed(()=>selected.value.filter(p=>inWindow(p.page)&&p.image!==null).length);
const titles:Record<string,string>={title:'标题',body:'正文',notes:'备注',image:'裁切图片，需人工核实'};
let epoch=0,dead=false; let baseUnits=new Map<string,string>();let originalUnits=new Map<string,{page:number;locked:boolean;narration:string}>();
function teachingStale(w:WindowItem){
 const pages=new Set(w.pages.flatMap(p=>[p-1,p,p+1]));
 for(const [id,old] of originalUnits)if(pages.has(old.page)){
  const u=editor.units.find(x=>x.id===id);
  if(!u||u.page!==old.page||u.narration!==old.narration||u.locked!==old.locked)return true;
 }
 return editor.units.some(u=>pages.has(u.page)&&!originalUnits.has(u.id)&&!results.value.some(a=>u.model_source===a.request_id+':P'+u.page));
}
const overview=computed(()=>batch.value.flatMap(w=>(w.answer?.teaching?.chapters??[]).map(ch=>{
 const pages=w.answer!.teaching!.units.filter(u=>u.chapter===ch.key).map(u=>u.page);
 return {title:ch.title,start:Math.min(...(pages.length?pages:w.pages)),end:Math.max(...(pages.length?pages:w.pages))};
})));

function discard(){
  epoch++;
  const ids=new Set([...batch.value.map(w=>w.quote.ticket),active.value].filter(Boolean));
  for(const ticket of ids)void local('model_drop_ticket',{ticket}).catch(()=>{});
  batch.value=[];active.value='';done.value=0;retry.value=false;applied.value={};target.value={};busy.value=false;

}
watch(()=>[session.scopeDraft,session.lastScopeSha,session.hasApiKey,editor.projectId,editor.activeRevision,
  session.requiresCloudAuth,editor.readOnly,JSON.stringify(rates.value),JSON.stringify(crop.value),fromPage.value,toPage.value,includeFields.value.join(),planKind.value,long.value,perWindow.value,redactText.value,includeImages.value,visionCap.value,maskOn.value,JSON.stringify(mask.value)],()=>{discard();notice.value='';},{flush:'sync'});
watch(()=>[editor.contentVersion,editor.draftSeq],()=>{
  if (!results.value.length || busy.value || missing.value.length) {discard();notice.value='';}
},{flush:'sync'});
onBeforeUnmount(()=>{dead=true;discard();});
async function preview(){
  if(busy.value)return;
  if(!session.hasApiKey||session.requiresCloudAuth){notice.value='请先在课件设置保存 Key 并确认材料范围。';return;}
  if(editor.hasUnsavedChanges || !editor.projectId){
    if(!await editor.saveCurrentDraft()){notice.value='请先成功保存本机讲稿。';return;}
  }
  const raw=session.scopeDraft;if(!raw||raw.demo||editor.readOnly||session.offlineMode)return;
  if(!long.value&&toPage.value-fromPage.value>=24){notice.value='单窗最多 24 页，或勾选长课分窗。';return;}
  discard();const n=epoch;busy.value=true;notice.value='';baseUnits=new Map(editor.units.map(u=>[u.id,u.narration]));originalUnits=new Map(editor.units.map(u=>[u.id,{page:u.page,locked:u.locked,narration:u.narration}]));
  const fresh=()=>!dead&&n===epoch;
  const staged:WindowItem[]=[];
  try{
    if(pictureCount.value&&includeImages.value&&!visionCap.value)throw Error('未确认此模型能看图，请改为仅文字，或先确认其视觉能力。');
    const words=redactText.value.split(/[\n；;]/).map(s=>s.trim()).filter(Boolean);
    if(words.length>32||words.some(w=>w.length>128))throw Error('最多遮盖 32 个词，每词不超过 128 字。');
    const filtered={...raw,pages:raw.pages.map(p=>({...p,image:includeImages.value?p.image:null,text:p.text&&includeFields.value.some(Boolean)?p.text.map((t,i)=>includeFields.value[i]?redact(t,words)!:''):null}))};
    const ranges=windows(filtered,fromPage.value,toPage.value,long.value?perWindow.value:24);
    if(ranges.length>100) throw Error('本次超过 100 个页窗，请缩小范围。');
    for(const range of ranges){
      const pages:ScopeDraft['pages']=[];
      for(const p of filtered.pages){
        if(!range.includes(p.page)){pages.push({page:p.page,text:null,image:null});continue;}
        pages.push({...p,image:p.image?await cropForPreview(p.image,crop.value,maskOn.value?mask.value:undefined):null});if(!fresh())throw Error('范围已经改变。');
      }
      const scope={...raw,pages,audience:redact(raw.audience,words)!,teachingStyle:redact(raw.teachingStyle,words)!,requirements:redact(raw.requirements,words)!,glossary:redact(raw.glossary,words)!};
      const reviewUnits=planKind.value==='course_review'?editor.units.filter(u=>range.includes(u.page)&&pages[u.page-1]?.text&&u.narration.trim()).map(u=>({id:u.id,page:u.page,narration:redact(u.narration,words)!})):[];
      if(planKind.value==='course_review'&&!reviewUnits.length)throw Error('二次审稿需要已勾选文字且有讲稿的页。');
      const q=await prepare(scope,{project:editor.projectId,revision:editor.activeRevision,seq:editor.draftSeq},rates.value,fresh,await contextHash(range,editor.units),planKind.value,reviewUnits);
      staged.push({scope,quote:q,pages:range,reviewUnits,answer:q.cached??undefined});if(!fresh())throw Error('范围已经改变。');
    }
    batch.value=staged;for(const w of staged)if(w.answer)targets(w.answer);
    if(staged.every(w=>w.answer))notice.value='本次页窗均从本机恢复，没有新模型调用。';
  }catch(e){
    for(const w of staged)if(w.quote.ticket)void local('model_drop_ticket',{ticket:w.quote.ticket}).catch(()=>{});
    if(fresh())notice.value=e instanceof Error?e.message:'预览失败。';
  }finally{if(fresh())busy.value=false;}
}
async function requoteMissing(){
 if(busy.value||!missing.value.length||session.requiresCloudAuth||session.offlineMode||editor.readOnly)return;
 const n=epoch;busy.value=true;retry.value=false;
 try{
  for(const w of [...missing.value]){
    if(w.quote.ticket)await local('model_drop_ticket',{ticket:w.quote.ticket});
    if(n!==epoch||dead)return;
    w.quote.ticket='';
    const next=await prepare(w.scope,{project:editor.projectId,revision:editor.activeRevision,seq:editor.draftSeq},rates.value,()=>n===epoch&&!dead,await contextHash(w.pages,editor.units),planKind.value,w.reviewUnits);
    if(n!==epoch||dead){if(next.ticket)await local('model_drop_ticket',{ticket:next.ticket});return;}
    w.quote=next;if(next.cached){w.answer=next.cached;targets(next.cached);}
  }
  notice.value='仅重新核对缺失页窗，没有发送；请核对新费用后决定。';
 }catch(e){if(n===epoch)notice.value=e instanceof Error?e.message:'重新报价失败，未发送。';}
 finally{if(n===epoch)busy.value=false;}
}
function targets(a:Answer){for(const s of a.pages)target.value[s.page]=editor.units.find(u=>u.page===s.page&&!u.locked)?.id??'';}
async function send(){
  if(busy.value||!missing.value.length||budgetExceeded.value||session.requiresCloudAuth||editor.readOnly||session.offlineMode)return;
  if(missing.value.some(w=>w.quote.prior_status)&&!retry.value){notice.value='有未结清或失败的上次尝试，请先确认是否允许重试。';return;}
  const n=epoch;busy.value=true;notice.value='';done.value=0;
  try{
   for(const w of [...missing.value]){
    active.value=w.quote.ticket;
    const a=await local<Answer>('model_dispatch',{ticket:active.value,retry_unknown:!!w.quote.prior_status&&retry.value});
    if(n!==epoch||dead)return;
    w.answer=a;targets(a);done.value++;active.value='';
   }
   notice.value=results.value.some(a=>a.actual_cents===null)?'用量未知，按预留金额计入课程上限。':'已收到建议；讲稿仍未改动。';
  }catch(e){if(n===epoch&&!dead){notice.value=(e instanceof Error?e.message:'发送失败。')+' 已完成页窗保存在本机，请重新预览，仅继续缺失页窗。';for(const w of missing.value){if(w.quote.ticket)void local('model_drop_ticket',{ticket:w.quote.ticket}).catch(()=>{});w.quote.ticket='';}}}
  finally{if(n===epoch&&!dead){busy.value=false;active.value='';}}
}
function stop(){
 epoch++;const id=active.value;
 for(const w of missing.value){if(w.quote.ticket)void local('model_drop_ticket',{ticket:w.quote.ticket}).catch(()=>{});w.quote.ticket='';}
 busy.value=false;active.value='';retry.value=false;
 notice.value=id?'已请求中止。正在发送的页窗是否送达、如何计费待核；尚未开始的后续页窗未发送。':'已停止，未开始的后续页窗未发送。';
}
function stageIssue(i:ReviewIssue,a:Answer){
 const u=editor.units.find(u=>u.id===i.unit_key&&u.page===i.page);
 if(!u||editor.readOnly||u.locked||baseUnits.get(u.id)!==u.narration){notice.value='锁定或已变化的讲稿仅可对照。';return;}
 u.ai_suggestion={narration:i.suggestion,reason:i.issue+'；来源：'+i.quote,base_text:u.narration,source_ref:a.request_id+':P'+i.page};editor.selectUnit(u.id);
}
function stage(s:Suggestion,a:Answer){
  const u=editor.units.find(x=>x.id===target.value[s.page]&&x.page===s.page);
  if(!u||u.locked||editor.readOnly||!a)return;
  if(baseUnits.get(u.id)!==u.narration){notice.value='该段在发送后已变更，保留当前稿，不装入旧建议。';return;}
  u.ai_suggestion={narration:s.narration,reason:`第 ${s.page} 页 · ${titles[s.source]}「${s.quote||'无可核实文字'}」 · ${s.outline}`,
    base_text:u.narration,source_ref:`${a.request_id}:P${s.page}`};
  editor.selectUnit(u.id);applied.value[s.page]=u.id;
}
</script>
<template>
 <details class="assist"><summary>模型备课与逐页稿</summary>
  <p>先核对范围和费用，再单独确认发送。没有 Key 可照常用本机稿。</p>
  <fieldset :disabled="busy"><legend>从已经确认的材料中再缩小范围</legend>
   <label>模型任务<select v-model="planKind"><option v-if="area!=='review'" value="course_draft">逐页备课与简稿</option><option v-if="area!=='review'" value="draft_plain">更通俗</option><option v-if="area!=='review'" value="draft_example">加虚构示例</option><option v-if="area!=='review'" value="draft_concise">精简</option><option v-if="area!=='intake'" value="course_review">二次审稿（将额外发送选中页的现行讲稿）</option><option v-if="area!=='review'" value="teaching_plan">课程方案、题卡与画面计划</option></select></label>
   <label><span><input v-model="long" type="checkbox" @change="toPage=long?session.parsedPages:Math.min(24,session.parsedPages)"> 长课分窗并检查已完成项</span></label>
   <label v-if="long">每窗最多页数<input v-model.number="perWindow" type="number" min="1" max="24"></label>
   <label>起始页<input v-model.number="fromPage" type="number" min="1" :max="session.parsedPages"></label>
   <label>结束页<input v-model.number="toPage" type="number" min="1" :max="session.parsedPages"></label>
   <label v-for="(field,i) in ['标题','正文','备注']" :key="field"><span><input v-model="includeFields[i]" type="checkbox"> {{field}}</span></label>
  </fieldset>
  <fieldset :disabled="busy"><legend>发送前排除不必要的信息</legend>
   <label>遮盖指定文字（含备注、附加信息及待审讲稿；每行一个）<textarea v-model="redactText" rows="2" maxlength="4096"></textarea></label>
   <template v-if="pictureCount"><label><span><input type="checkbox" v-model="includeImages"> 包含已选页的裁切图</span></label>
    <label v-if="includeImages"><span><input type="checkbox" v-model="visionCap"> 已确认这个模型支持图片；不确定可取消发送图片</span></label>
    <label v-if="includeImages"><span><input type="checkbox" v-model="maskOn"> 裁切后涂黑一块内容</span></label>
    <template v-if="includeImages&&maskOn"><label v-for="(_,k) in mask" :key="k">遮盖{{ {left:'左',top:'上',width:'宽',height:'高'}[k] }}（%）<input v-model.number="mask[k]" type="number" min="0" max="100"></label></template>
   </template>
  </fieldset>
  <fieldset class="model-rates" :disabled="busy"><legend>本次模型费率上限（按服务商公布值）</legend>
   <label>费率日期<input v-model="rates.effective_date" type="date"></label>
   <label>模型最大上下文（token）<input v-model.number="rates.max_context" type="number" min="2048"></label>
   <label>输入（美分/百万 token）<input v-model.number="rates.input_cents_per_million" type="number" min="1"></label>
   <label>输出（美分/百万 token）<input v-model.number="rates.output_cents_per_million" type="number" min="1"></label>
   <template v-if="pictureCount&&includeImages"><label>图片额外上限（美分/张）<input v-model.number="rates.image_cents_each" type="number" min="1"></label>
    <label v-for="(_,k) in crop" :key="k">{{ {left:'左',top:'上',width:'宽',height:'高'}[k] }}（%）<input v-model.number="crop[k]" type="number" min="0" max="100"></label>
   </template>
  </fieldset>
  <button type="button" class="btn-secondary" :disabled="busy||editor.readOnly" @click="preview">预览本次发送与费用</button>
  <div v-if="first" class="summary">
   <strong>{{first.scope.provider}} · {{first.scope.model}}</strong><p>{{first.scope.baseUrl}} · 仅顺序发送已确认的材料 · 不自动重试</p>
   <p>本次最多保留 USD {{money(total)}}；本课累计已用/预留 USD {{money(first.quote.already_cents)}}，已调用 {{first.quote.calls_used}} 次。</p>
   <p>附加内容：{{ [first.scope.audience,first.scope.teachingStyle,first.scope.requirements,first.scope.glossary].filter(Boolean).join('；') }}</p>
   <details v-for="w in batch" :key="w.pages.join(',')" :open="batch.length===1"><summary>第 {{w.pages[0]}}～{{w.pages[w.pages.length-1]}} 页 · {{w.answer?'已有结果（不重发）':w.quote.prior_status?'上次未成功':'待发送'}}</summary>
    <p v-for="u in w.reviewUnits" :key="u.id">待审讲稿 · 页 {{u.page}} · {{u.id}}：{{u.narration}}</p>
    <details v-for="p in w.scope.pages.filter(x=>x.text!==null||x.image!==null)" :key="p.page" :open="!!p.image">
     <summary>第 {{p.page}} 页 · {{p.text?'文字备注':''}} {{p.image?'裁切图片':''}}</summary>
     <p v-for="(v,i) in p.text||[]" :key="i">{{v}}</p><img v-if="p.image" :src="p.image" :alt="'第 '+p.page+' 页实际外发区域'">
    </details>
   </details>
   <button v-if="missing.some(w=>!w.quote.ticket) && !busy" type="button" @click="requoteMissing">仅重新报价未完成页窗</button>
   <p v-if="budgetExceeded">所选缺失页窗合计超过课程剩余额度或次数，请缩小范围。</p>
   <label v-if="missing.some(w=>w.quote.prior_status)"><input type="checkbox" v-model="retry"> 上次尝试可能已计费。我确认对所选失败页窗重试一次。</label>
   <button v-if="missing.length&&!busy" class="btn-primary" type="button" :disabled="budgetExceeded||missing.some(w=>!w.quote.ticket)" @click="send">{{missing.length===1?'确认发送一次（可能计费）':'确认依次发送 '+missing.length+' 个缺失页窗（可能计费）'}}</button>
   <button v-if="busy&&active" type="button" @click="stop">停止当前请求和后续页窗</button>
   <button v-else class="btn-ghost" type="button" @click="discard">撤回</button>
  </div>
  <p v-if="notice" role="status">{{notice}}</p>
  <details v-if="overview.length&&batch.length>1"><summary>全课建议章节索引（按实际页窗顺序）</summary>
   <ol><li v-for="(ch,i) in overview" :key="i">第 {{ch.start}}～{{ch.end}} 页 · {{ch.title}}</li></ol>
  </details>
  <template v-for="w in batch" :key="w.pages.join(',')">
   <TeachingPlan v-if="w.answer?.teaching" :teaching="w.answer.teaching" :request-id="w.answer.request_id" :stale="teachingStale(w)"/>
  </template>
  <template v-for="a in results" :key="a.request_id">
   <template v-if="a.review"><p v-if="!a.review.length">本次模型未提出问题，仍需人工审稿。</p>
    <article v-for="i in a.review" :key="i.unit_key+i.source_id+i.issue"><strong>第 {{i.page}} 页 · {{i.issue}}</strong><p>{{i.source_id}}：{{i.quote}}</p><p>建议：{{i.suggestion}}</p>
    <button @click="stageIssue(i,a)">送入二次审稿对照（不改原稿）</button></article>
   </template>
  </template>
  <article v-for="{a,s} in entries" :key="a.request_id+':'+s.page">
   <strong>第 {{s.page}} 页 · {{s.outline}}</strong><p>来源：{{titles[s.source]}} {{s.quote}}</p>
   <p v-if="s.visual_note">图像提示（待核）：{{s.visual_note}}</p><p>候选讲稿：{{s.narration}}</p>
   <select v-model="target[s.page]" :aria-label="'第 '+s.page+' 页目标语段'"><option v-for="u in editor.units.filter(x=>x.page===s.page&&!x.locked)" :key="u.id" :value="u.id">{{u.narration}}</option></select>
   <button type="button" class="btn-secondary" :disabled="!target[s.page]||!!applied[s.page]" @click="stage(s,a)">送入语段对照（不改原稿）</button>
  </article>
 </details>
</template>
<style scoped>
.assist{padding:8px 12px;background:var(--surface-panel);border:1px solid var(--border-subtle);border-radius:8px;overflow:auto;max-height:48vh;flex:none}.assist summary{cursor:pointer}.assist fieldset{display:flex;flex-wrap:wrap;gap:6px 12px}.assist label{display:grid;font-size:12px}.assist input{max-width:12em}.assist img{max-width:100%;max-height:180px}.assist article,.summary{margin-top:8px;padding:8px;border-top:1px solid var(--border-subtle)}.assist p{white-space:pre-wrap;overflow-wrap:anywhere}
</style>
