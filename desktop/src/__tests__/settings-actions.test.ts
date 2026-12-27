import { createPinia, disposePinia, setActivePinia } from 'pinia';
import { mount, flushPromises } from '@vue/test-utils';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import Settings from '../views/ModelSettings.vue';
import { useImportSessionStore } from '../stores/session';
import { useEditorStore } from '../stores/editor';

const {invoke}=vi.hoisted(()=>({invoke:vi.fn()}));vi.mock('@tauri-apps/api/core',()=>({invoke}));
let pinia:ReturnType<typeof createPinia>,session:ReturnType<typeof useImportSessionStore>;
const ok=(data:unknown)=>({ok:true,data,revision:null,draft_seq:null});
beforeEach(()=>{vi.stubGlobal('__TAURI_INTERNALS__',{});pinia=createPinia();setActivePinia(pinia);
 session=useImportSessionStore();const editor=useEditorStore();editor.projectId='fictional';editor.activeRevision=1;editor.draftSeq=2;
 session.setScriptSource('deepseek'); session.deckSha256='b'.repeat(64);session.deckTitle='DO_NOT_SEND_TITLE';session.extraRequirements='DO_NOT_SEND_SECRET';session.hasApiKey=true;
 invoke.mockReset().mockImplementation(async(cmd:string)=>cmd==='model_receipts'?ok([]):cmd==='model_prepare_probe'?ok({ticket:'fixture',worst_cents:2,already_cents:0,calls_used:0}):cmd==='model_dispatch'?ok({actual_cents:null,pages:[]}):cmd==='diagnostics_export'?ok(null):ok(true));});
afterEach(()=>{disposePinia(pinia);vi.unstubAllGlobals();});
it('requires a fee preview and explicit click; never includes course materials, and changing the endpoint revokes the ticket',async()=>{
 const w=mount(Settings,{props:{triggerEl:null},global:{plugins:[pinia]}});await flushPromises();
 const probe=w.get('.probe'),find=(t:string)=>probe.findAll('button').find(b=>b.text().includes(t));
 expect(invoke.mock.calls.some(([cmd])=>cmd==='model_dispatch')).toBe(false);
 await find('先预览')!.trigger('click');await flushPromises();
 const body=invoke.mock.calls.find(([c])=>c==='model_prepare_probe')![1].req.body;
 expect(Object.keys(body).sort()).toEqual(['project','revision','seq','source_sha','provider','base_url','model','budget_usd_cents','max_calls','price'].sort());
 expect(JSON.stringify(body)).not.toContain('DO_NOT_SEND');expect(find('确认发送')).toBeTruthy();
 session.modelName='new-model';await flushPromises();expect(find('确认发送')).toBeUndefined();expect(invoke.mock.calls.some(([c])=>c==='model_drop_ticket')).toBe(true);
 await find('先预览')!.trigger('click');await flushPromises();await find('确认发送')!.trigger('click');await flushPromises();
 expect(invoke.mock.calls.filter(([c])=>c==='model_dispatch')).toHaveLength(1);expect(probe.text()).toContain('服务未报告用量');
 w.unmount();
});
it('actual native save cancel does not claim success and only a confirmed filename is displayed',async()=>{
 const w=mount(Settings,{props:{triggerEl:null},global:{plugins:[pinia]}});const b=w.findAll('button').find(x=>x.text().includes('导出脱敏'))!;
 await b.trigger('click');await flushPromises();expect(w.text()).toContain('已取消，未保存');
 invoke.mockImplementationOnce(async()=>ok('Studio-diagnostics-test.json.gz'));await b.trigger('click');await flushPromises();
 expect(w.text()).toContain('已保存：Studio-diagnostics-test.json.gz');expect(JSON.stringify(invoke.mock.calls.filter(([c])=>c==='diagnostics_export'))).not.toContain('DO_NOT_SEND');
 w.unmount();
});
it('cancels or clears only the selected endpoint on explicit confirmation; never sends',async()=>{
 const w=mount(Settings,{props:{triggerEl:null},global:{plugins:[pinia]}});await flushPromises();
 const click=async(t:string)=>{await w.findAll('button').find(b=>b.text()===t)!.trigger('click');await flushPromises()};
 await click('清除此地址凭据');await click('取消清除');
 expect(invoke.mock.calls.some(([c])=>c==='model_clear_key')).toBe(false);
 await click('清除此地址凭据');await click('确认清除');
 const calls=invoke.mock.calls.filter(([c])=>c==='model_clear_key');
 expect(calls).toHaveLength(1);expect(calls[0]![1].req.body).toEqual({profile:'deepseek',base_url:session.modelBaseUrl});
 expect(session.hasApiKey).toBe(false);expect(invoke.mock.calls.some(([c])=>c==='model_dispatch')).toBe(false);
 w.unmount();
});
