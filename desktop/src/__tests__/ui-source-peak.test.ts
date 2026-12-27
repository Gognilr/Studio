import { describe,it,expect } from 'vitest';
import { mount } from '@vue/test-utils';
import { createPinia,setActivePinia } from 'pinia';
import { wavPeak } from '../components/PreviewPlayer/pcmPeak';
import PreviewPlayer from '../components/PreviewPlayer/PreviewPlayer.vue';
import { useEditorStore } from '../stores/editor';
import { displayStage, displayLogStage, displayStatus } from '../productionDisplay';

function wave(samples:number[], override?:(view:DataView)=>void) {
  const a=new Uint8Array(44+2*samples.length), v=new DataView(a.buffer);
  const tag=(s:string,i:number)=>a.set(new TextEncoder().encode(s),i);
  tag('RIFF',0); v.setUint32(4,a.length-8,true); tag('WAVEfmt ',8);
  v.setUint32(16,16,true);v.setUint16(20,1,true);v.setUint16(22,1,true);
  v.setUint32(24,8000,true);v.setUint32(28,16000,true);v.setUint16(32,2,true);v.setUint16(34,16,true);
  tag('data',36);v.setUint32(40,samples.length*2,true);
  samples.forEach((n,i)=>v.setInt16(44+i*2,n,true));override?.(v);
  return 'data:audio/wav;base64,'+btoa(String.fromCharCode(...a));
}
describe('UI measurements and labels',()=>{
  it('reports the source PCM peak, including digital silence and signed full scale',()=>{
    expect(wavPeak(wave([0,0,0]))).toBe(0);
    expect(wavPeak(wave([0,16384,0,-16384]))).toBe(0.5);
    expect(wavPeak(wave([0,-32768,0]))).toBe(1);
  });
  it('cannot report a peak from truncated or inconsistent PCM, a non-WAV or an empty clip',()=>{
    for(const a of [null,'demo','data:audio/wav;base64,!!',wave([]),wave([1],v=>v.setUint32(40,10,true)),wave([1],v=>v.setUint16(20,3,true)),wave([1],v=>v.setUint16(32,4,true))]) expect(wavPeak(a)).toBeNull();
  });
  it('reads only the current clip, never demonstration or stale normalized peaks',async()=>{
    setActivePinia(createPinia());const editor=useEditorStore();editor.loadDefaultDemo();
    const original=editor.units[0]!;
    const unit={...original,peaks:[0.99],audioDataUrl:wave([16384])};
    const w=mount(PreviewPlayer,{props:{slide:null,unit,mode:'sample',isPlaying:false,playbackRate:1,subtitleMode:'soft_track',showSubtitles:true,annotations:[]}});
    const hud=()=>w.get('.clip-measure').text();
    expect(hud()).toContain('50% 满幅');
    await w.setProps({unit:{...unit,audioDataUrl:wave([0])}});expect(hud()).toContain('0% 满幅');
    await w.setProps({unit:{...unit,audioDataUrl:undefined},isPlaying:true});expect(hud()).toContain('暂无数据');
    await w.setProps({unit:{...unit,audioDataUrl:'data:audio/wav;base64,!!'},isPlaying:false});expect(hud()).toContain('暂无数据');w.unmount();
  });
  it('translates known stage and status codes, without displaying unknown free-text event fields',()=>{
    expect(displayStage('mux')).toBe('章节与全课封装');expect(displayStatus('failed')).toBe('失败');
    expect(displayStage('upcoming')).toBe('upcoming');expect(displayStatus('constructor')).toBe('未知状态'); expect(displayLogStage('private_token')).toBe('未知阶段');
  });
});
