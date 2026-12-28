<script setup lang="ts">
import { handleModalKeydown } from '../components/shell/modalKeyboard';
import { onBeforeUnmount, onMounted, ref, watch } from 'vue';
import { useProductionStore } from '../stores/production';
import { useImportSessionStore } from '../stores/session';

const props = defineProps<{
  triggerEl: HTMLElement | null;
}>();

const emit = defineEmits<{
  close: [];
  continueEditCopy: [];
}>();

const prod = useProductionStore();
const session = useImportSessionStore();
const dialogRef = ref<HTMLElement | null>(null);
const folderNotice = ref(false);
const confirmedOverwrite = ref(false);
const bundleName = ref('课程交付');
watch(() => [prod.collisionStrategy, prod.canPreviewDemo], () => { confirmedOverwrite.value = false; });

function closeAndRestoreFocus() {
  if (prod.canExportNative && prod.nativeBusy) return;
  prod.exportPlan=null;
  emit('close');
  props.triggerEl?.focus();
}

function handleKeydown(e: KeyboardEvent) {
  handleModalKeydown(e, dialogRef.value, closeAndRestoreFocus);
}

onMounted(() => {
  window.addEventListener('keydown', handleKeydown, true);
  dialogRef.value?.focus();
});

onBeforeUnmount(() => {
  window.removeEventListener('keydown', handleKeydown, true);
});
</script>

<template>
  <div v-if="prod.canExportNative" class="modal-backdrop" @click.self="closeAndRestoreFocus">
    <div ref="dialogRef" class="modal-card" role="dialog" aria-modal="true" aria-labelledby="native-export-title" tabindex="-1" @keydown.stop>
      <header class="modal-header"><h2 id="native-export-title" class="modal-title">导出真实交付包</h2></header>
      <div class="modal-body export-stack">
        <p v-if="prod.exportUnconfirmed" role="status">写出结果待核对，不会自动重写。关闭后可从「查看导出历史」核对已写出的交付包。</p>
        <template v-else-if="!prod.nativeExport">
          <p>下列是本机当前已核验的文件。选目录后将显示实际另存位置，确认才写出。</p>
          <ul class="manifest-list"><li v-for="f in prod.nativeReceipt?.source_files" :key="f.relative_path">{{f.relative_path}} · {{f.bytes}} 字节</li></ul>
          <p>另生成复核回执 review.json 和交付索引 delivery-index.json，两个文件的大小在写出时确定。</p>
          <p v-if="prod.exportPlan" role="status">实际目标：{{prod.exportPlan.target}}。如该位置变化将停止，不覆盖。</p>
          <label>交付包名称 <input v-model="bundleName" class="native-text" :disabled="prod.nativeBusy" /></label>
        </template>
        <div v-else-if="prod.nativeExport" class="done-box">
          <strong>本机交付清单已返回</strong>
          <p class="done-file">{{ prod.nativeExport.target_dir }}</p>
          <p v-if="prod.nativeExport.history_recorded === false" role="status">文件已写出，但本机历史登记尚未确认。请保留交付索引。<button type="button" class="btn-secondary" :disabled="prod.nativeBusy" @click="prod.retryNativeHistory()">只补记历史，不重新导出</button></p>
          <ul class="manifest-list"><li v-for="file in prod.nativeExport.index.files" :key="file.relative_path">{{ file.relative_path }} · {{ file.bytes }} 字节</li></ul>
        </div>
        <p v-if="prod.lastBackendError" role="alert">{{ prod.lastBackendError }}</p>
      </div>
      <footer class="modal-footer">
        <button type="button" class="btn-secondary" :disabled="prod.nativeBusy" @click="closeAndRestoreFocus">关闭</button>
        <button v-if="!prod.exportUnconfirmed && !prod.nativeExport" class="btn-primary" type="button" :disabled="prod.nativeBusy || !bundleName.trim()" @click="prod.exportNative(bundleName)">{{ prod.nativeBusy ? '等待本机回执…' : prod.exportPlan?.name===bundleName.trim() ? '确认写出本次清单' : '选择目录并预检' }}</button>
      </footer>
    </div>
  </div>
  <div v-else-if="prod.canPreviewDemo" class="modal-backdrop" @click.self="closeAndRestoreFocus">
    <div
      ref="dialogRef"
      class="modal-card"
      role="dialog"
      aria-modal="true"
      aria-labelledby="export-sheet-title"
      tabindex="-1"
      @keydown.stop
    >
      <header class="modal-header">
        <div>
          <h2 id="export-sheet-title" class="modal-title">交付清单与导出（M1 模拟）</h2>
          <p class="modal-sub">目标目录：{{ session.outputDir }}</p>
        </div>
        <button type="button" class="btn-ghost" aria-label="关闭导出弹窗" @click="closeAndRestoreFocus">
          关闭
        </button>
      </header>

      <div class="modal-body export-stack">
        <template v-if="!prod.demoExportCompleted">
          <div class="manifest-box">
            <strong>预计交付成品（模拟估算约 68.4 MB）</strong>
            <ul class="manifest-list">
              <li>1080p 课程成片（MP4 · 仅模拟清单，不写真实视频）</li>
              <li>时间轴字幕文件（SRT）与复核签名回执（review.json）</li>
              <li>已排除项：原始临时音频缓存、未授权云端草稿</li>
            </ul>
          </div>

          <div v-if="prod.duplicateFileDetected" class="collision-box" role="alert">
            <strong>演示情形：同名文件已存在</strong>
            <p class="muted">默认另存新版本，避免静默覆盖已有交付件。</p>
            <div class="radio-group">
              <label class="radio-opt">
                <input v-model="prod.collisionStrategy" type="radio" value="new_version" />
                <span>另存新版本（推荐）</span>
              </label>
              <label class="radio-opt">
                <input v-model="prod.collisionStrategy" type="radio" value="rename" />
                <span>自定义重命名</span>
              </label>
              <label class="radio-opt">
                <input v-model="prod.collisionStrategy" type="radio" value="overwrite" />
                <span>覆盖同名文件</span>
              </label>
            </div>
            <label v-if="prod.collisionStrategy === 'overwrite'" class="radio-opt">
              <input v-model="confirmedOverwrite" type="checkbox" />
              <span>确认演示覆盖同名文件（不会写入磁盘）</span>
            </label>
          </div>
        </template>

        <div v-else class="done-box">
          <span class="status-pill ok">模拟导出流程已完成（M1 不登记真实成片）</span>
          <p class="done-file">{{ prod.exportedFileName }}</p>
          <p v-if="folderNotice" class="muted">
            演示模式未写入任何文件，不会打开系统文件夹。
          </p>
        </div>
      </div>

      <footer class="modal-footer">
        <template v-if="!prod.demoExportCompleted">
          <button type="button" class="btn-secondary" @click="closeAndRestoreFocus">取消</button>
          <button type="button" class="btn-primary" :disabled="prod.collisionStrategy === 'overwrite' && !confirmedOverwrite" @click="prod.runSimulatedExport(confirmedOverwrite)">
            确认模拟导出
          </button>
        </template>
        <template v-else>
          <button type="button" class="btn-secondary" @click="folderNotice = true">
            打开输出文件夹
          </button>
          <button type="button" class="btn-primary" @click="emit('continueEditCopy'); closeAndRestoreFocus()">
            返回编辑示例
          </button>
        </template>
      </footer>
    </div>
  </div>
</template>

<style scoped>
.native-text { min-width:0; border:1px solid var(--border-subtle); border-radius:var(--radius-input); padding:8px; background:var(--surface-panel);color:var(--text-primary); }
.modal-title {
  margin: 0;
  font-size: 18px;
}

.modal-sub {
  margin: 4px 0 0;
  font-size: 13px;
  color: var(--text-secondary);
}

.export-stack {
  display: flex;
  flex-direction: column;
  gap: var(--space-4);
}

.manifest-box,
.collision-box,
.done-box {
  padding: var(--space-4);
  border-radius: var(--radius-input);
  background: var(--surface-track);
  border: 1px solid var(--border-subtle);
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.collision-box {
  border-color: var(--status-warn-border);
}

.manifest-list {
  margin: 4px 0 0;
  padding-left: 18px;
  font-size: 13px;
  color: var(--text-secondary);
}

.radio-group {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-4);
  font-size: 13px;
}

.radio-opt {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.done-file {
  margin: 4px 0 0;
  font-weight: 600;
}

.muted {
  margin: 0;
  font-size: 12px;
  color: var(--text-secondary);
}

.manifest-box { background: var(--surface-panel); }
.manifest-list { padding-inline-start: 22px; }
.manifest-list > li { padding: 5px 0; overflow-wrap: anywhere; }
.manifest-list > li + li { border-top: 1px solid var(--border-subtle); }
.radio-opt { min-height: 34px; border-radius: var(--radius-input); background: var(--surface-panel); padding: 4px 8px; }
.done-file, .modal-sub { overflow-wrap: anywhere; }
</style>
