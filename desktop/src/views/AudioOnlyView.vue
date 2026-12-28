<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { storeToRefs } from 'pinia';
import { useVoiceDraftStore } from '../stores/voiceDraft';
import { readStandaloneDiagnostic,discardStandaloneDiagnostic,type StandaloneDiagnostic, planStandaloneAudio,type AudioPlanUnit,stageStandaloneAudio,readStandaloneSegment,attestStandaloneSegment,publishStandaloneStage,discardStandaloneStage, type StandaloneStage, type AudioExportReceiptResult } from '../ipc/client';
import { useImportSessionStore } from '../stores/session';

const session = useImportSessionStore();
const draft = useVoiceDraftStore();
const { script: rawScript, glossary: glossaryNote } = storeToRefs(draft);
const confirmDiscard = ref(false);

void draft.open();

function saveShortcut(event: KeyboardEvent) {
  if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== 's' || event.isComposing) return;
  event.preventDefault();
  void draft.flush();
}

function discard() {
  if (!confirmDiscard.value) {
    confirmDiscard.value = true;
  } else if (draft.discardAfterConfirmation()) {
    confirmDiscard.value = false;
    void draft.open();
  }
}

watch([rawScript, glossaryNote, () => draft.error], () => { confirmDiscard.value = false; });
onMounted(()=>window.addEventListener('keydown',saveShortcut));
onBeforeUnmount(()=>window.removeEventListener('keydown',saveShortcut));
const running = computed({get:()=>draft.working,set:(v:boolean)=>{draft.working=v}});
const receipt = ref<AudioExportReceiptResult | null>(null);
const errorMessage = ref<string | null>(null);
const stage=ref<StandaloneStage|null>(null), heard=ref<string[]>([]);
let element:HTMLAudioElement|null=null, playEpoch=0;
const listening=ref(''), finished=ref<{id:string;nonce:string}|null>(null);
function stopListen(){++playEpoch;if(element){element.onended=null;element.onseeking=null;element.onerror=null;element.pause();element.removeAttribute('src');element.load();element=null;}listening.value='';finished.value=null;}
let previous='';
const diagnosticToken=ref(''), diagnostic=ref<StandaloneDiagnostic|null>(null);
let diagnosticClock:ReturnType<typeof setTimeout>|undefined;
function clearDiagnostic(){
  if(diagnosticClock!==undefined){clearTimeout(diagnosticClock);diagnosticClock=undefined;}
  diagnostic.value=null;const token=diagnosticToken.value;diagnosticToken.value='';
  if(token)void discardStandaloneDiagnostic(token).catch(()=>{});
}
async function loadDiagnostic(){
  const token=diagnosticToken.value,n=revision,id=blockedReading.value;
  if(!token||!id||!session.canDeliverVoice||running.value)return;
  try{
    const r=await readStandaloneDiagnostic(token);
    if(n!==revision||token!==diagnosticToken.value||!session.canDeliverVoice)return;
    if(!r.ok){errorMessage.value=r.error.message;return;}
    const x=r.data, row=plan.value.find(u=>u.id===id);
    if(!row||x.id!==id||x.source_key!==row.source_key||x.original!==row.narration||x.reading!==row.tts_input||!x.url.startsWith('data:audio/wav;base64,UklGR')||!Number.isFinite(x.expires_ms)||x.expires_ms<=Date.now()||!/^[0-9a-f]{64}$/.test(x.sha)){clearDiagnostic();errorMessage.value='诊断身份已失效，仍无可导出音频。';return;}
    diagnostic.value=x;
    if(diagnosticClock!==undefined)clearTimeout(diagnosticClock);
    diagnosticClock=setTimeout(clearDiagnostic,Math.min(600000,x.expires_ms-Date.now()));
  }catch{if(n===revision)errorMessage.value='无法加载本次失败诊断。';}
}

function resetStage(keep=false){clearDiagnostic();stopListen();const token=stage.value?.token||previous;previous=keep?token:'';if(token&&!keep)void discardStandaloneStage(token);stage.value=null;heard.value=[];}
async function listen(id:string){
 const current=stage.value;if(!current)return;stopListen();const n=playEpoch;
 const r=await readStandaloneSegment(current.token,id);if(n!==playEpoch||stage.value?.token!==current.token)return;
 if(!r.ok){errorMessage.value=r.error.message;return;}
 const player=new Audio(r.data.url);element=player;listening.value=id;
 player.onended=()=>{if(n===playEpoch && player.played.length===1 && player.played.start(0)<0.1 && player.played.end(0)>=player.duration-0.1){finished.value={id,nonce:r.data.nonce};listening.value='';}};
 player.onseeking=()=>{stopListen();errorMessage.value='已改变播放位置，请从头核听本句。';};
 player.onerror=()=>{stopListen();errorMessage.value='无法播放该句，未记作核听。';};
 try{await player.play();}catch{if(n===playEpoch){stopListen();errorMessage.value='未能播放本句，请重试。';}}
}
async function attest(){
 const x=finished.value,st=stage.value;if(!x||!st)return;
 const r=await attestStandaloneSegment(st.token,x.id,x.nonce);if(stage.value?.token!==st.token)return;
 if(r.ok&&r.data===true){heard.value=[...new Set([...heard.value,x.id])];stopListen();}
 else errorMessage.value=r.ok?'未收到本句核听凭据。':r.error.message;
}
async function publish(){
 const st=stage.value;if(!st||heard.value.length!==st.segments.length||running.value)return;
 running.value=true;const n=revision;
 try{const r=await publishStandaloneStage(st.token);if(n!==revision)return;
 if(!r.ok){errorMessage.value=r.error.message;return;}const x=r.data,speaker=session.selectedSpeaker,expected=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',new TextEncoder().encode(rawScript.value))),b=>b.toString(16).padStart(2,'0')).join('');
 if(n!==revision)return;
 if(x.verified!==true||!speaker||x.speaker_id!==speaker.id||x.speaker_rev!==speaker.speakerRev||x.script_sha256!==expected||x.script_chars!==Array.from(rawScript.value).length||x.unit_count!==st.segments.length||!x.output_dir?.trim()||!Number.isSafeInteger(x.duration_ms)||x.duration_ms<=0||Math.abs(x.duration_ms-st.segments[st.segments.length-1]!.end_frame/48)>2||![x.audio_sha256,x.mp3_sha256].every(k=>/^[0-9a-f]{64}$/.test(k))){errorMessage.value='正式回执与当前草稿不符，请查看原生导出记录。';return;}
 receipt.value=r.data;stage.value=null;stopListen();}finally{running.value=false;}
}
let revision = 0;
const plan=ref<AudioPlanUnit[]>([]);
const planError=ref('');
const pending=computed(()=>plan.value.length?Object.entries(draft.readings).filter(([k])=>!plan.value.some(u=>u.source_key===k)):[]);
const decision=ref('');
function reconcile(key:string,to:string){
 if(running.value||!pending.value.some(([k])=>k===key))return;
 if(!to){if(decision.value!==key){decision.value=key;return;}}
 else if(!plan.value.some(u=>u.source_key===to)||Object.hasOwn(draft.readings,to))return;
 const data={...draft.readings};if(to)data[to]=data[key]!;delete data[key];draft.readings=data;decision.value='';
 void inspectPlan();
}
const blockedReading=ref('');
function focusBlockedReading(){
 if(!session.canDeliverVoice||!plan.value.some(u=>u.id===blockedReading.value))return;
 document.getElementById('reading-'+blockedReading.value)?.focus();
}
async function inspectPlan(){
 const n=revision,r=await planStandaloneAudio(rawScript.value,glossaryNote.value,draft.readings);
 if(n!==revision)return;
 if(r.ok){draft.rememberPlan(rawScript.value,r.data);plan.value=r.data;planError.value='';}else{plan.value=[];planError.value=r.error.message;}
}
function editReading(id:string,value:string){
 const old=plan.value.find(s=>s.id===id);if(!old?.source_key)return;
 const next={...draft.readings};if(!value.trim()||value===old.narration)delete next[old.source_key];else next[old.source_key]=value;
 draft.readings=next;void inspectPlan();
}
watch([rawScript,glossaryNote],()=>{plan.value=[];planError.value='';},{flush:'sync'});
const segments = computed(() => rawScript.value.split(/\r\n?|\n/).filter((s) => s.trim()));
watch([()=>session.selectedSpeakerId,()=>session.selectedSpeaker?.speakerRev,()=>session.canDeliverVoice],()=>{revision++;blockedReading.value='';resetStage();receipt.value=null;},{flush:'sync'});
watch([rawScript, glossaryNote, () => draft.readings],
  () => {
    revision++;blockedReading.value='';resetStage(true);
    receipt.value = null;
    errorMessage.value = null;
  }, { flush: 'sync' });
onBeforeUnmount(() => { revision++;resetStage(); });

const importedFilename = ref('');
async function loadText(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (!file || running.value || !draft.ready) return;
  const ticket = ++revision;
  receipt.value = null;
  errorMessage.value = null;
  try {
    if (file.size > 120000) throw new Error();
    const script = new TextDecoder('utf-8', { fatal: true }).decode(await file.arrayBuffer());
    if (script.includes('\0') || !script.trim() || Array.from(script).length > 30000) throw new Error();
    if (ticket === revision) { rawScript.value = script; importedFilename.value = file.name; }
  } catch {
    if (ticket === revision) errorMessage.value = '请选择 1 至 30000 字的 UTF-8 纯文本文件，原稿未改动。';
  } finally {
    input.value = '';
  }
}

async function runStandalonePipeline() {
  const speaker = session.selectedSpeaker;
  if (!draft.ready || running.value || !session.canDeliverVoice || !speaker || !segments.value.length) return;
  const ticket = ++revision;blockedReading.value='';
  const script = rawScript.value;
  const payload = {
    speaker_id: speaker.id, speaker_rev: speaker.speakerRev,
    full_script: script, glossary: glossaryNote.value,
  };
  running.value = true;
  receipt.value = null;
  errorMessage.value = null;
  try {
    if(!await draft.flush()||ticket!==revision) return;
    resetStage(true);const restore=previous;previous='';
    const diagnosticId=crypto.randomUUID();diagnosticToken.value=diagnosticId;
    const res=await stageStandaloneAudio({...payload,diagnostic_token:diagnosticId,...(restore?{previous_token:restore}:{})});
    if(ticket!==revision){void discardStandaloneDiagnostic(diagnosticId).catch(()=>{});if(res.ok)void discardStandaloneStage(res.data.token);return;}
    if(!res.ok){
      errorMessage.value=res.error.message;
      if(res.error.code!=='STANDALONE_READING_MISMATCH_DIAGNOSTIC')diagnosticToken.value='';
      const id=res.error.unit_id;
      if(res.error.code==='READING_REVIEW_REQUIRED')await inspectPlan();
      if((res.error.code==='STANDALONE_READING_MISMATCH'||res.error.code==='STANDALONE_READING_MISMATCH_DIAGNOSTIC')&&typeof id==='string'&&/^u[0-9]{4}$/.test(id)&&session.canDeliverVoice){
        await inspectPlan();
        if(ticket===revision&&plan.value.some(u=>u.id===id)){blockedReading.value=id;await nextTick();}
      }
      return;
    }
    diagnosticToken.value="";
    if(!res.data.token || !Array.isArray(res.data.segments) || !res.data.segments.length || res.data.segments.some((s,i,a)=>!s.id || !s.original?.trim() || !s.reading?.trim() || !Number.isSafeInteger(s.start_frame) || !Number.isSafeInteger(s.end_frame) || s.end_frame<=s.start_frame || s.start_frame!==(i?a[i-1]!.end_frame:0))){errorMessage.value='暂存凭据无效；没有导出文件。';return;}
    const seen=res.data.heard??[];
    if(new Set(res.data.segments.map(s=>s.id)).size!==res.data.segments.length || new Set(seen).size!==seen.length || !seen.every(id=>res.data.segments.some(s=>s.id===id))){errorMessage.value='分段核听凭据不完整。';void discardStandaloneStage(res.data.token);return;}
    diagnosticToken.value="";stage.value=res.data;heard.value=seen;
  } catch {
    if (ticket === revision) errorMessage.value = '未能核对本次配音结果，请检查桌面端和本机输出。';
  } finally {
    running.value = false;
  }
}
</script>

<template>
  <section class="audio-only-view studio-page" aria-labelledby="audio-only-title">
    <div class="header-row">
      <div>
        <h1 id="audio-only-title" class="step-title">独立配音工作台（无 PPT）</h1>
        <p class="sub">
          导入或粘贴讲稿，使用已授权的讲师录音在本机生成 WAV、MP3 和完整讲稿。
        </p>
      </div>
      <div class="draft-status" :class="{ warn: draft.error }">
        <span role="status" aria-live="polite">{{ draft.status }}</span>

        <button v-if="draft.error" type="button" class="btn-ghost" @click="draft.ready ? draft.flush() : draft.open()">重试</button>
        <button v-if="draft.error && draft.dirty" type="button" class="btn-ghost" @click="discard">
          {{ confirmDiscard ? '确认放弃并重新读取' : '放弃本次修改' }}
        </button>
      </div>
      <span class="status-pill">{{ session.selectedSpeaker?.name ?? '尚未选择讲师' }}</span>
    </div>

    <div class="grid">
      <div class="panel studio-panel">
        <h2 class="panel-title">编辑讲稿</h2>
        <label class="label" for="audio-import">导入 UTF-8 文本（最多 30000 字）</label>
        <div class="file-row"><label class="file-trigger" :class="{ unavailable: running || !draft.ready }">选择文本文件<input aria-label="选择文本文件" id="audio-import" type="file" accept=".txt,text/plain" :disabled="running || !draft.ready" @change="loadText" /></label><span class="file-name">{{ importedFilename ? `上次导入：${importedFilename}` : '未选择文件' }}</span></div>
        <label class="label" for="audio-script">完整讲稿（合成时按语义分段，导出保留原文）</label>
        <textarea id="audio-script" v-model="rawScript" :disabled="running || !draft.ready" rows="8" placeholder="粘贴讲稿或在上方选择文本文件" class="textarea" />
        <label class="label" for="audio-glossary">发音词表（可选）</label>
        <input id="audio-glossary" v-model="glossaryNote" :disabled="running || !draft.ready" placeholder="例如：MCP => M-C-P" type="text" class="input" />
      </div>

      <div class="panel studio-panel">
        <button type="button" class="btn-secondary" :disabled="running || !rawScript.trim()" @click="inspectPlan">查看实际分段与替读</button>
        <p v-if="planError" role="alert">{{planError}}</p>
        <section v-if="pending.length" aria-label="待核对的人工替读">
          <h3>待核对的人工替读</h3><p>原句变更或旧稿只有序号。请重新指定原句或明确移除，再生成配音。</p>
          <div v-for="[k,v] in pending" :key="k">
            <span>{{k.includes('|')?k.slice(k.indexOf('|')+1):'旧稿 '+k}} → {{v}}</span>
            <select :disabled="running" aria-label="重新指定原句" @change="reconcile(k,($event.target as HTMLSelectElement).value)">
              <option value="" disabled selected>请选择原句</option>
              <option v-for="u in plan.filter(x=>!Object.hasOwn(draft.readings,x.source_key))" :value="u.source_key" :key="u.source_key">{{u.id}} {{u.narration}}</option>
            </select><button type="button" :disabled="running" @click="reconcile(k,'')">{{decision===k?'确认移除此替读':'移除此替读'}}</button>
          </div>
        </section>
        <ol v-if="plan.length" aria-label="实际送读分段">
          <li v-for="u in plan" :key="u.source_key"><strong>{{u.id}}</strong> {{u.narration}}
            <span v-if="blockedReading===u.id" class="status-pill warn">待核对</span>
            <span v-if="u.reading_error" role="alert">{{u.reading_error}}</span><label>本句替读<input :id="'reading-'+u.id" :value="draft.readings[u.source_key]??''" :placeholder="u.tts_input" maxlength="120" :disabled="running" @change="editReading(u.id,($event.target as HTMLInputElement).value)"/></label>
          </li>
        </ol>
        <h2 v-else class="panel-title">原稿预览（{{ segments.length }} 行）</h2>
        <ol v-if="!plan.length" class="seg-list">
          <li v-for="(seg, idx) in segments" :key="idx" class="seg-item">{{ seg }}</li>
        </ol>
        <div class="action-bar">
          <button
            type="button"
            class="btn-primary"
            :disabled="!draft.ready || !session.canDeliverVoice || segments.length === 0 || pending.length > 0 || plan.some(u=>u.reading_error) || running"
            @click="runStandalonePipeline"
          >
            {{ running ? '正在本机合成并校验…' : '生成待核听配音' }}
          </button>
          <section v-if="stage" aria-label="配音核听" class="review-stage">
            <h3>逐段核听</h3><p>以下是本次正式生成的声音，还没有导出。</p>
            <ol><li v-for="seg in stage.segments" :key="seg.id">
              <strong>{{seg.id}}</strong> {{seg.original}}
              <small v-if="seg.reading!==seg.original">实际送读：{{seg.reading}}</small>
              <button type="button" @click="listen(seg.id)">{{listening===seg.id?'从头播放':'播放本句'}}</button>
              <button v-if="finished?.id===seg.id" type="button" @click="attest">我已核听，本句可用</button>
              <span v-if="heard.includes(seg.id)">已核听</span>
            </li></ol>
            <button type="button" :disabled="running || heard.length!==stage.segments.length" @click="publish">确认导出 WAV 和 MP3</button>
            <button type="button" @click="resetStage(false)">放弃暂存</button>
          </section>
          <span v-if="errorMessage" class="status-pill warn" role="alert">{{ errorMessage }}</span>
          <div v-if="blockedReading && session.canDeliverVoice" role="group" aria-label="核对失败句">
            <button type="button" data-fix-reading @click="focusBlockedReading">修正 {{ blockedReading }} 本句替读</button>
            <p>只修改送读，不改原稿。下次生成时整稿重新核验；本次没有可导出的音频。</p>
            <button v-if="diagnosticToken" type="button" @click="loadDiagnostic">加载本次失败音频（仅诊断）</button>
            <section v-if="diagnostic" aria-label="独立配音仅诊断">
              <p>原稿：{{diagnostic.original}}</p><p>实际送读：{{diagnostic.reading}}</p><p>机器原转写：{{diagnostic.recognized}}</p>
              <audio :src="diagnostic.url" controls preload="metadata" aria-label="原始失败音频（仅诊断）"></audio>
              <p>本次机检仍失败，复听不能记为合格或导出。请纠读后重新生成。</p>
              <button type="button" @click="clearDiagnostic">删除本次诊断音频</button>
            </section>
          </div>
          <span v-else-if="!errorMessage && !session.canDeliverVoice" class="status-pill warn">请在声音中心选择允许本机导出的讲师</span>
          <div v-else-if="receipt" class="result" role="status">
            <strong>已导出 {{ receipt.unit_count }} 段，合计 {{ (receipt.duration_ms / 1000).toFixed(1) }} 秒</strong>
            <p>WAV、MP3、讲稿和校验回执已保存，已按本次逐段确认交付。</p>
            <code>{{ receipt.output_dir }}</code>
          </div>
        </div>
      </div>
    </div>
  </section>
</template>

<style scoped>
.audio-only-view { --studio-page-max: 1340px; display: grid; align-content: start; }
.header-row { display: flex; justify-content: space-between; align-items: flex-start; flex-wrap: wrap; gap: 8px 16px; }
.header-row > div:first-child { flex: 1 1 340px; }
.step-title { margin: 0; font-size: var(--text-step); line-height: 1.3; }
.sub { margin: 6px 0 0; color: var(--text-secondary); }
.draft-status { display: flex; align-items: center; flex-wrap: wrap; gap: 6px 8px; padding: 4px 10px; border: 1px solid var(--border-subtle); border-radius: var(--radius-input); background: var(--surface-panel); color: var(--text-secondary); font-size: var(--text-aux); }
.draft-status.warn { border-color: var(--status-warn-border); background: var(--status-warn-bg); color: var(--status-warn); }
.grid { display: grid; grid-template-columns: minmax(0, 1.12fr) minmax(0, 1fr); align-items: stretch; gap: 16px; }
.panel { display: flex; flex-direction: column; gap: 10px; }
.label, .panel-title { margin: 0; font-weight: 600; }
.label { font-size: var(--text-aux); color: var(--text-secondary); }
.panel-title { font-size: var(--text-heading); }
.textarea, .input, #audio-import { width: 100%; min-width: 0; }
.textarea, .input { min-height: 42px; padding: 8px 12px; border-radius: var(--radius-input); border: 1px solid var(--border-subtle); background: var(--surface-chrome); }
.textarea { font-size: var(--text-script); line-height: 1.6; resize: vertical; }
.file-row { display:flex; align-items:center; flex-wrap:wrap; gap:8px; }
.file-trigger { position:relative; padding:6px 10px; border:1px solid var(--border-control); border-radius:4px; cursor:pointer; color:var(--text-primary); }
.file-trigger:focus-within { outline:2px solid var(--focus-ring); outline-offset:2px; }
.file-trigger.unavailable { color:var(--text-muted); cursor:not-allowed; }
.file-trigger #audio-import { position:absolute; inset:0; width:100%; height:100%; opacity:0; cursor:inherit; }
.file-name { overflow-wrap:anywhere; color:var(--text-secondary); }
.result { overflow-wrap: anywhere; user-select: text; }
.seg-list { max-height: 42vh; min-height: 100px; overflow-y: auto; overflow-wrap: anywhere; margin: 0; padding: 8px 12px 8px 34px; display: grid; align-content: start; gap: 6px; border-radius: var(--radius-input); background: var(--surface-chrome); }
.seg-item { padding-block: 5px; }
.seg-item + .seg-item { border-top: 1px solid var(--border-subtle); }
.action-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; padding-top: 12px; margin-top: auto; border-top: 1px solid var(--border-subtle); }
@media (max-width: 810px) { .grid { grid-template-columns: minmax(0, 1fr); } }
</style>
