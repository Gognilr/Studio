<script setup lang="ts">
import { computed,ref,watch } from 'vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore, type ScriptSourceProvider } from '../stores/session';

const session = useImportSessionStore();
const editor = useEditorStore();
import ModelAssistant from '../components/ModelAssistant.vue';
import {deckOfficeStatus} from '../ipc/client';
const officeStatus=ref('');
watch(()=>session.sourceSlug,()=>{officeStatus.value='';});
async function inspectOffice(){const slug=session.sourceSlug;if(!slug)return;try{const r=await deckOfficeStatus(slug,session.deckSha256);
 if(slug===session.sourceSlug)officeStatus.value=r.ok?r.data:'原件或状态不可核对。';}catch{if(slug===session.sourceSlug)officeStatus.value='未能读取本机诊断。';}}
const packInput=ref<HTMLInputElement|null>(null);
async function choosePack(e:Event){const t=e.target as HTMLInputElement,f=t.files?.[0];t.value='';if(f)await session.offerPack(f)}
async function acceptPack(page:number){if(await session.applyPackPage(page)){editor.pageImageChanged(page);await editor.saveCurrentDraft();}}
const selectedPage=ref(1),filter=ref<'all'|'missing'|'notes'>('all');
const visible=computed(()=>session.slides.filter(s=>filter.value==='all'||(filter.value==='missing'?s.missingImage:!s.sourceNotes)));
const picked=computed(()=>visible.value.find(s=>s.page===selectedPage.value)??visible.value[0]);
const pending=ref<{slug:string;page:number;file?:File;restore?:boolean}|null>(null);
watch(()=>session.sourceSlug,()=>{selectedPage.value=1;pending.value=null;filter.value='all'});
watch(()=>picked.value?.page,()=>{pending.value=null});
const showAdvanced = ref(false);
const imagePicker = ref<HTMLInputElement | null>(null);
let imageTarget: { page: number; slug: string } | null = null;

function chooseImage(page: number) {
  if (editor.readOnly || !session.canStageImage(page) || !session.sourceSlug) return;
  selectedPage.value = page;pending.value=null;
  imageTarget = { page, slug: session.sourceSlug };
  imagePicker.value?.click();
}

async function applyImage(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  const target = imageTarget;
  input.value = '';
  imageTarget = null;
  if (!file || !target || editor.readOnly || session.sourceSlug !== target.slug) return;
  if (!session.slides[target.page-1]?.missingImage) {pending.value={...target,file};return;}
  await commitPage({...target,file});
}
async function commitPage(target:{slug:string;page:number;file?:File;restore?:boolean}){
  if(session.sourceSlug!==target.slug||editor.readOnly)return;
  pending.value=null;
  if (target.restore ? await session.restoreOriginalImage(target.page) : target.file && await session.addSlideImage(target.page, target.file)) {
    editor.pageImageChanged(target.page);
    await editor.saveCurrentDraft();
  }
}

const emit = defineEmits<{
  openSpeaker: [trigger: HTMLElement | null];
  openScopePreview: [trigger: HTMLElement | null];
  openModelSettings: [trigger: HTMLElement | null];
}>();

function onProviderChange(event: Event) {
  const value = (event.target as HTMLSelectElement).value as ScriptSourceProvider;
  // Never auto-send network request on dropdown change (ZK-06)
  session.setScriptSource(value);
}
</script>

<template>
  <section class="intake-view studio-page" aria-labelledby="intake-heading">
    <!-- Left column: DeckInspector -->
    <div class="deck-panel studio-panel">
      <div class="panel-head">
        <div>
          <h1 id="intake-heading" class="step-title">{{ session.deckTitle || '待导入课件' }}</h1>
          <p class="file-meta">
            <span>{{ session.deckFileName || '纯配音模式（无 PPT）' }}</span>
            <span v-if="session.slides.length > 0" class="tabular-nums">
              · 共 {{ session.slides.length }} 页
            </span>
          </p>
        </div>
        <span v-if="session.demoMode" class="status-pill demo">示例夹具</span>
      </div>

      <div v-if="session.voiceOnlyMode" class="voice-only-notice">
        <strong>纯配音模式</strong>
        <p>已跳过 PPT 页面检查，可直接进入语段编辑与本机配音流程。</p>
      </div>

      <template v-else>
        <div v-if="session.sourceSlug && !session.readOnly" class="page-actions">
          <button type="button" class="btn-secondary" @click="inspectOffice">查看 Office 导页状态</button><span role="status">{{officeStatus}}</span>
          <button type="button" class="btn-secondary" @click="packInput?.click()">读取受信页图包</button>
          <button type="button" class="btn-secondary" @click="session.exportPagePack()">导出原件页图包</button>
          <input type="file" ref="packInput" hidden accept=".studiopages" aria-label="选择受信页图包" @change="choosePack">
        </div>
        <label for="page-filter">课件逐页核对</label>
        <select class="select-input" id="page-filter" v-model="filter"><option value="all">全部页面</option><option value="missing">仅缺图</option><option value="notes">仅缺备注</option></select>
        <div class="page-list" role="group" aria-label="选择核对页面">
          <button v-for="sl in visible" :key="sl.page" type="button" :aria-pressed="picked?.page===sl.page" @click="selectedPage=sl.page">
            <b>P{{ sl.page }}</b><span>{{sl.title || '无标题'}}</span><small>{{sl.missingImage?'缺图':'有图'}} · {{sl.sourceNotes?'有备注':'无备注'}}</small>
          </button>
          <p v-if="!visible.length">没有符合条件的页。</p>
        </div>
        <!-- Slide thumbnail overview -->
        <div class="slide-grid" aria-label="课件页面概览">
          <article v-for="slide in picked ? [picked] : []" :key="slide.page" class="slide-card">
            <div class="slide-thumb">
              <img
                v-if="slide.imageDataUrl"
                :src="slide.imageDataUrl"
                :alt="`第 ${slide.page} 页：${slide.title}`"
                class="slide-thumb-img"
              />
              <div v-else class="slide-thumb-text">
                {{ slide.bodyText || slide.title }}
              </div>
              <span class="page-num tabular-nums">P{{ slide.page }}</span>
              <span v-if="slide.missingImage" class="status-pill warn thumb-badge">缺画面图</span>
              <span v-else-if="slide.hasChart" class="status-pill thumb-badge">图表页</span>
              <span v-else-if="slide.hasStaticizedAnimation" class="status-pill thumb-badge">已静态化</span>
            </div>
            <button v-if="session.packRows.some(p=>p.page===slide.page)" type="button" :disabled="!session.canStageImage(slide.page)" @click="acceptPack(slide.page)">确认应用受信包第 {{slide.page}} 页</button>
            <div class="slide-title" :title="slide.title">{{ slide.title }}</div>
            <button v-if="!slide.missingImage" type="button" :disabled="!session.canStageImage(slide.page)" @click="chooseImage(slide.page)">更换本页图片</button>
            <button v-if="session.slideImages[slide.page] && session.sourceSlug" type="button" :disabled="!session.canStageImage(slide.page)" @click="pending={slug:session.sourceSlug,page:slide.page,restore:true}">恢复原页图</button>
            <div v-if="pending && pending.page===slide.page" role="group" aria-label="确认页图修改">
              <p>{{pending.restore?'恢复原件画面（没有原图时恢复待补）':'以 '+pending.file?.name+' 替换本页'}}？只影响第 {{slide.page}} 页。</p>
              <button type="button" @click="commitPage(pending)">确认本页更改</button><button type="button" @click="pending=null">取消</button>
            </div>
            <div class="slide-note-hint">
              {{ session.sourceMissing ? '无原页快照' : slide.sourceNotes ? '含备注' : '无备注（保留页内文字）' }}
            </div>
          </article>
        </div>

        <!-- Deck health summary chips -->
        <div class="health-grid">
          <div class="health-card">
            <span class="health-label">备注缺口</span>
            <strong class="health-val tabular-nums">{{ session.missingNotePages.length }} 页</strong>
            <span class="health-sub">
              {{
                session.sourceMissing ? '原课件快照不可用，无法读取页面备注' :
                session.missingNotePages.length > 0
                  ? `第 ${session.missingNotePages.slice(0,4).map((p) => p.page).join('、')} ${session.missingNotePages.length>4?'等页':'页'}无备注，已保留页内文字`
                  : '全部页面均含原始备注'
              }}
            </span>
            <button v-if="session.missingNotePages.length>4" class="btn-secondary" type="button" @click="filter='notes'">查看全部缺备注页</button>
          </div>
          <div class="health-card">
            <span class="health-label">图表页</span>
            <strong class="health-val tabular-nums">{{ session.chartPages.length }} 页</strong>
            <span class="health-sub">建议在发送范围中按页开启识图</span>
          </div>
          <div class="health-card">
            <span class="health-label">动画静态化</span>
            <strong class="health-val tabular-nums">{{ session.staticizedPages.length }} 页</strong>
            <span class="health-sub">制作仅使用已校验的静态页图，不播放 PPT 原动画；请核对画面，缺图页需补图</span>
          </div>
        </div>

        <!-- Missing Office / missing slide PNG alert (UI.md exception copy) -->
        <input ref="imagePicker" type="file" accept=".png,image/png" hidden aria-label="选择页面 PNG" @change="applyImage" />
        <p v-if="session.imageNotice" class="missing-desc" role="status">{{ session.imageNotice }}</p>
        <div v-if="session.missingImagePages.length > 0" class="missing-img-box" role="region" aria-label="缺图清单">
          <div class="missing-head">
            <div>
              <strong>{{ session.sourceMissing ? '原课件快照不可用' : '已读出文字，仍缺实际页面' }}</strong>
              <p class="missing-desc">
                第 {{ session.missingImagePages.slice(0,4).map((p) => p.page).join('、') }} {{ session.missingImagePages.length>4 ? '等页' : '页' }}尚未获得画面图，当前只显示可用文字。
              </p>
            </div>
          </div>
          <button v-if="session.missingImagePages.length>4" type="button" class="btn-secondary" @click="filter='missing'">查看全部缺图页</button>
          <ul class="missing-list">
            <li v-for="slide in session.missingImagePages.length<=4?session.missingImagePages:session.missingImagePages.filter(p=>p.page===picked?.page)" :key="slide.page" class="missing-item">
              <span class="tabular-nums">第 {{ slide.page }} 页 · {{ slide.title }}</span>
              <button
                type="button"
                class="btn-secondary"
                :disabled="editor.readOnly || !session.canStageImage(slide.page)"
                :aria-label="`给第 ${slide.page} 页补图`"
                title="选择对应页的 PNG 图片，单张不超过 8 MiB"
                @click="chooseImage(slide.page)"
              >
                {{ session.stagingPage === slide.page ? '正在校验…' : '补图' }}
              </button>
            </li>
          </ul>
        </div>

      </template>
    </div>

    <!-- Right column: Setup controls -->
    <aside class="setup-panel studio-panel" aria-label="授课与模型设置">
      <div class="field-group">
        <label class="field-label" for="intake-audience">授课对象</label>
        <input
          id="intake-audience"
          v-model="session.audience"
          :readonly="session.readOnly"
          type="text"
          class="text-input"
          placeholder="例如：一线班组长、新入职工程师"
        />
      </div>

      <div class="field-group">
        <label class="field-label" for="intake-style">讲解方式</label>
        <select id="intake-style" v-model="session.teachingStyle" :disabled="session.readOnly" class="select-input">
          <option value="practical">现场实操导向（先步骤后原理）</option>
          <option value="concise">精炼速览（突出核心要点）</option>
          <option value="interactive">问答互动（每章穿插思考停顿）</option>
        </select>
      </div>

      <div class="field-group">
        <label class="field-label" for="intake-source">讲稿来源</label>
        <select
          id="intake-source"
          :value="session.scriptSource"
          class="select-input"
          :disabled="session.offlineMode || session.readOnly || session.sourceMissing"
          @change="onProviderChange"
        >
          <option value="local_notes">使用已有稿 / 本机备注（无需 API Key）</option>
          <option value="deepseek">DeepSeek 云端辅助起草</option>
          <option value="qwen">通义千问云端辅助起草</option>
          <option value="openai_compatible">自定义 OpenAI 兼容服务</option>
        </select>

        <div v-if="session.offlineMode" class="field-hint">
          当前处于脱机模式，仅使用本机已有稿。
        </div>
        <div v-else-if="session.scriptSource !== 'local_notes'" class="cloud-gate">
          <span v-if="session.requiresCloudAuth" class="status-pill warn">需在本机确认范围</span>
          <span v-else class="status-pill ok">已在本机确认范围</span>
          <span class="status-pill">{{session.dispatchNote ? session.dispatchNote + '；' : ''}}{{session.ledgerStatus}}</span>
          <span v-if="!session.hasApiKey" class="field-hint">未配置 Key，可继续使用本地讲稿。</span>
          <div class="cloud-actions">
            <button
              type="button"
              class="btn-secondary"
              @click="emit('openScopePreview', $event.currentTarget as HTMLElement)"
            >
              查看发送范围
            </button>
            <button
              type="button"
              class="btn-ghost"
              @click="emit('openModelSettings', $event.currentTarget as HTMLElement)"
            >
              模型设置
            </button>
          </div>
        </div>
      </div>

      <div class="field-group">
        <div class="label-row">
          <span class="field-label">讲师声音</span>
          <span v-if="session.canSynthesizeVoice" class="status-pill ok">已授权</span>
          <span v-else class="status-pill warn">未设置（可先编稿，配音前需授权）</span>
        </div>

        <div class="speaker-box">
          <div v-if="session.selectedSpeaker" class="speaker-selected">
            <span class="speaker-avatar" aria-hidden="true">{{ session.selectedSpeaker.name.slice(0, 1) }}</span>
            <div>
              <div class="speaker-name">{{ session.selectedSpeaker.name }}</div>
              <div class="speaker-role">{{ session.selectedSpeaker.role }}</div>
            </div>
          </div>
          <p v-else class="speaker-empty">
            {{ session.speakerDeferred ? '已选择稍后添加，可先进入编排讲稿。' : '尚未选择讲师录音，可立即设置或稍后添加。' }}
          </p>
          <div class="speaker-actions">
            <button
              type="button"
              class="btn-secondary"
              @click="emit('openSpeaker', $event.currentTarget as HTMLElement)"
            >
              {{ session.selectedSpeaker ? '更换声音' : '设置声音' }}
            </button>
            <button
              v-if="!session.selectedSpeaker && !session.speakerDeferred"
              type="button"
              class="btn-ghost"
              @click="session.deferSpeaker()"
            >
              稍后添加
            </button>
          </div>
        </div>
      </div>

      <!-- Collapsible advanced section (UI.md: extra instructions, glossary, output dir folded by default) -->
      <div class="advanced-section">
        <button
          type="button"
          class="btn-ghost advanced-toggle"
          :aria-expanded="showAdvanced"
          @click="showAdvanced = !showAdvanced"
        >
          {{ showAdvanced ? '收起附加要求、术语与输出目录' : '展开附加要求、术语与输出目录' }}
        </button>

        <div v-if="showAdvanced" class="advanced-fields">
          <span class="field-hint">以下附加设置仅用于本次会话，不随讲稿保存。</span>
          <div class="field-group">
            <label class="field-label" for="intake-extra">附加要求</label>
            <textarea
              id="intake-extra"
              v-model="session.extraRequirements" :readonly="session.readOnly"
              rows="2"
              class="text-input"
              placeholder="例如：控制每页讲解在 45 秒以内"
            />
          </div>
          <div class="field-group">
            <label class="field-label" for="intake-glossary">模型参考术语（不改变本机配音读法）</label>
            <input id="intake-glossary" v-model="session.glossaryTerms" :readonly="session.readOnly" type="text" class="text-input" />
          </div>

        </div>
      </div>
      <ModelAssistant v-if="session.scriptSource!=='local_notes'" area="intake" />
    </aside>
  </section>
</template>

<style scoped>
.page-actions{display:flex;flex-wrap:wrap;align-items:center;gap:.35rem}
.page-list{display:grid;max-height:13rem;overflow:auto;margin:.5rem 0;gap:2px}
.page-list button{display:grid;grid-template-columns:3em minmax(0,1fr) auto;font:inherit;color:var(--text-primary);background:var(--surface-track);border:1px solid var(--border-subtle);border-inline-start:3px solid transparent;border-radius:var(--radius-input);text-align:left;gap:.5rem;padding:.4rem;align-items:center}
.page-list button[aria-pressed=true]{border-inline-start:3px solid var(--accent-primary);font-weight:600}
.page-list span{overflow:hidden;text-overflow:ellipsis;white-space:nowrap}

.intake-view {
  display: grid;
  grid-template-columns: minmax(0, 1fr) clamp(304px, 29vw, 420px);
  align-items: start;
  --studio-page-max: 1500px;
}

.deck-panel,
.setup-panel {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.panel-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: var(--space-3);
}

.step-title {
  margin: 0;
  font-size: var(--text-step);
  font-weight: 600;
  line-height: 1.3;
}

.file-meta {
  margin: 4px 0 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.voice-only-notice {
  padding: var(--space-4);
  border-radius: var(--radius-stage);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
}

.health-grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: var(--space-3);
}

.health-card {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.health-label {
  font-size: 12px;
  color: var(--text-secondary);
}

.health-val {
  font-size: 18px;
}

.health-sub {
  font-size: 12px;
  color: var(--text-secondary);
}

.missing-img-box {
  padding: var(--space-4);
  border-radius: var(--radius-input);
  background: var(--status-warn-bg);
  border: 1px solid var(--status-warn-border);
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}

.missing-desc {
  margin: 4px 0 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.missing-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
}

.missing-item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  font-size: 13px;
}

.slide-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
  gap: var(--space-3);
}

.slide-card {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.slide-thumb {
  aspect-ratio: 16 / 9;
  border-radius: 6px;
  background: var(--surface-shell);
  border: 1px solid var(--border-subtle);
  padding: var(--space-2);
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
}

.page-num {
  font-size: 12px;
  color: var(--accent-primary);
  font-weight: 600;
}

.slide-title {
  font-size: 13px;
  font-weight: 600;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.slide-note-hint {
  font-size: 12px;
  color: var(--text-secondary);
}

.field-group {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.label-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-2);
}

.field-label {
  font-size: 13px;
  font-weight: 600;
  color: var(--text-primary);
}

.text-input,
.select-input {
  width: 100%;
  padding: 8px 12px;
  border-radius: var(--radius-input);
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
  color: var(--text-primary);
  font-size: 14px;
}

.field-hint {
  font-size: 12px;
  color: var(--text-secondary);
}

.cloud-gate {
  display: flex;
  flex-direction: column;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
}

.cloud-actions {
  display: flex;
  gap: var(--space-2);
}

.speaker-box {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}

.speaker-selected {
  display: flex;
  align-items: center;
  gap: var(--space-3);
}

.speaker-avatar {
  width: 36px;
  height: 36px;
  border-radius: 50%;
  background: var(--accent-primary);
  color: var(--accent-primary-ink);
  display: inline-flex;
  align-items: center;
  justify-content: center;
  font-weight: 600;
}

.speaker-name {
  font-weight: 600;
  font-size: 14px;
}

.speaker-role,
.speaker-empty {
  margin: 0;
  font-size: 12px;
  color: var(--text-secondary);
}

.speaker-actions {
  display: flex;
  gap: var(--space-2);
}

.advanced-toggle {
  justify-content: flex-start;
  padding-left: 0;
}

.advanced-fields {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
  margin-top: var(--space-2);
}

.slide-thumb {
  position: relative;
  overflow: hidden;
}
.slide-thumb-img {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  object-fit: contain;
  background: #ffffff;
}
.slide-thumb-text {
  position: absolute;
  inset: 22px 8px 8px;
  font-size: 11px;
  line-height: 1.4;
  color: var(--text-secondary);
  overflow: hidden;
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
}
.slide-thumb .page-num,
.slide-thumb .thumb-badge {
  position: relative;
  z-index: 2;
}

.intake-view {
  grid-template-columns: minmax(0, 1.75fr) minmax(0, 1fr);
  gap: clamp(16px, 2vw, 30px);
  padding: clamp(18px, 2.5vw, 36px) var(--window-gutter);
  width: min(100%, 1600px);
  margin-inline: auto;
  align-items: start;
  height: auto;
  overflow: visible;
}
.deck-panel, .setup-panel {
  min-width: 0;
  gap: 22px;
  padding: clamp(20px, 2.3vw, 34px);
  box-shadow: var(--shadow-card);
}
.health-grid { grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; }
.health-card { padding: 14px 12px; }
.health-val { font-size: 22px; line-height: 1.3; }
.slide-grid { grid-template-columns: minmax(0, min(100%, 32rem)); gap: 14px; }
.label-row, .missing-item, .speaker-actions, .cloud-actions { flex-wrap: wrap; gap: 8px 12px; }
.field-label { overflow-wrap: anywhere; }
.text-input, .select-input { min-height: 43px; background: var(--control-bg); }
.advanced-toggle { min-height: 42px; }
.speaker-box { padding: 14px; }
@media (max-width: 880px) { .intake-view { grid-template-columns: minmax(0, 1fr); } }
@media (max-width: 560px) { .health-grid { grid-template-columns: minmax(0, 1fr); } }

.file-meta, .health-sub, .missing-item > span { overflow-wrap: anywhere; }
.health-card { background: var(--surface-chrome); }
.slide-card { min-width: 0; background: var(--surface-panel); }
.slide-thumb .page-num { padding: 2px 5px; border-radius: 5px; background: var(--surface-panel); }
.missing-item + .missing-item { padding-top: 8px; border-top: 1px solid var(--status-warn-border); }
</style>
