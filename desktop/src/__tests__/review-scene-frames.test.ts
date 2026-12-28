import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import ReviewView from '../views/ReviewView.vue';
import { useImportSessionStore } from '../stores/session';
import { useEditorStore } from '../stores/editor';
import { useProductionStore } from '../stores/production';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({invoke:async (cmd:string,...args:unknown[])=>{
  const r=await invoke(cmd,...args);
  return cmd==='job_start' && r?.ok ? {...r,data:{...r.data,start_request_id:(args[0] as {req:{request_id:string}}).req.request_id}} : r;
}}));
const lock = { project_id:'p1', base_revision:3, draft_seq:9 };
const ack = (data:unknown) => ({ok:true, revision:3, draft_seq:9, data});
const frames = [
  {label:'开头', time_ms:1000, jpeg_base64:'/9j/2Q=='},
  {label:'末尾', time_ms:2500, jpeg_base64:'/9j/2Q=='},
];
async function fixture(){
  const editor=useEditorStore(),prod=useProductionStore();
  editor.loadStressFixture(3);
  const session=useImportSessionStore();
  session.speakers=[{id:'fixture-speaker',name:'虚构讲师',role:'虚构',authorized:true,referenceText:'虚构参考句',noiseWarning:false,sampleDurationMs:4000,grant:{scope:'delivery',keep_playback:true,expires_unix:null},speakerRev:1}];
  session.selectedSpeakerId='fixture-speaker';
  editor.saveState='saved';
  for(const u of editor.units)u.reviewed=true;
  editor.projectId=lock.project_id;
  editor.activeRevision=lock.base_revision;
  editor.draftSeq=lock.draft_seq;
  prod.resetForProject(false);
  const ids=editor.units.map(u=>u.id);
  invoke.mockResolvedValueOnce(ack({job_id:'j1',project_id:'p1',revision:3,kind:'full_render',state:'succeeded',last_seq:1}))
    .mockResolvedValueOnce(ack([{v:1,job_id:'j1',project_id:'p1',revision:3,seq:1,stage:'completion',status:'succeeded',done:3,total:3}]))
    .mockResolvedValueOnce(ack({passed:true,checked_units:3}))
    .mockResolvedValueOnce(ack({job_id:'j1',qc_receipt_id:'qc1',scene_ids:ids,reviewed:false}));
  expect(await prod.startBackendJob()).toBe(true);
  const view=mount(ReviewView);
  return {editor,prod,view,ids};
}
describe('native review scene thumbnails',()=>{
  beforeEach(()=>{setActivePinia(createPinia());invoke.mockReset();(window as any).__TAURI_INTERNALS__={};});
  afterEach(()=>{delete (window as any).__TAURI_INTERNALS__;});
  it('requests current scene and displays timestamped mock JPEG receipt without marking reviewed',async()=>{
    const {view,prod,ids}=await fixture();
    invoke.mockResolvedValueOnce(ack({scene_id:ids[0],frames}));
    await view.findAll('button').find(b=>b.text()==='查看此语段实帧')!.trigger('click');
    await flushPromises();
    expect(invoke).toHaveBeenLastCalledWith('media_review_scene',{req:expect.objectContaining({...lock,body:{job_id:'j1',scene_id:ids[0]}})});
    expect(view.findAll('.frame-grid img')).toHaveLength(2);
    expect(view.text()).toContain('开头 · 1.00 秒');
    expect(view.text()).toContain('末尾 · 2.50 秒');
    expect(prod.nativeSceneChecks).toEqual([]);
    expect(prod.canExportNative).toBe(false);
    await view.findAll('button').find(b=>b.text()==='收起语段实帧')!.trigger('click');
    expect(view.findAll('.frame-grid img')).toHaveLength(0);
    view.unmount();
  });
  it('drops late scene responses after QC receipt or project changes and rejects foreign responses',async()=>{
    const {view,prod,editor,ids}=await fixture();
    let resolve!: (receipt:unknown)=>void;
    invoke.mockReturnValueOnce(new Promise(r=>{resolve=r;}));
    await view.findAll('button').find(b=>b.text()==='查看此语段实帧')!.trigger('click');
    prod.nativeReceipt={...prod.nativeReceipt!,qc_receipt_id:'qc2'};
    resolve(ack({scene_id:ids[0],frames}));
    await flushPromises();
    expect(view.findAll('.frame-grid img')).toHaveLength(0);
    invoke.mockResolvedValueOnce(ack({scene_id:'foreign',frames}));
    await view.findAll('button').find(b=>b.text()==='查看此语段实帧')!.trigger('click');
    await flushPromises();
    expect(view.text()).toContain('未取得当前语段有效的实帧回执');
    expect(view.findAll('.frame-grid img')).toHaveLength(0);
    await view.findAll('button').find(b=>b.text()==='收起语段实帧')!.trigger('click');
    invoke.mockReturnValueOnce(new Promise(r=>{resolve=r;}));
    await view.findAll('button').find(b=>b.text()==='查看此语段实帧')!.trigger('click');
    editor.draftSeq=10;
    resolve(ack({scene_id:ids[0],frames}));
    await flushPromises();
    expect(view.findAll('.frame-grid img')).toHaveLength(0);
    expect(prod.canReview).toBe(false);
    view.unmount();
  });
});
it('carries real-branch receipt, job, revision, page, exact unit ID and old frame time, not a text search or a signoff',async()=>{
 setActivePinia(createPinia());invoke.mockReset();(window as any).__TAURI_INTERNALS__={};
 const {view,prod,editor,ids}=await fixture();const id=ids[1]!;
 invoke.mockResolvedValueOnce(ack({scene_id:id,frames}));
 await view.findAll('button').filter(b=>b.text()==='查看此语段实帧')[1]!.trigger('click');await flushPromises();
 await view.findAll('button').filter(b=>b.text()==='此处有问题，回到原句')[1]!.trigger('click');
 const a=view.emitted('locateFinding')?.[0]?.[0] as import('../ipc/reviewAnchor').ReviewAnchor;
 expect(a).toMatchObject({project:'p1',revision:3,seq:9,job:'j1',receipt:'qc1',page:editor.units[1]!.page,unit:id,time:2500});
 const {canLocate}=await import('../ipc/reviewAnchor');expect(canLocate(a,a,editor.units,ids)).toBe(true);
 expect(canLocate(a,{...a,seq:10},editor.units,ids)).toBe(false);expect(canLocate(a,a,editor.units.filter(x=>x.id!==id),ids)).toBe(false);
 expect(prod.nativeSceneChecks).toEqual([]);view.unmount();delete (window as any).__TAURI_INTERNALS__;
});
