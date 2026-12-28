<script setup lang="ts">
import { computed } from 'vue';
import { useNativeSampleStore } from '../../stores/sample';
import { useEditorStore } from '../../stores/editor';
import NativeSampleVideo from './NativeSampleVideo.vue';
const sample = useNativeSampleStore(), editor = useEditorStore();
const extras = computed(()=>sample.extras);
const selected = computed(() => editor.selectedUnit);
function addCurrent() {
  const id = selected.value?.id;
  if (!id || sample.busy) return;
  sample.setExtras(extras.value.includes(id) ? extras.value.filter(x => x !== id) : [...extras.value, id]);
}
const duration = computed(() => Math.round((sample.result?.duration_ms ?? 0)/1000));
</script>
<template>
  <section class="native-sample studio-panel" aria-labelledby="native-sample-title">
    <div class="sample-head">
      <div>
        <h2 id="native-sample-title">本机代表片</h2>
        <details class="sample-explanation"><summary>抽查说明</summary><p>自动选择开场、术语与问答等代表语段，可额外加入当前段。制作真实音画样片并在此内嵌播放；不支持解码或较大文件可使用系统播放器。代表片不代表全课制作、机检或主审通过。</p></details>
      </div>
      <span class="status-pill" :class="sample.playable ? 'ok' : 'warn'">{{ sample.playable ? '已生成' : sample.status==='skipped' ? '已跳过，未核听' : sample.status==='stale' ? '原范围已过期' : '未生成' }}</span>
    </div>
    <details class="sample-options" :open="!sample.playable"><summary>抽查范围与操作</summary>
    <div class="sample-actions">
      <button class="btn-secondary" type="button" :disabled="!selected || sample.busy" :aria-pressed="selected ? extras.includes(selected.id) : false" @click="addCurrent">
        {{ selected && extras.includes(selected.id) ? '移除当前额外语段' : '将当前语段加入代表片' }}
      </button>
      <button class="btn-primary" type="button" :disabled="!sample.eligible || sample.busy" @click="sample.prepare(extras)">
        {{ sample.busy ? '正在等待本机回执…' : '制作代表片' }}
      </button>
      <button class="btn-secondary" type="button" :disabled="!sample.playable || sample.busy" @click="sample.replay()">在系统播放器打开代表片</button>
      <button v-if="!sample.busy && sample.status!=='skipped'" class="btn-secondary" @click="sample.skip()">跳过本次样片</button>
    </div>
    <p v-if="extras.length">额外选段：{{ extras.join('、') }}</p>
    </details>
    <p v-if="!sample.eligible">{{ sample.playable ? '已核验的原有代表片仍可播放；制作新样片须另行导入并授权讲师录音。' : '请先恢复课件来源、授权讲师并核对全部讲稿，再制作代表片。' }}</p>
    <p v-if="sample.playable && sample.result" role="status">可播放 · 约 {{ duration }} 秒 · {{ sample.result.scene_ids.length }} 段 · 未作人工核听确认</p>
    <p v-if="sample.error" class="sample-error" role="alert">{{ sample.error }}</p>
    <NativeSampleVideo v-if="sample.playable" />
  </section>
</template>
<style scoped>
.native-sample { display:grid;gap:8px;margin-bottom:12px; }
.sample-head,.sample-actions { display:flex; flex-wrap:wrap;align-items:center;gap:8px 12px; }
.sample-head {justify-content:space-between;}
.sample-head > div { flex:1 1 220px; min-width:0;}
.sample-head h2 {margin:0;font-size:var(--text-heading);}
.native-sample p {margin:0;color:var(--text-secondary);font-size:var(--text-aux);overflow-wrap:anywhere;}
.native-sample .sample-error { color:var(--status-block); }
.sample-head > div{display:flex;align-items:baseline;gap:12px;flex-wrap:wrap;}
.sample-options summary{cursor:pointer;min-height:32px;line-height:32px;font-weight:600;}
.sample-explanation summary{cursor:pointer;color:var(--text-secondary);}
.sample-explanation[open]{flex-basis:100%;}
.native-sample{min-width:0;margin-bottom:0;align-content:start;}
</style>
