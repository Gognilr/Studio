<script setup lang="ts">
import { handleModalKeydown } from '../components/shell/modalKeyboard';
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { invoke } from '@tauri-apps/api/core';
import { isTauriRuntime } from '../ipc/client';
import type { IpcResponse } from '../ipc/types';
import ConnectionProbe from '../components/ConnectionProbe.vue';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';

const props = defineProps<{
  triggerEl: HTMLElement | null;
}>();

const emit = defineEmits<{
  close: [];
}>();

const session = useImportSessionStore();
const editor=useEditorStore();
const dialogRef = ref<HTMLElement | null>(null);
const clearing = ref(false), clearNotice = ref('');
async function clearCredential() {
  const target = [session.scriptSource,session.modelBaseUrl].join('|');
  const done = await session.clearSavedKey();
  if(target !== [session.scriptSource,session.modelBaseUrl].join('|')) return;
  clearing.value = false;
  clearNotice.value = done ? '已清除当前服务和地址的凭据。' : '未能清除凭据，请重试。';
}
const newKeyInput = ref('');
const diagnosticBusy = ref(false), diagnosticNotice = ref('');
async function exportDiagnostics() {
  if (diagnosticBusy.value || !isTauriRuntime()) return;
  diagnosticBusy.value = true;
  diagnosticNotice.value = '';
  try {
    const r = await invoke<IpcResponse<string | null>>('diagnostics_export', {req:{v:1,request_id:crypto.randomUUID(),body:null}});
    diagnosticNotice.value = !r.ok ? '未保存诊断包。' : r.data ? '已保存：'+r.data : '已取消，未保存。';
  } catch { diagnosticNotice.value = '未保存诊断包，请检查所选目录后重试。'; }
  finally { diagnosticBusy.value = false; }
}

// A draft secret must not follow a switch to a different endpoint or profile.
watch(() => [session.offlineMode, session.scriptSource, session.modelBaseUrl], () => {
  newKeyInput.value = ''; clearing.value=false;clearNotice.value='';
}, { flush: 'sync' });

function closeAndRestoreFocus() {
  emit('close');
  props.triggerEl?.focus();
}

function handleKeydown(e: KeyboardEvent) {
  handleModalKeydown(e, dialogRef.value, closeAndRestoreFocus);
}

function handleSaveKey() {
  if (!newKeyInput.value.trim()) return;
  void session.replaceApiKey(newKeyInput.value);
  newKeyInput.value = '';
}

watch(()=>editor.projectId,p=>{void session.loadReceipts(p);},{immediate:true,flush:'sync'});
onMounted(() => {

  window.addEventListener('keydown', handleKeydown, true);
  dialogRef.value?.focus();
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleKeydown, true);
});
</script>

<template>
  <div class="modal-backdrop" @click.self="closeAndRestoreFocus">
    <div
      ref="dialogRef"
      class="modal-card modal-card--form"
      role="dialog"
      aria-modal="true"
      aria-labelledby="model-settings-title"
      tabindex="-1"
      @keydown.stop
    >
      <header class="modal-header">
        <div>
          <h2 id="model-settings-title" class="modal-title">模型与系统设置</h2>
          <p class="modal-sub">本机自用候选未准用外部模型。打开设置不会连接模型服务。更换地址、模型或预算后需重新确认范围。</p>
        </div>
        <button type="button" class="btn-ghost" aria-label="关闭设置" @click="closeAndRestoreFocus">
          关闭
        </button>
      </header>

      <div class="modal-body settings-stack">
        <label class="toggle-row">
          <input
            type="checkbox"
            :checked="session.offlineMode"
            @change="session.setOfflineMode(($event.target as HTMLInputElement).checked)"
          />
          <span>
            <strong>离线模式</strong>
            <span class="muted">（隐藏云端域名与 Key 配置，仅使用本机稿与离线语音引擎）</span>
          </span>
        </label>

        <label class="toggle-row">
          <input v-model="session.reducedMotion" type="checkbox" />
          <span>
            <strong>减弱动效</strong>
            <span class="muted">（关闭界面切换与抽屉过渡动画）</span>
          </span>
        </label>

        <template v-if="!session.offlineMode">
          <div class="field-grid">
            <div class="field-group">
              <label class="field-label" for="ms-url">服务域名（Base URL）</label>
              <input id="ms-url" v-model="session.modelBaseUrl" type="url" class="text-input" />
            </div>
            <div class="field-group">
              <label class="field-label" for="ms-model">模型名称</label>
              <input id="ms-model" v-model="session.modelName" type="text" class="text-input" />
            </div>
          </div>

          <div class="field-group">
            <label class="field-label" for="ms-key">
              API Key（{{ session.keyPending ? '正在核对' : session.maskedKeyHint }}）
            </label>
            <div class="key-row">
              <input
                id="ms-key"
                v-model="newKeyInput"
                type="password"
                autocomplete="off"
                class="text-input"
                :disabled="session.keyPending || session.scriptSource === 'local_notes'"
                :placeholder="session.scriptSource === 'local_notes' ? '请先选择云端讲稿来源' : '保存到 Windows 当前用户凭据库'"
              />
              <button type="button" class="btn-secondary" :disabled="session.keyPending || !newKeyInput.trim()" @click="handleSaveKey">
                保存 Key
              </button>
              <button type="button" class="btn-secondary" :disabled="session.keyPending || session.scriptSource==='local_notes'" @click="session.useSavedKey()">使用此地址已存的 Key</button>
              <button type="button" class="btn-secondary" :disabled="session.keyPending || session.scriptSource==='local_notes' || !isTauriRuntime()" @click="clearing=true;clearNotice=''">清除此地址凭据</button>
              <div v-if="clearing" class="field-group">
                <p>仅清除当前 Windows 用户的 {{session.scriptSource}} · {{session.modelBaseUrl}} 凭据？其他地址不变。</p>
                <button type="button" :disabled="session.keyPending" @click="clearCredential">确认清除</button>
                <button type="button" :disabled="session.keyPending" @click="clearing=false">取消清除</button>
              </div>
              <span role="status">{{clearNotice}}</span>
              <button type="button" class="btn-secondary" :disabled="session.keyPending" @click="session.testModelConnection()">
                查看配置状态
              </button>
            </div>
            <span v-if="session.connectionTestStatus === 'metadata'" class="status-pill demo">
              仅已核对本机配置，未验证服务连通性或 Key 有效性。
            </span>
            <span v-else-if="session.connectionTestStatus === 'missing_key'" class="status-pill warn">
              尚未配置 Key，可先使用本机已有稿
            </span>
          </div>

          <ConnectionProbe />

          <div class="field-grid">
            <div class="field-group">
              <label class="field-label" for="ms-budget">单课预算上限（USD）</label>
              <input id="ms-budget" v-model.number="session.budgetUsd" type="number" step="0.01" min="0.01" class="text-input tabular-nums" />
            </div>
            <div class="field-group">
              <label class="field-label" for="ms-calls">最大调用次数</label>
              <input id="ms-calls" v-model.number="session.maxCalls" type="number" min="1" max="100" class="text-input tabular-nums" />
            </div>
          </div>

          <div class="field-group">
            <span class="field-label">外发记录（{{ session.sendRecords.length }}）</span>
            <p v-if="session.receiptError" class="muted" role="alert">{{session.receiptError}}</p>
            <p v-if="session.historyReady" class="muted">已结算（按用量估算） USD {{(session.receiptTotals.settled/100).toFixed(2)}} · 待核预留 USD {{(session.receiptTotals.held/100).toFixed(2)}}</p>
            <ul v-if="session.sendRecords.length" class="audit-list"><li v-for="r in session.sendRecords" :key="r.request_id">
              {{r.created_at}} UTC · {{r.provider}} / {{r.model}} · {{r.state==='completed'?'已送达 · 已返回':r.state==='usage_unknown'?'已送达 · 未报告用量':r.state==='response_invalid'?'已送达 · 结果无效':r.state==='service_rejected'?'已送达 · 服务拒绝':r.state==='cancelled_unknown'?'已请求中止 · 送达未知':'传输和费用待核'}} ·
              {{r.actual===null?'用量未知，预留 USD '+(r.held/100).toFixed(2):'估算 USD '+(r.actual/100).toFixed(2)}} · 范围 {{r.scope_sha.slice(0,8)}}
            </li></ul>
            <p class="muted">确认范围不会发送内容。初稿在①导入备课，二审在②编排讲稿，分别确认费用后才可能发送；预算按项目累计。</p>
            <p v-if="session.lastScopeSha && !session.requiresCloudAuth" class="muted">
              已在本机确认本次范围 · {{ session.scriptSource }} · {{ session.modelName }} · {{ session.lastScopeSha.slice(0, 12) }}
            </p>
          </div>
        </template>



        <div class="diag-row">
          <button type="button" class="btn-secondary" :disabled="diagnosticBusy || !isTauriRuntime()" @click="exportDiagnostics">
            导出脱敏诊断包
          </button>
          <span role="status" class="muted">{{ diagnosticNotice || (isTauriRuntime() ? "只包含运行环境状态，不含课件、密钥、路径或日志。" : "请在桌面端导出。") }}</span>
        </div>
      </div>

      <footer class="modal-footer">
        <button type="button" class="btn-primary" @click="closeAndRestoreFocus">
          保存并返回
        </button>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.modal-title {
  margin: 0;
  font-size: 18px;
}

.modal-sub {
  margin: 4px 0 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.settings-stack {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}

.toggle-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: 14px;
}

.muted {
  color: var(--text-secondary);
  font-size: 12px;
  margin: 0;
}

.field-grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: var(--space-3);
}

.field-group {
  display: flex;
  flex-direction: column;
  gap: 6px;
}

.field-label {
  font-size: 13px;
  font-weight: 600;
}

.text-input {
  width: 100%;
  padding: 8px 12px;
  border-radius: var(--radius-input);
  border: 1px solid var(--border-subtle);
  background: var(--surface-track);
}

.key-row {
  display: flex;
  gap: var(--space-2);
}

.audit-list {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--text-secondary);
}

.diag-row {
  display: flex;
  align-items: center;
  gap: var(--space-3);
}

.toggle-row { min-width: 0; padding: 10px 12px; border: 1px solid var(--border-subtle); border-radius: var(--radius-input); background: var(--surface-chrome); }
.toggle-row > div, .field-group { min-width: 0; }
.field-grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
.key-row, .diag-row { flex-wrap: wrap; gap: 8px; }
.key-row .text-input { flex: 1 1 180px; }
.text-input { min-height: 42px; min-width: 0; background: var(--surface-chrome); color: var(--text-primary); }
.muted { overflow-wrap: anywhere; }
@media (max-width: 570px) { .field-grid { grid-template-columns: minmax(0, 1fr); } }
</style>
