import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, afterEach, describe, expect, it, vi } from 'vitest';
import { useNativeSampleStore } from '../stores/sample';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { useProductionStore } from '../stores/production';
const {invoke}=vi.hoisted(()=>({invoke:vi.fn()}));
vi.mock('@tauri-apps/api/core',()=>({invoke}));
const playback = {speaker_id:'speaker-1',speaker_rev:1,purpose:'sample_playback' as const};
const ack=(data:unknown)=>({ok:true,data,revision:3,draft_seq:9});
function fixture(){
  const editor=useEditorStore(),session=useImportSessionStore();
  editor.loadStressFixture(3);
  editor.projectId='project-1'; editor.activeRevision=3; editor.draftSeq=9;
  session.speakers=[{id:'speaker-1',name:'虚构',role:'虚构',authorized:true,referenceText:'虚构文字',noiseWarning:false,sampleDurationMs:4000,grant:{scope:'delivery',keep_playback:true,expires_unix:null},speakerRev:1}];
  session.selectedSpeakerId='speaker-1';
  for(const u of editor.units)u.reviewed=true;
  editor.saveState='saved';
  return {editor,session,sample:useNativeSampleStore(),ids:editor.units.map(u=>u.id)};
}
describe('native representative sample',()=>{
 beforeEach(()=>{setActivePinia(createPinia());invoke.mockReset();(window as any).__TAURI_INTERNALS__={};});
 afterEach(()=>{delete (window as any).__TAURI_INTERNALS__;});
 it('uses current native lock and extra ids, separately from full-course state; replays only matching receipt',async()=>{
   const {editor,sample,ids}=fixture();
   invoke.mockResolvedValueOnce(ack({playback,job_id:'sample1',scene_ids:ids,duration_ms:12000}));
   expect(await sample.prepare([ids[1]!])).toBe(true);
   expect(invoke).toHaveBeenCalledWith('media_make_sample',{req:expect.objectContaining({project_id:'project-1',base_revision:3,draft_seq:9,body:{extra_ids:[ids[1]]}})});
   expect(sample.playable).toBe(true);
   const prod=useProductionStore();
   expect(prod.canReview).toBe(false);
   expect(prod.canExportNative).toBe(false);
   invoke.mockResolvedValueOnce(ack(true));
   expect(await sample.replay()).toBe(true);
   editor.draftSeq=10;
   expect(sample.playable).toBe(false);
   expect(await sample.replay()).toBe(false);
   expect(invoke).toHaveBeenCalledTimes(2);
 });
 it('rejects no authorization, unreviewed draft, invalid selection or incomplete receipt',async()=>{
   const {editor,session,sample,ids}=fixture();
   editor.units[0]!.reviewed=false;
   expect(await sample.prepare([])).toBe(false);
   editor.units[0]!.reviewed=true;
   expect(await sample.prepare(['unknown'])).toBe(false);
   invoke.mockResolvedValueOnce(ack({playback,job_id:'sample1',scene_ids:[ids[0]],duration_ms:12000}));
   expect(await sample.prepare([ids[1]!])).toBe(false);
   expect(sample.playable).toBe(false);
   session.selectedSpeakerId=null;
   expect(await sample.prepare([])).toBe(false);
   expect(invoke).toHaveBeenCalledTimes(1);
 });
 it('restores only scoped saved native sample and finished job after fresh QC, never starts new job or restores old sign-off',async()=>{
   const {editor,sample,session,ids}=fixture();
   const prod=useProductionStore();
   const lock={project_id:'project-1',base_revision:3,draft_seq:9};
   expect(sample.restore({...lock,draft_seq:8},{job_id:'old-sample',scene_ids:ids,duration_ms:5000})).toBe(false);
   expect(sample.restore(lock,{playback,job_id:'sample1',scene_ids:ids,duration_ms:5000})).toBe(true);
   const job={job_id:'render1',project_id:lock.project_id,revision:3,kind:'full_render',state:'succeeded',attempt:1,last_seq:1,error_code:null};
   invoke.mockResolvedValueOnce(ack([{v:1,job_id:'render1',project_id:lock.project_id,revision:3,seq:1,stage:'completion',status:'succeeded',done:3,total:3}]))
     .mockResolvedValueOnce(ack({passed:true,checked_units:3,next_state:'review'}))
     .mockResolvedValueOnce(ack({job_id:'render1',qc_receipt_id:'new-qc',scene_ids:ids,reviewed:false}));
   expect(await prod.restoreBackendJob(lock,job)).toBe(true);
   expect(invoke.mock.calls.map(call=>call[0])).toEqual(['job_events','media_run_qc','media_review_info']);
   expect(prod.canReview).toBe(true);
   expect(prod.canExportNative).toBe(false);
   expect(prod.nativeSceneChecks).toEqual([]);
   editor.draftSeq=10;
   expect(sample.playable).toBe(false);
   expect(prod.canReview).toBe(false);
   session.selectedSpeakerId=null;
   expect(await prod.restoreBackendJob({...lock,draft_seq:10},job)).toBe(false);
 });
 it('restores existing media after restart with no synthesis authorization, but cannot produce; stale draft and missing source still deny',async()=>{
   const {editor,session,sample,ids}=fixture();
   const prod=useProductionStore();
   session.selectedSpeakerId=null;
   editor.saveState='saved';
   const lock={project_id:'project-1',base_revision:3,draft_seq:9};
   const saved={playback,job_id:'sample-existing',scene_ids:ids,duration_ms:5000};
   expect(session.canSynthesizeVoice).toBe(false);
   expect(sample.eligible).toBe(false);
   expect(sample.restore(lock,saved)).toBe(true);
   expect(sample.playable).toBe(true);
   expect(await sample.prepare([])).toBe(false);
   expect(await prod.startBackendJob()).toBe(false);
   expect(invoke).not.toHaveBeenCalled();
   invoke.mockResolvedValueOnce(ack(true));
   expect(await sample.replay()).toBe(true);
   const job={job_id:'render-existing',project_id:lock.project_id,revision:3,kind:'full_render',state:'succeeded',attempt:1,last_seq:1,error_code:null};
   invoke.mockResolvedValueOnce(ack([{v:1,job_id:job.job_id,project_id:lock.project_id,revision:3,seq:1,stage:'completion',status:'succeeded',done:3,total:3}]))
     .mockResolvedValueOnce(ack({passed:true,checked_units:3,next_state:'review'}))
     .mockResolvedValueOnce(ack({job_id:job.job_id,qc_receipt_id:'new-qc',scene_ids:ids,reviewed:false}));
   expect(await prod.restoreBackendJob(lock,job)).toBe(true);
   expect(prod.canReview).toBe(true);
   expect(prod.canStartNative).toBe(false);
   expect(prod.canExportNative).toBe(false);
   invoke.mockResolvedValueOnce(ack(true));
   await prod.playNativeCandidate();
   expect(prod.candidateOpened).toBe(true);
   for(const id of ids) prod.toggleNativeScene(id);
   // Existing review/playback remains available. It is never authority to sign or export.
   const calls=invoke.mock.calls.length;
   expect(await prod.confirmNativeReview('测试审核人',true,true)).toBe(false);
   expect(prod.canExportNative).toBe(false);
   expect(invoke.mock.calls.length).toBe(calls);
   expect(session.canSynthesizeVoice).toBe(false);
   expect(await prod.startBackendJob()).toBe(false);
   session.sourceMissing=true;
   expect(sample.playable).toBe(false);
   expect(prod.canReview).toBe(false);
   expect(sample.restore(lock,saved)).toBe(false);
   expect(await prod.restoreBackendJob(lock,job)).toBe(false);
   session.sourceMissing=false;
   editor.draftSeq=10;
   expect(sample.restore(lock,saved)).toBe(false);
   expect(await prod.restoreBackendJob(lock,job)).toBe(false);
 });
 it('stops restored media on withdrawal without a current voice and rejects a late receipt',async()=>{
   const {session,sample,editor,ids}=fixture(); session.selectedSpeakerId=null; editor.saveState='saved';
   session.historicPlayback={id:'speaker-1',rev:1};
   const lock={project_id:'project-1',base_revision:3,draft_seq:9};
   const saved={playback,job_id:'sample-existing',scene_ids:ids,duration_ms:5000};
   expect(sample.restore(lock,saved)).toBe(true);
   invoke.mockResolvedValueOnce(ack(2));
   expect(await session.revokeSpeakerInBackend('speaker-1')).toBe(true);
   expect(sample.playable).toBe(false);
   expect(sample.restore(lock,saved)).toBe(false);
   expect(await sample.replay()).toBe(false);
   expect(invoke.mock.calls.map(c=>c[0])).toEqual(['speaker_revoke']);
 });
 it('leaves an unrelated speaker revision playable',async()=>{
   const {session,sample,editor,ids}=fixture();session.selectedSpeakerId=null;editor.saveState='saved';
   expect(sample.restore({project_id:'project-1',base_revision:3,draft_seq:9},{playback:{...playback,speaker_rev:2},job_id:'other',scene_ids:ids,duration_ms:1000})).toBe(true);
   invoke.mockResolvedValueOnce(ack(2));await session.revokeSpeakerInBackend('speaker-1');
   expect(sample.playable).toBe(true);
 });
 it('uses the sample owner, not an unrelated selected lecturer; switching speakers clears old media',async()=>{
   const {session,sample,editor,ids}=fixture();
   session.speakers.push({...session.speakers[0]!,id:'speaker-B',speakerRev:7});
   session.selectSpeaker('speaker-B'); editor.saveState='saved';
   const lock={project_id:'project-1',base_revision:3,draft_seq:9};
   const saved={playback,job_id:'original',scene_ids:ids,duration_ms:5000};
   expect(sample.restore(lock,saved)).toBe(true);
   invoke.mockResolvedValueOnce(ack(2));
   expect(await session.revokeSpeakerInBackend('speaker-1')).toBe(true);
   expect(sample.playable).toBe(false);
   expect(session.selectedSpeakerId).toBe('speaker-B');
   expect(session.canDeliverVoice).toBe(true);
   expect(sample.restore(lock,{...saved,playback:{...playback,speaker_id:'speaker-B',speaker_rev:7}})).toBe(true);
   session.deferSpeaker(); expect(sample.playable).toBe(false);
 });
 it('fails closed on absent native binding or unknown playback purpose',()=>{
   const {sample,ids}=fixture(), lock={project_id:'project-1',base_revision:3,draft_seq:9};
   const saved={job_id:'original',scene_ids:ids,duration_ms:5000};
   expect(sample.restore(lock,saved)).toBe(false);
   expect(sample.restore(lock,{...saved,playback:{...playback,purpose:'production' as 'sample_playback'}})).toBe(false);
 });
 it('explicitly switches only selected nonneutral segment to authorized neutral and invalidates audio and review',()=>{
   const {editor,session}=fixture();
   const first=editor.units[0]!,second=editor.units[1]!;
   first.reference='question'; second.reference='emphasis';
   first.audioDataUrl='data:audio/wav;base64,fixture';
   expect(editor.useAuthorizedNeutralReference(first.id)).toBe(true);
   expect(first.reference).toBe('neutral');
   expect(first.reviewed).toBe(false);
   expect(first.audioDataUrl).toBeUndefined();
   expect(second.reference).toBe('emphasis');
   expect(second.reviewed).toBe(true);
   expect(editor.hasUnsavedChanges).toBe(true);
   session.selectedSpeakerId=null;
   expect(editor.useAuthorizedNeutralReference(second.id)).toBe(false);
 });
});

describe('representative range edit fencing',()=>{
 beforeEach(()=>{setActivePinia(createPinia());invoke.mockReset();(window as any).__TAURI_INTERNALS__={};});
 afterEach(()=>{delete (window as any).__TAURI_INTERNALS__;});
 it('rejects an in-flight A after changing to B then A; even same range needs new receipt',async()=>{
   const {ids,sample}=fixture(); let finish!:(v:unknown)=>void;
   invoke.mockImplementationOnce(()=>new Promise(r=>{finish=r}));
   const p=sample.prepare([ids[0]!]);
   sample.setExtras([ids[1]!]); sample.setExtras([ids[0]!]);
   finish(ack({job_id:'old',scene_ids:ids,duration_ms:4000}));
   expect(await p).toBe(false); expect(sample.playable).toBe(false);
 });
 it('explicit skipping is scoped to the current draft and cannot impersonate playback or review',()=>{
   const {sample,ids,editor}=fixture();
   expect(sample.restore({project_id:'project-1',base_revision:3,draft_seq:9},{playback,job_id:'clip',scene_ids:ids,duration_ms:6000})).toBe(true);
   sample.skip();expect(sample.status).toBe('skipped');expect(sample.playable).toBe(false);
   expect(useProductionStore().canExportNative).toBe(false);
   editor.contentVersion++;expect(sample.status).toBe('new');
   sample.setExtras([ids[1]!]);sample.skip();sample.reset();
   expect(sample.status).toBe('new');expect(sample.extras).toEqual([]);
 });
 it('rejects a receipt with scenes in the wrong order',async()=>{
   const {ids,sample}=fixture();
   invoke.mockResolvedValueOnce(ack({job_id:'unordered',scene_ids:[...ids].reverse(),duration_ms:3000}));
   expect(await sample.prepare([])).toBe(false);
 });
});
