<script setup lang="ts">
import { computed, ref, watch } from 'vue';
import { validBox, type Box } from '../ipc/teachingPlan';

const props=defineProps<{image:string; page:number; value:Box|null}>();
const emit=defineEmits<{change:[box:Box|null]}>();
const imageRef=ref<HTMLImageElement>(), start=ref<[number,number]|null>(null), loaded=ref(false), draft=ref<(number|null)[]>([null,null,null,null]);
watch(()=>props.image,()=>{loaded.value=false;start.value=null;});
watch(()=>props.value,v=>{draft.value=v?[...v]:[null,null,null,null];},{immediate:true});
const labels=['左边','上边','宽度','高度'];
const pending=computed(()=>draft.value.every(n=>typeof n==='number')&&validBox(draft.value as Box));
function point(e:PointerEvent):[number,number]|null{
  const r=imageRef.value?.getBoundingClientRect();if(!loaded.value||!r||r.width<=0||r.height<=0)return null;
  return [Math.round(Math.max(0,Math.min(1,(e.clientX-r.left)/r.width))*1920),Math.round(Math.max(0,Math.min(1,(e.clientY-r.top)/r.height))*1080)];
}
function down(e:PointerEvent){ if(e.button!==0)return;start.value=point(e);if(start.value)imageRef.value?.setPointerCapture?.(e.pointerId); }
function up(e:PointerEvent){const a=start.value,b=point(e);start.value=null;if(!a||!b)return;
  const v:Box=[Math.min(a[0],b[0]),Math.min(a[1],b[1]),Math.abs(a[0]-b[0]),Math.abs(a[1]-b[1])];if(validBox(v))emit('change',v);}
function numberAt(n:number,e:Event){const input=e.target as HTMLInputElement;draft.value[n]=input.value===''?null:input.valueAsNumber;emit('change',pending.value&&loaded.value?[...draft.value] as Box:null);}
</script>
<template>
 <div class="picker"><p>在第 {{page}} 页原图上拖出标注框，或填写相对于原图的坐标（1920 × 1080）。</p>
  <div class="image-wrap"><img ref="imageRef" :src="image" :alt="'第 '+page+' 页原图，手工标注位置'" draggable="false" @load="loaded=true" @error="loaded=false;emit('change',null)" @pointerdown="down" @pointerup="up" @pointercancel="start=null">
   <span v-if="value&&loaded" class="box" :style="{left:value[0]/19.2+'%',top:value[1]/10.8+'%',width:value[2]/19.2+'%',height:value[3]/10.8+'%'}"></span>
  </div>
  <div class="coords"><label v-for="(label,n) in labels" :key="label">{{label}}
   <input :value="draft[n]" type="number" :min="n<2?0:1" :max="n%2?1080:1920" :disabled="!loaded" @input="numberAt(n,$event)">
  </label></div>
 </div>
</template>
<style scoped>
.image-wrap{display:table;max-width:100%;position:relative;line-height:0}.image-wrap img{display:block;width:auto;max-width:100%;height:auto;max-height:320px;touch-action:none;cursor:crosshair;user-select:none}.box{position:absolute;pointer-events:none;border:2px solid var(--mark-orange);background:#c75b3915;box-sizing:border-box}.coords{display:flex;flex-wrap:wrap;gap:8px;margin-top:6px}.coords label{font-size:12px;display:grid}.coords input{width:5.5em}
</style>
