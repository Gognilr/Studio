import {flushPromises,mount} from '@vue/test-utils';
import {createPinia,setActivePinia} from 'pinia';
import {beforeEach,afterEach,expect,it,vi} from 'vitest';
import ProductionView from '../views/ProductionView.vue';
import App from '../App.vue';
import {useProductionStore} from '../stores/production';
import {useEditorStore} from '../stores/editor';
import {useImportSessionStore} from '../stores/session';
const {invoke,onCloseRequested}=vi.hoisted(()=>({invoke:vi.fn(),onCloseRequested:vi.fn()}));
vi.mock('@tauri-apps/api/core', () => ({invoke:async (cmd:string,...args:unknown[])=>{
  const r=await invoke(cmd,...args);
  return cmd==='job_start' && r?.ok ? {...r,data:{...r.data,start_request_id:(args[0] as {req:{request_id:string}}).req.request_id}} : r;
}}));
vi.mock('@tauri-apps/api/window',()=>({getCurrentWindow:()=>({onCloseRequested})}));
const lock={project_id:'fiction',base_revision:3,draft_seq:9};
const job={job_id:'j-1',project_id:'fiction',revision:3,kind:'full_render',state:'running',attempt:1,last_seq:1,error_code:null};
const ack=(data:unknown)=>({ok:true,data,revision:3,draft_seq:9});
const ev=(seq:number,status:string)=>({v:1,job_id:'j-1',project_id:'fiction',revision:3,seq,status,stage:'render',done:0,total:null,event:'job',at_ms:1000*seq});
let pinia:ReturnType<typeof createPinia>;
beforeEach(()=>{pinia=createPinia();setActivePinia(pinia);vi.stubGlobal('__TAURI_INTERNALS__',{});invoke.mockReset().mockResolvedValue(ack([]));onCloseRequested.mockReset().mockResolvedValue(()=>{});vi.useFakeTimers()});
afterEach(()=>{vi.clearAllTimers();vi.useRealTimers();vi.unstubAllGlobals()});
function fixture(){
 const e=useEditorStore(),s=useImportSessionStore();
 e.loadStressFixture(3);for(const u of e.units)u.reviewed=true;e.saveState='saved';
 s.speakers=[{id:'a',name:'虚构',role:'虚构',authorized:true,speakerRev:1,grant:{scope:'delivery',keep_playback:true,expires_unix:null},referenceText:'测试',noiseWarning:false,sampleDurationMs:4000}];s.selectedSpeakerId='a';e.projectId='fiction';e.activeRevision=3;e.draftSeq=9;e.saveState='saved';
 const p=useProductionStore();p.resetForProject(false);return p;
}
it('keeps j-1 through repeated outages, no-change reconnect, pause/resume and unconfirmed cancellation',async()=>{
 const p=fixture(); const v=mount(ProductionView); const btn=(t:string)=>v.findAll('button').find(x=>x.text()===t);
 invoke.mockResolvedValueOnce(ack(job)).mockResolvedValueOnce(ack([ev(1,'running')]));
 await btn('开始全课制作')!.trigger('click');await flushPromises();
 invoke.mockRejectedValueOnce(Error('断线'));await vi.advanceTimersByTimeAsync(1000);
 expect(p.isActiveJob).toBe(true);expect(p.activeJobId).toBe('j-1');expect(p.lastSeq).toBe(1);expect(v.find('[role=progressbar]').exists()).toBe(false);
 expect(await p.startBackendJob()).toBe(false);expect(btn('取消后续制作')).toBeTruthy();
 invoke.mockRejectedValueOnce(Error('再次断线'));await btn('重新核取任务事件')!.trigger('click');await flushPromises();expect(p.isActiveJob).toBe(true);
 invoke.mockResolvedValueOnce(ack([]));await p.refreshNativeJob();expect(p.state).toBe('running');
 invoke.mockResolvedValueOnce(ack(true));await p.requestNativeControl('pause');expect(p.state).toBe('running');
 invoke.mockResolvedValueOnce(ack([ev(2,'paused')]));await p.refreshNativeJob();expect(p.state).toBe('paused');
 invoke.mockResolvedValueOnce(ack(true));await p.requestNativeControl('resume');expect(p.state).toBe('paused');
 invoke.mockResolvedValueOnce(ack([ev(3,'running')]));await p.refreshNativeJob();
 invoke.mockRejectedValueOnce(Error('取消结果未知'));await p.requestNativeControl('cancel');expect(p.isActiveJob).toBe(true);expect(p.state).toBe('blocked');
 invoke.mockResolvedValueOnce(ack([ev(4,'cancelled')]));await p.refreshNativeJob();expect(p.isActiveJob).toBe(false);expect(p.state).toBe('cancelled');expect(p.canReview).toBe(false);v.unmount();
});
it.each(['speaker','draft'])('cannot drop original owner on %s change, reset, or late old success',async change=>{
 const p=fixture();invoke.mockResolvedValueOnce(ack(job)).mockResolvedValueOnce(ack([ev(1,'running')]));await p.startBackendJob();
 let resolve!:(v:unknown)=>void;invoke.mockImplementationOnce(()=>new Promise(r=>{resolve=r}));const late=p.refreshNativeJob();
 if(change==='speaker')useImportSessionStore().selectedSpeakerId=null;else useEditorStore().draftSeq++;
 p.resetForProject(false);expect(p.activeJobId).toBe('j-1');expect(p.isActiveJob).toBe(true);expect(await p.startBackendJob()).toBe(false);
 resolve(ack([ev(2,'succeeded')]));await late;expect(p.canReview).toBe(false);expect(p.canSubmitNative).toBe(false);
 invoke.mockResolvedValueOnce(ack(true));await p.requestNativeControl('cancel');
 expect(invoke).toHaveBeenCalledWith('job_control',{req:expect.objectContaining({...lock,body:{action:'cancel',job_id:'j-1'}})});
 invoke.mockResolvedValueOnce(ack({...job,state:'cancelled',last_seq:2}));await p.refreshNativeJob();expect(p.isActiveJob).toBe(false);
 expect(invoke.mock.calls.some(([c])=>c==='media_run_qc')).toBe(false);
});
it('reopen adopts running identity before reading; native close and unload veto loss until terminal',async()=>{
 const app=mount(App,{global:{plugins:[pinia]}});await flushPromises();const p=fixture();
 invoke.mockRejectedValueOnce(Error('offline'));await p.restoreBackendJob(lock,job);expect(p.isActiveJob).toBe(true);
 const cancel=vi.fn();await onCloseRequested.mock.calls[0]![0]({preventDefault:cancel});expect(cancel).toHaveBeenCalled();
 const unload=new Event('beforeunload',{cancelable:true});window.dispatchEvent(unload);expect(unload.defaultPrevented).toBe(true);
 invoke.mockResolvedValueOnce(ack([ev(1,'running'),ev(2,'cancelled')]));await p.refreshNativeJob();expect(p.isActiveJob).toBe(false);app.unmount();
});
it('retains a delayed successful start ID even when material changes before the reply',async()=>{
 const p=fixture();let resolve!:(x:unknown)=>void;
 invoke.mockImplementationOnce(()=>new Promise(r=>{resolve=r}));const started=p.startBackendJob();
 useEditorStore().draftSeq++;p.resetForProject(false);
 expect(p.isActiveJob).toBe(true);expect(await p.startBackendJob()).toBe(false);
 resolve(ack(job));expect(await started).toBe(false);expect(p.activeJobId).toBe('j-1');expect(p.materialChanged).toBe(true);
 invoke.mockResolvedValueOnce(ack({...job,state:'failed',last_seq:2}));await p.refreshNativeJob();
 expect(p.isActiveJob).toBe(false);expect(p.canReview).toBe(false);
});
