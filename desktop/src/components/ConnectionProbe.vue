<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { local, type Answer, type Quote } from '../ipc/modelDispatch';
import { isTauriRuntime } from '../ipc/client';
const editor=useEditorStore(), session=useImportSessionStore();
const price=ref({max_context:0,input_cents_per_million:0,output_cents_per_million:0,effective_date:'',image_cents_each:null});
const q=ref<Quote|null>(null), busy=ref(false), notice=ref(''); let epoch=0, active='';
const enabled=computed(()=>isTauriRuntime()&&!session.offlineMode && !session.demoMode && session.scriptSource!=='local_notes' && session.hasApiKey && !session.keyPending &&
  !!editor.projectId && !editor.readOnly && editor.draftSeq>0 && !editor.hasUnsavedChanges);
const payload=computed(()=>({project:editor.projectId,revision:editor.activeRevision,seq:editor.draftSeq,source_sha:session.deckSha256,
 provider:session.scriptSource,base_url:session.modelBaseUrl,model:session.modelName,budget_usd_cents:Math.round(session.budgetUsd*100),max_calls:session.maxCalls,price:price.value}));
function invalidate(){epoch++;const id=active||q.value?.ticket;active='';q.value=null;busy.value=false;notice.value='';
 if(id)void local('model_drop_ticket',{ticket:id}).catch(()=>{});}
watch([enabled,payload],invalidate,{deep:true,flush:'sync'});onBeforeUnmount(invalidate);
async function preview(){
 if(!enabled.value||busy.value)return;invalidate();const n=epoch;busy.value=true;
 try{const quote=await local<Quote>('model_prepare_probe',payload.value);
  if(n!==epoch){if(quote.ticket)void local('model_drop_ticket',{ticket:quote.ticket}).catch(()=>{});return;}
  q.value=quote;
 }catch(e){if(n===epoch) notice.value=e instanceof Error?e.message:'无法预览。';}finally{if(n===epoch)busy.value=false;}
}
async function send(){
 const quote=q.value;if(!enabled.value||busy.value||!quote?.ticket)return;const n=epoch;busy.value=true;active=quote.ticket;q.value=null;
 try{const a=await local<Answer>('model_dispatch',{ticket:active,retry_unknown:false});
 if(n===epoch)notice.value='已收到固定测试标记。'+(a.actual_cents===null?'服务未报告用量，按预留金额记账。':'本次估算 USD '+(a.actual_cents/100).toFixed(2)+'。');
 }catch(e){if(n===epoch)notice.value=(e instanceof Error?e.message:'未确认连通。')+' 不会自动重试。';}
 finally{if(n===epoch){busy.value=false;active='';void session.loadReceipts(editor.projectId);}}
}
</script>
<template>
 <details class="probe"><summary>测试模型连接（可选，可能计费）</summary>
  <p>只发送固定文本 <code>Reply with exactly STUDIO_OK.</code>，不发送课件、讲稿或图片。使用当前课程预算，需先保存项目。</p>
  <fieldset :disabled="!enabled||busy"><legend>填写服务商费率上限</legend>
   <label>费率日期<input type="date" v-model="price.effective_date"></label>
   <label>最大上下文（token）<input type="number" min="2048" v-model.number="price.max_context"></label>
   <label>输入（美分/百万 token）<input type="number" min="1" v-model.number="price.input_cents_per_million"></label>
   <label>输出（美分/百万 token）<input type="number" min="1" v-model.number="price.output_cents_per_million"></label>
  </fieldset>
  <button type="button" class="btn-secondary" :disabled="!enabled||busy" @click="preview">先预览测试费用</button>
  <div v-if="q"><p>{{session.modelBaseUrl}} · {{session.modelName}}；本次最多预留 USD {{(q.worst_cents/100).toFixed(2)}}，已用或预留 USD {{(q.already_cents/100).toFixed(2)}}。</p>
  <button type="button" class="btn-secondary" @click="send">确认发送一次测试</button></div>
  <button v-if="q||busy" type="button" class="btn-ghost" @click="invalidate">取消</button>
  <p v-if="notice" role="status">{{notice}}</p>
 </details>
</template>
<style scoped>.probe p{color:var(--text-secondary);margin:.65rem 0}.probe label{display:grid;gap:.25rem}.probe fieldset{display:grid;grid-template-columns:repeat(auto-fit,minmax(12em,1fr));gap:.5rem;margin:1em 0}.probe input{max-width:100%}</style>
