import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, afterEach, describe, expect, it, vi } from 'vitest';
import { useNativeSampleStore } from '../stores/sample';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { useProductionStore } from '../stores/production';
const {invoke}=vi.hoisted(()=>({invoke:vi.fn()}));
vi.mock('@tauri-apps/api/core',()=>({invoke}));
const ack=(data:unknown)=>({ok:true,data,revision:3,draft_seq:9});
function fixture(){
  const editor=useEditorStore(),session=useImportSessionStore();
  editor.loadStressFixture(3);
  editor.projectId='project-1'; editor.activeRevision=3; editor.draftSeq=9;
  session.speakers=[{id:'speaker-1',name:'虚构',role:'虚构',authorized:true,referenceText:'虚构文字',noiseWarning:false,sampleDurationMs:4000,speakerRev:1}];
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
   invoke.mockResolvedValueOnce(ack({job_id:'sample1',scene_ids:ids,duration_ms:12000}));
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
   invoke.mockResolvedValueOnce(ack({job_id:'sample1',scene_ids:[ids[0]],duration_ms:12000}));
   expect(await sample.prepare([ids[1]!])).toBe(false);
   expect(sample.playable).toBe(false);
   session.selectedSpeakerId=null;
   expect(await sample.prepare([])).toBe(false);
   expect(invoke).toHaveBeenCalledTimes(1);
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
