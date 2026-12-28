
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { useProductionStore } from '../stores/production';

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke }));

const lock = { project_id: 'project-1', base_revision: 3, draft_seq: 9 };
const job = {
  job_id: 'j-1', project_id: lock.project_id, revision: lock.base_revision, kind: 'full_render',
  state: 'blocked', attempt: 1, last_seq: 1, error_code: 'FULL_RENDER_UNAVAILABLE',
};
const event = {
  v: 1, job_id: job.job_id, project_id: lock.project_id, revision: 3, seq: 1,
  stage: 'preflight', status: 'blocked', done: 0, total: 3, event: job.error_code,
};
const ack = (data: unknown) => ({ ok: true, data, revision: 3, draft_seq: 9 });

function realProject() {
  const editor = useEditorStore();
  editor.loadStressFixture(3);
  const session=useImportSessionStore();
  session.speakers=[{id:'fixture-speaker',name:'虚构讲师',role:'虚构',authorized:true,referenceText:'虚构参考句',noiseWarning:false,sampleDurationMs:4000,grant:{scope:'delivery',keep_playback:true,expires_unix:null},speakerRev:1}];
  session.selectedSpeakerId='fixture-speaker';
  editor.saveState='saved';
  for (const unit of editor.units) unit.reviewed = true;
  editor.projectId = lock.project_id;
  editor.activeRevision = lock.base_revision;
  editor.draftSeq = lock.draft_seq;
  const prod = useProductionStore();
  prod.resetForProject(false);
  return prod;
}

describe('production and review entry points', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    invoke.mockReset();localStorage.clear();
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
  });
  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });


 const runJob={...job,state:'running',error_code:null};
 const running={...event,status:'running',stage:'voice',event:'processing_unit',at_ms:0};
 const inspect=(name:string,p:any)=>console.log(name,JSON.stringify({state:p.state,job:p.activeJobId,protected:p.isActiveJob,restart:p.canStartNative,material:p.materialChanged,unresolved:p.unresolvedJob,canReview:p.canReview,cmd:invoke.mock.calls.map(x=>x[0])}));
 it.each(['reply lost','malformed ack','conflict'])('R08 unknown job start result %s',async(mode)=>{
  const p=realProject();
  if(mode==='reply lost')invoke.mockRejectedValueOnce(new Error('reply lost after native enqueue'));
  if(mode==='malformed ack')invoke.mockResolvedValueOnce({...ack(runJob),draft_seq:10});
  if(mode==='conflict')invoke.mockResolvedValueOnce({ok:false,error:{code:'PREVIOUS_WORKER_ACTIVE',message:'本课原任务尚未确认结束；未启动新任务。请先核取原任务状态。'}});
  expect(await p.startBackendJob()).toBe(false);
  await p.refreshNativeJob();inspect('job_start '+mode,p);
  expect(p.isActiveJob,'still unresolved').toBe(true);
 });
 

 const req=()=>invoke.mock.calls.find(x=>x[0]==='job_start')![1].req.request_id as string;
 const lookup=(token:string,disposition:string,j:unknown,seq:number|null=9)=>ack({start_request_id:token,disposition,job:j,owner_draft_seq:seq});
 const starts=()=>invoke.mock.calls.filter(x=>x[0]==='job_start').length;
 async function dropped(){const p=realProject();invoke.mockRejectedValueOnce(Error('dropped after enqueue'));
    expect(await p.startBackendJob()).toBe(false);expect(starts()).toBe(1);return p;}
 it('fenced absence permits manual retry, never launches automatically; explicit native rejection is recoverable',async()=>{
    const p=await dropped(),id=req();
    invoke.mockResolvedValueOnce(lookup(id,'absent',null,null));await p.refreshNativeJob();
    expect(p.isActiveJob).toBe(false);expect(p.canStartNative).toBe(true);expect(starts()).toBe(1);
    invoke.mockResolvedValueOnce({ok:false,error:{code:'REVISION_CONFLICT',message:'版本已改，未送达'}});
    expect(await p.startBackendJob()).toBe(false);expect(p.isActiveJob).toBe(false);expect(starts()).toBe(2);
    expect(invoke.mock.calls.filter(x=>x[0]==='job_start')[1]![1].req.request_id).not.toBe(id);
 });
 it('rejects a valid-looking same-project stale launch acknowledgement and rejects crossed lookup tokens',async()=>{
    const p=realProject();
    invoke.mockResolvedValueOnce(ack({...runJob,start_request_id:'expired-request'}));await p.startBackendJob();
    expect(p.unresolvedJob).toBe(true);expect(p.activeJobId).toBeNull();
    for(const response of [lookup('expired-request','absent',null,null),lookup(req(),'owned',{...runJob,project_id:'x'}),
        lookup(req(),'owned',runJob,10),lookup(req(),'unknown',null,null)]){
        invoke.mockResolvedValueOnce(response);await p.refreshNativeJob();expect(p.isActiveJob).toBe(true);expect(p.activeJobId).toBeNull();
    }
    invoke.mockResolvedValueOnce(lookup(req(),'owned',runJob)).mockResolvedValueOnce(ack([running]));await p.refreshNativeJob();
    expect(p.activeJobId).toBe('j-1');expect(p.lastSeq).toBe(1);expect(starts()).toBe(1);
    invoke.mockResolvedValueOnce(ack([]));await p.refreshNativeJob();expect(p.isActiveJob).toBe(true);
    invoke.mockResolvedValueOnce(ack([{...running,status:'cancelled',seq:2}]));await p.refreshNativeJob();expect(p.isActiveJob).toBe(false);
    console.log('reconnected owner=j-1 cursor=',p.lastSeq,' actual start IPC=',starts(),' active=',p.isActiveJob);
 });
 it('new store reopens an uncertain attempt after draft/lecturer change, never renders or inherits an old review',async()=>{
    const p=await dropped(),id=req(),s=useImportSessionStore();s.speakers.push({...s.speakers[0]!,id:'second'});s.selectSpeaker('second');
    useEditorStore().draftSeq++;p.resetForProject(false);expect(p.unresolvedJob).toBe(true);expect(p.materialChanged).toBe(true);
    setActivePinia(createPinia());const q=realProject();expect(q.restoreStartIntent('other-project')).toBe(false);
    expect(q.restoreStartIntent(lock.project_id)).toBe(true);expect(q.materialChanged).toBe(true);
    invoke.mockResolvedValueOnce(lookup(id,'owned',runJob));await q.refreshNativeJob();
    expect(q.activeJobId).toBe('j-1');expect(q.isActiveJob).toBe(true);
    invoke.mockRejectedValueOnce(Error('cancel acknowledgement lost'));await q.requestNativeControl('cancel');
    expect(q.isActiveJob).toBe(true);
    invoke.mockResolvedValueOnce(ack({...runJob,state:'succeeded',last_seq:2}));await q.refreshNativeJob();
    expect(q.isActiveJob).toBe(false);expect(q.canReview).toBe(false);expect(q.restoreStartIntent(lock.project_id)).toBe(false);expect(starts()).toBe(1);
 });
 it('a different input is a blocker not an owned candidate; explicit cancel stays fenced until native confirms absence',async()=>{
    const p=await dropped(),id=req();
    invoke.mockResolvedValueOnce(lookup(id,'other',{...runJob,revision:2,job_id:'prior-job'},7));await p.refreshNativeJob();
    expect(p.activeJobId).toBeNull();expect(p.canReview).toBe(false);expect(p.canStartNative).toBe(false);
    invoke.mockRejectedValueOnce(Error('no cancel receipt'));await p.requestNativeControl('cancel');
    expect(invoke.mock.lastCall![1].req).toMatchObject({base_revision:2,draft_seq:7,body:{job_id:'prior-job',action:'cancel'}});
    expect(p.isActiveJob).toBe(true);expect(await p.startBackendJob()).toBe(false);
    invoke.mockResolvedValueOnce(lookup(id,'absent',null,null));await p.refreshNativeJob();
    expect(p.isActiveJob).toBe(false);expect(starts()).toBe(1);
 });
 it('timeout permits lookup, fenced missing cannot be resurrected by a delayed start success',async()=>{
    vi.useFakeTimers();
    try{
     const p=realProject();let finish!:(v:unknown)=>void;
     invoke.mockImplementationOnce(()=>new Promise(r=>{finish=r}));const waiting=p.startBackendJob(),id=req();
     expect(p.isActiveJob).toBe(true);await vi.advanceTimersByTimeAsync(10001);expect(await waiting).toBe(false);
     expect(p.isActiveJob).toBe(true);invoke.mockResolvedValueOnce(lookup(id,'absent',null,null));await p.refreshNativeJob();
     finish(ack({...runJob,start_request_id:id}));await Promise.resolve();expect(p.activeJobId).toBeNull();expect(p.canStartNative).toBe(true);expect(starts()).toBe(1);
    }finally{vi.useRealTimers();}
 });
});
