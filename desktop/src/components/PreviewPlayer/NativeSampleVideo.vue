<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { useNativeSampleStore } from '../../stores/sample';
import { useEditorStore } from '../../stores/editor';
import { loadSampleStream } from '../../ipc/sampleStream';
import type { SampleStreamInfo } from '../../ipc/client';

const sample = useNativeSampleStore(), editor = useEditorStore();
const video = ref<HTMLVideoElement | null>(null), url = ref('');
const info = ref<SampleStreamInfo | null>(null), error = ref('');
const playing=ref(false),muted=ref(false);
async function togglePlay(){
  const v=video.value, token=ticket;
  if(!v || !scope.value || !url.value)return;
  if(!v.paused){v.pause();return;}
  try{await v.play();}catch{if(token===ticket && video.value===v)playbackFailed();}
}
const busy = ref(false), progress = ref(0), currentMs = ref(0), rate = ref(1);
let ticket = 0;
const scope = computed(() => sample.playable && sample.playbackLock && sample.result ?
  JSON.stringify([sample.playbackLock, sample.result.job_id]) : '');
function clearMedia() {
  ++ticket;playing.value=false;
  const oldUrl = url.value;
  url.value = '';
  if (video.value) { video.value.pause(); video.value.removeAttribute('src'); video.value.load(); }
  if (oldUrl) URL.revokeObjectURL(oldUrl);
  info.value = null;
  error.value = '';
  busy.value = false;
  currentMs.value = progress.value = 0;
}
async function load() {
  clearMedia();
  if (!scope.value || !sample.playbackLock || !sample.result) return;
  const token = ticket, key = scope.value, lock = {...sample.playbackLock}, receipt = {...sample.result};
  const current = () => token === ticket && key === scope.value;
  busy.value = true;
  try {
    if (typeof URL.createObjectURL !== 'function') throw Error('此环境不支持内嵌视频，请使用系统播放器。');
    const result = await loadSampleStream(lock, receipt, current, (loaded,total) => {
      if (current()) progress.value = Math.floor(loaded * 100 / total);
    });
    if (!current() || !result) return;
    info.value = result.info;
    url.value = URL.createObjectURL(result.blob);
  } catch (e) {
    if (current()) error.value = e instanceof Error ? e.message : '无法加载代表片，请使用系统播放器。';
  } finally { if (current()) busy.value = false; }
}
watch(scope, () => void load(), { immediate: true, flush: 'sync' });
onBeforeUnmount(clearMedia);
watch(() => editor.isPlaying, playing => { if (playing) video.value?.pause(); });
function updateTime() {
  if (video.value) currentMs.value = Math.round(video.value.currentTime * 1000);
}
function selectRate(event: Event) {
  rate.value = Number((event.target as HTMLSelectElement).value);
  if (video.value) video.value.playbackRate = rate.value;
}
function seek(ms: number) {
  if (video.value && info.value && Number.isFinite(video.value.duration)) {
    video.value.currentTime = Math.max(0, Math.min(video.value.duration, ms / 1000));
    updateTime();
  }
}
function waveSeek(e: Event) { seek(Number((e.target as HTMLInputElement).value)); }
function playbackFailed() {
  if (!url.value) return;
  clearMedia();
  error.value = '当前内嵌播放器不能解码此代表片，请使用系统播放器。';
}
const activeCue = computed(() => info.value?.cues.find(c => c.start_ms <= currentMs.value && currentMs.value < c.end_ms));
watch(()=>activeCue.value?.scene_id,id=>{if(id && editor.selectedUnitId!==id && editor.units.some(u=>u.id===id))editor.selectUnit(id);});
const wavePeaks = computed(() => {
  const peaks = info.value?.peaks ?? [];
  const stride = Math.max(1, Math.ceil(peaks.length / 256));
  return Array.from({length:Math.ceil(peaks.length / stride)}, (_,i) =>
    Math.max(...peaks.slice(i * stride,(i+1)*stride)));
});
const played = computed(() => info.value ? Math.min(100,currentMs.value * 100 / info.value.duration_ms) : 0);
function formatTime(ms:number) { const secs = Math.floor(ms/1000);return `${Math.floor(secs/60).toString().padStart(2,'0')}:${(secs%60).toString().padStart(2,'0')}`; }
</script>
<template>
  <div v-if="sample.playable" class="native-video">
    <p v-if="busy" role="status">正在读取并校验原生 MP4 字节 · {{ progress }}%</p>
    <div v-if="error" role="alert" class="stream-error">
      <span>{{ error }}</span>
      <button type="button" class="btn-secondary" :disabled="busy" @click="load()">重新加载内嵌播放</button>
    </div>
    <template v-if="url && info">
      <video ref="video" :src="url" :muted="muted" preload="metadata" playsinline
        aria-label="已校验的本机代表片视频" @timeupdate="updateTime" @seeked="updateTime"
        @loadedmetadata="() => { if (video) video.playbackRate = rate; updateTime(); }"
        @play="playing=true; editor.isPlaying = false" @pause="playing=false" @ended="playing=false" @error="playbackFailed" />
      <div class="transport">
        <button type="button" @click="togglePlay">{{ playing ? '暂停视频' : '播放视频' }}</button>
        <button type="button" :aria-pressed="muted" @click="muted=!muted">{{ muted ? '取消静音' : '静音' }}</button>
        <span>{{ formatTime(currentMs) }} / {{ formatTime(info.duration_ms) }}</span>
        <label>速度 <select :value="rate" @change="selectRate" aria-label="代表片播放速率">
          <option :value="0.75">0.75×</option><option :value="1">1×</option><option :value="1.25">1.25×</option>
          <option :value="1.5">1.5×</option><option :value="2">2×</option>
        </select></label>
      </div>
      <div class="wave-area" aria-label="实测音频波形">
        <div class="wave-bars" aria-hidden="true">
          <span v-for="(v,i) in wavePeaks" :key="i" :class="{played: (i+1)*100/wavePeaks.length <= played}" :style="{height: Math.max(1,v*100) + '%'}" />
        </div>
        <input type="range" min="0" :max="info.duration_ms" step="1" :value="currentMs" @input="waveSeek" aria-label="实测波形时间定位" />
      </div>
      <p v-if="activeCue" class="caption" tabindex="0" aria-label="当前字幕，可滚动阅读全文" aria-live="off">{{ activeCue.text }}</p>
      <p v-else class="caption muted">该时间位置没有字幕。</p>
      <div class="cues" aria-label="代表片实际字幕时间轴">
        <button v-for="(cue,i) in info.cues" :key="i" type="button" class="cue" :aria-current="activeCue === cue ? 'true' : undefined"
          @click="seek(cue.start_ms)">
          <span>{{ formatTime(cue.start_ms) }} · {{ cue.scene_id }}</span><span>{{ cue.text }}</span>
        </button>
      </div>
      <p class="muted">以上是当前 MP4 的实际字幕时间和音频波形；代表片不等于全课通过机检或主审。</p>
    </template>
  </div>
</template>
<style scoped>
.native-video{display:grid;gap:8px;min-width:0;}
.native-video video{width:100%;max-height:360px;background:#111;aspect-ratio:16/9;border-radius:var(--radius-input);object-fit:contain;}
.transport,.stream-error{display:flex;justify-content:space-between;align-items:center;gap:8px;flex-wrap:wrap;}
.stream-error{padding:8px;border:1px solid var(--status-warn-border);color:var(--status-warn);}
.wave-area{display:grid;gap:4px;}
.wave-bars{height:36px;display:flex;align-items:center;gap:1px;background:var(--surface-track);overflow:hidden;}
.wave-bars span{flex:1;min-width:0;background:var(--text-secondary);}
.wave-bars span.played{background:var(--accent-primary);}
.wave-area input{width:100%;margin:0;}
.caption{margin:0;min-height:1.5em;padding:8px;background:var(--surface-chrome);border-radius:var(--radius-input);}
.cues{max-height:180px;overflow-y:auto;display:grid;gap:4px;}
.cue{display:grid;grid-template-columns:minmax(8em,auto) minmax(0,1fr);gap:8px;text-align:left;padding:8px;background:var(--surface-panel);color:var(--text-primary);border:1px solid var(--border-subtle);border-radius:var(--radius-input);overflow-wrap:anywhere;}
.cue[aria-current=true]{background:var(--surface-active-cue);border-color:var(--accent-border);}
.muted{color:var(--text-secondary);font-size:var(--text-aux);}

.native-video{gap:5px;}
.native-video video{display:block;height:clamp(96px,calc(100dvh - 505px),360px);min-width:0;}
.transport button,.transport select{min-height:32px;}
.wave-bars{height:14px;}
.caption,.native-video .caption{box-sizing:content-box;min-height:22px;max-height:44px;padding:4px 8px;font-size:14px;line-height:22px;overflow-y:auto;overflow-wrap:anywhere;}
.cues{max-height:clamp(78px,11vh,116px);overscroll-behavior:contain;}
.cue{min-height:36px;line-height:20px;align-items:start;}
.cue span:last-child{display:-webkit-box;-webkit-box-orient:vertical;-webkit-line-clamp:2;overflow:hidden;}
</style>
