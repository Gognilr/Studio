import {createPinia,setActivePinia} from 'pinia';
import {beforeEach,describe,expect,it,vi} from 'vitest';
import {useImportSessionStore} from '../stores/session';
const {invoke}=vi.hoisted(()=>({invoke:vi.fn()}));
vi.mock('@tauri-apps/api/core',()=>({invoke}));
const profile=(id:string,rev=1,scope='audition')=>({id,display_name:id,speaker_rev:rev,revoked:false,operator_attested_by:'TEST_ONLY',reference_duration_ms:4000,grant:{scope,keep_playback:false,expires_unix:null}});
const ok=(data:unknown)=>({ok:true,data});
describe('S05 source and choice identity',()=>{
beforeEach(()=>{setActivePinia(createPinia());Object.assign(window,{__TAURI_INTERNALS__:{}});invoke.mockReset()});
it('no auto-pick; exact chosen user and revision survive reorder; mismatch never picks next',async()=>{
 const s=useImportSessionStore(); invoke.mockResolvedValueOnce(ok([profile('A'),profile('B',4,'delivery')]));
 await s.refreshSpeakers();expect(s.selectedSpeakerId).toBeNull();s.selectSpeaker('B');expect(s.canDeliverVoice).toBe(true);
 invoke.mockResolvedValueOnce(ok([profile('B',4,'delivery'),profile('A')]));await s.refreshSpeakers();expect(s.selectedSpeakerId).toBe('B');
 invoke.mockResolvedValueOnce(ok([profile('A'),profile('B',5,'delivery')]));await s.refreshSpeakers();expect(s.selectedSpeakerId).toBeNull();
 expect(invoke.mock.calls.every(c=>c[0]==='speaker_list')).toBe(true);
});
it('incoming stale response cannot replace a newer selection or grant',async()=>{
 const s=useImportSessionStore();invoke.mockResolvedValueOnce(ok([profile('A'),profile('B')]));
 await s.refreshSpeakers();let finish!:(x:unknown)=>void;invoke.mockReturnValueOnce(new Promise(r=>finish=r));
 const before=s.refreshSpeakers();s.selectSpeaker('B');finish(ok([profile('A')]));await before;
 expect(s.selectedSpeakerId).toBe('B');expect(s.canSynthesizeVoice).toBe(true);expect(s.canProduceVoice).toBe(false);expect(s.canDeliverVoice).toBe(false);
});
it('revocation starts fail-closed even when storage reports a failure; no placeholder preset',async()=>{
 const s=useImportSessionStore();invoke.mockResolvedValueOnce(ok([profile('A',8,'delivery'),profile('preset-mock',1,'delivery')]));
 await s.refreshSpeakers();expect(s.speakers).toHaveLength(1);s.selectSpeaker('A');
 invoke.mockResolvedValueOnce({ok:false,error:{message:'撤回记录未写入'}});
 expect(await s.revokeSpeakerInBackend('A')).toBe(false);expect(s.canDeliverVoice).toBe(false);
 expect(s.selectedSpeakerId).toBeNull();expect(s.lastBackendError).toContain('未写入');
});
});
