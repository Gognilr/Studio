<script setup lang="ts">
import { handleModalKeydown } from '../components/shell/modalKeyboard';
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { isTauriRuntime, type LocalVoiceGrant } from '../ipc/client';
import { useImportSessionStore } from '../stores/session';

const props = defineProps<{
  triggerEl: HTMLElement | null;
  purpose?: 'production' | 'delivery';
}>();

const emit = defineEmits<{
  close: [];
  enterVoiceOnly: [];
}>();

const session = useImportSessionStore();
const dialogRef = ref<HTMLElement | null>(null);
const step = ref<'choose' | 'create' | 'verify' | 'preview'>('choose');
const newName = ref('');
const newRefText = ref('');
const authorizedConfirm = ref(false);
const desktop = isTauriRuntime();
const recording = ref<File | null>(null);
const previewUrl = ref('');
const operatorName = ref('');
const scope = ref<LocalVoiceGrant['scope']>(props.purpose ?? 'production');
const keepPlayback=ref(false);
const expires=ref('');
const expiry= computed(()=>expires.value ? Math.floor(new Date(expires.value).getTime()/1000):null);
const labels={audition:'仅试听',production:'试听与制作',delivery:'试听、制作与本机导出'};
const saving = ref(false);
const withdrawing=ref('');
const errorMessage = ref('');
const ready = computed(() => Boolean(desktop && !saving.value && recording.value &&
  newName.value.trim() && newRefText.value.trim() && operatorName.value.trim() && (!expires.value || (expiry.value??0)>Date.now()/1000) && authorizedConfirm.value));
watch([recording, newName, newRefText, operatorName, scope, keepPlayback, expires], () => { authorizedConfirm.value = false; }, { flush: 'sync' });

function chooseRecording(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value);
  previewUrl.value = '';
  recording.value = null;
  errorMessage.value = '';
  if (!file) return;
  if (!/\.wav$/i.test(file.name) || file.size < 44 || file.size > 8 * 1024 * 1024) {
    errorMessage.value = '请选择不超过 8 MiB 的 PCM16 WAV 录音。';
    input.value = '';
    return;
  }
  recording.value = file;
  previewUrl.value = URL.createObjectURL(file);
}

function closeAndRestoreFocus() {
  if (saving.value) return;
  emit('close');
  props.triggerEl?.focus();
}

function handleKeydown(e: KeyboardEvent) {
  handleModalKeydown(e, dialogRef.value, closeAndRestoreFocus);
}

async function saveNewSpeaker() {
  if (!ready.value || !recording.value) return;
  saving.value = true;
  errorMessage.value = '';
  let saved = false;
  try {
    const bytes = await recording.value.arrayBuffer();
    saved = await session.syncSpeakerImportToBackend({
      name: newName.value.trim(), role: '本次会话 · 本机授权录音',
      authorized: authorizedConfirm.value, referenceText: newRefText.value.trim(), noiseWarning: false,
    }, operatorName.value.trim(), Array.from(new Uint8Array(bytes)), {scope:scope.value,keep_playback:keepPlayback.value,expires_unix:expiry.value});
    if (!saved) errorMessage.value = session.lastBackendError ?? '未保存授权录音，请重新核对。';
  } catch {
    errorMessage.value = '无法读取录音或确认授权，请重新选择本机 WAV 文件。';
  } finally {
    saving.value = false;
  }
  if (saved) closeAndRestoreFocus();
}

async function revoke(id: string, revision?: number) {
  withdrawing.value=id;
  if (saving.value) return;
  saving.value = true;
  errorMessage.value = '';
  try {
    if (!(await session.revokeSpeakerInBackend(id, revision))) {
      errorMessage.value = session.lastBackendError ?? '撤销失败，请重试。';
    }
  } finally {
    withdrawing.value=''; saving.value = false;
  }
}

function fitsPurpose(grant?: LocalVoiceGrant) {
  if (!props.purpose) return true;
  return !!grant && (grant.scope === 'delivery' || (props.purpose === 'production' && grant.scope === 'production'));
}
function chooseExisting(id: string) {
  if (saving.value || !session.speakers.some(s => s.id === id && s.authorized && fitsPurpose(s.grant))) return;
  session.selectSpeaker(id);
  if (session.selectedSpeakerId === id && session.canSynthesizeVoice) closeAndRestoreFocus();
}

function handleVoiceOnly() {
  // The parent saves any open project before switching surfaces.
  emit('enterVoiceOnly');
  closeAndRestoreFocus();
}

onMounted(() => {
  void session.inspectHistoricPlayback();
  window.addEventListener('keydown', handleKeydown, true);
  dialogRef.value?.focus();
});

onBeforeUnmount(() => {
  session.invalidatePermission();
  if (previewUrl.value) URL.revokeObjectURL(previewUrl.value);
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
      aria-labelledby="speaker-sheet-title"
      tabindex="-1"
      @keydown.stop
    >
      <header class="modal-header">
        <div>
          <h2 id="speaker-sheet-title" class="modal-title">声音中心</h2>
          <p class="modal-sub">只列本机登记的声音。预置音色缺少授权，暂不提供。</p>
        </div>
        <button type="button" class="btn-ghost" aria-label="关闭声音中心" @click="closeAndRestoreFocus">
          关闭
        </button>
      </header>

      <div class="modal-body" :inert="saving">
        <p v-if="!desktop" class="warn-box" role="status">浏览器仅供预览。录音授权和离线合成请使用桌面端。</p>
        <p v-if="purpose" role="status">{{ purpose==='delivery' ? '独立配音需允许本机导出' : '全课制作需允许制作用途' }}。可改选有效声音，或在获得本人明确许可后重新登记录音。</p>
        <p v-if="errorMessage" class="warn-box" role="alert">{{ errorMessage }}</p>
        <p v-if="withdrawing" role="status">正在撤回授权，停止该声音正在运行的任务…</p>
        <div class="step-tabs" role="tablist">
          <button type="button" class="btn-ghost" :class="{ active: step === 'choose' }" @click="step = 'choose'">
            1. 已有讲师
          </button>
          <button type="button" class="btn-ghost" :class="{ active: step === 'create' }" @click="step = 'create'">
            2. 录音导入
          </button>
          <button type="button" class="btn-ghost" :class="{ active: step === 'verify' }" @click="step = 'verify'">
            3. 核对录音文字
          </button>
          <button type="button" class="btn-ghost" :class="{ active: step === 'preview' }" @click="step = 'preview'">
            4. 试听与保存
          </button>
        </div>

        <div v-if="step === 'choose'" class="speaker-list">
          <section v-if="session.historicPlayback" class="speaker-row">
            <div><strong>本课程旧片 · 仅回放</strong><p class="muted">本账号可查看原版本。不能试听新内容、制作、签署或导出。</p></div>
            <button type="button" class="btn-ghost" @click="revoke(session.historicPlayback.id, session.historicPlayback.rev)">撤回旧片回放许可</button>
          </section>
          <section v-if="session.failedHistoricWithdrawal" class="speaker-row">
            <p>本次会话已停止旧片回放，永久撤回尚未确认。</p>
            <button type="button" class="btn-ghost" :disabled="saving" @click="revoke(session.failedHistoricWithdrawal.id, session.failedHistoricWithdrawal.rev)">重试撤回旧片许可</button>
          </section>
          <p v-if="!session.speakers.length" class="muted">当前未选声音，可先编稿。需要配音时请选「录音导入」，准备一段 3 至 10 秒的完整参考句。</p>
          <div
            v-for="spk in session.speakers"
            :key="spk.id"
            class="speaker-row"
            :class="{ selected: session.selectedSpeakerId === spk.id }"
          >
            <div class="speaker-info">
              <div class="speaker-title-line">
                <strong>{{ spk.name }}</strong>
                <span v-if="spk.id.startsWith('preset-')" class="status-pill demo">内置预置</span>
                <span v-if="session.selectedSpeakerId === spk.id" class="status-pill ok">当前使用</span>
              </div>
              <p class="muted">{{ spk.role }} · {{ spk.grant ? labels[spk.grant.scope] : "未经核实" }} · {{ spk.grant?.expires_unix ? new Date(spk.grant.expires_unix*1000).toLocaleString("zh-CN")+" 到期" : "未设截止时间" }}<br>{{ spk.grant?.keep_playback ? "重开可查看原片，不可凭旧授权重新交付" : "仅限此次会话" }}</p>
            </div>
            <div class="speaker-actions">
              <button v-if="!spk.id.startsWith('preset-')" type="button" class="btn-ghost" @click="revoke(spk.id)">撤销授权</button>
              <button
                type="button"
                :class="session.selectedSpeakerId === spk.id ? 'btn-primary' : 'btn-secondary'"
                :disabled="!spk.authorized || !fitsPurpose(spk.grant)" @click="chooseExisting(spk.id)"
              >
                {{ !fitsPurpose(spk.grant) ? '用途不符' : session.selectedSpeakerId === spk.id ? '已选用' : '选用此声音' }}
              </button>
            </div>
          </div>

          <div v-if="!session.voiceOnlyMode" class="voice-only-bar">
            <span>没有 PPT，只想快速把文字转为讲师配音？</span>
            <button type="button" class="btn-ghost" @click="handleVoiceOnly">
              进入纯配音模式
            </button>
          </div>
        </div>

        <div v-else-if="step === 'create'" class="form-stack">
          <label class="field-label" for="spk-name">讲师名称</label>
          <input id="spk-name" v-model="newName" type="text" class="text-input" />
          <label class="field-label" for="spk-recording">参考句录音（3 至 10 秒，PCM16 WAV，最多 8 MiB）</label>
          <input id="spk-recording" type="file" accept=".wav,audio/wav" :disabled="!desktop" @change="chooseRecording" />
          <span v-if="recording" class="muted">已选：{{ recording.name }}</span>
        </div>

        <div v-else-if="step === 'verify'" class="form-stack">
          <label class="field-label" for="spk-ref">核对参考句文字（需与录音一致）</label>
          <textarea id="spk-ref" v-model="newRefText" rows="3" class="text-input" />
        </div>

        <div v-else class="form-stack">
          <p class="muted">试听参考句：{{ newRefText || '请先核对录音文字' }}</p>
          <audio v-if="previewUrl" :src="previewUrl" controls preload="metadata" aria-label="参考录音试听" />
          <p v-else class="muted">请先导入录音并填写讲师名称。</p>
          <label class="field-label" for="spk-operator">授权确认人</label>
          <input id="spk-operator" v-model="operatorName" type="text" class="text-input" maxlength="80" />
          <label class="field-label" for="spk-scope">本次授权用途</label>
          <select id="spk-scope" v-model="scope"><option v-for="(label,key) in labels" :key="key" :value="key">{{ label }}</option></select>
          <label class="field-label" for="spk-expiry">到期时间（可不填）</label>
          <input id="spk-expiry" v-model="expires" type="datetime-local" />
          <label class="field-label" for="spk-replay">下次打开</label>
          <select id="spk-replay" v-model="keepPlayback"><option :value="false">不保留旧片回放许可</option><option :value="true">允许本账号查看该版本旧片</option></select>
          <label class="checkbox-row">
            <input v-model="authorizedConfirm" type="checkbox" />
            <span>我确认文字与录音一致，录音为本人或已获明确授权，按上述用途在本机使用，不含商业许可或原声再分发</span>
          </label>
        </div>
      </div>

      <footer class="modal-footer">
        <button type="button" class="btn-ghost" :disabled="saving" @click="session.deferSpeaker(); closeAndRestoreFocus()">
          稍后添加
        </button>
        <button
          v-if="step !== 'preview'"
          type="button"
          class="btn-primary"
          @click="step = step === 'choose' ? 'create' : step === 'create' ? 'verify' : 'preview'"
        >
          下一步
        </button>
        <button
          v-else
          type="button"
          class="btn-primary"
          :disabled="!ready"
          @click="saveNewSpeaker"
        >
          {{ saving ? '正在核对录音…' : '保存声音配置' }}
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

.step-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  margin-bottom: var(--space-4);
}

.step-tabs .active {
  background: var(--surface-active-cue);
  color: var(--text-primary);
}

.speaker-list,
.form-stack {
  display: flex;
  flex-direction: column;
  gap: var(--space-3);
}

.speaker-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-3);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  transition: border-color var(--motion-fast) var(--ease-standard), background var(--motion-fast) var(--ease-standard);
}

.speaker-row.selected {
  background: var(--surface-active-cue);
  border-color: var(--accent-border);
}

.speaker-info {
  min-width: 0;
  flex: 1;
}

.speaker-title-line {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 8px;
}

.speaker-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.voice-only-bar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: var(--space-3);
  border-radius: var(--radius-input);
  border: 1px dashed var(--border-subtle);
  font-size: 13px;
  color: var(--text-secondary);
}

.muted {
  margin: 4px 0 0;
  font-size: 13px;
  color: var(--text-secondary);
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

.checkbox-row {
  display: flex;
  align-items: center;
  gap: var(--space-2);
  font-size: 13px;
}

.warn-box {
  padding: var(--space-3);
  border-radius: var(--radius-input);
  border: 1px solid var(--status-warn-border);
  color: var(--status-warn);
  font-size: 13px;
}

.step-tabs { align-items: stretch; gap: 4px; padding: 4px; border-radius: var(--radius-btn); background: var(--surface-track); }
.step-tabs > button { flex: 1 1 auto; min-height: 36px; }
.step-tabs .active { background: var(--surface-panel); border: 1px solid var(--accent-border); font-weight: 600; }
.speaker-row { flex-wrap: wrap; align-items: center; }
.speaker-row > div { flex: 1 1 240px; min-width: 0; overflow-wrap: anywhere; }
.voice-only-bar { flex-wrap: wrap; }
.text-input { background: var(--surface-chrome); min-width: 0; min-height: 42px; }
.modal-sub { color: var(--text-secondary); }
</style>
