import { mount,flushPromises,type VueWrapper } from '@vue/test-utils';
import { createPinia,disposePinia,setActivePinia,type Pinia } from 'pinia';
import { beforeEach,afterEach,describe,it,expect,vi } from 'vitest';
import ModelAssistant from '../components/ModelAssistant.vue';
import { useImportSessionStore } from '../stores/session';
import { useEditorStore } from '../stores/editor';
import { scopeSha } from '../ipc/scope';
const {invoke}=vi.hoisted(()=>({invoke:vi.fn()}));
vi.mock('@tauri-apps/api/core',()=>({invoke}));
const ok=(data:unknown)=>({ok:true,data,revision:null,draft_seq:null});
const TICKET='bdef94dd-37ce-422b-aa64-2cec91a9c3b6';
describe('Paid assistance is a separate, user-confirmed action',()=>{
 let pinia:Pinia,view:VueWrapper,session:ReturnType<typeof useImportSessionStore>,editor:ReturnType<typeof useEditorStore>;
 const ops=()=>invoke.mock.calls.map(c=>c[0]);
 let refuse=false;
 beforeEach(async()=>{
  (window as unknown as Record<string,unknown>).__TAURI_INTERNALS__={};
  vi.stubGlobal('fetch',vi.fn(()=>{throw Error('Renderer network forbidden');}));
  refuse=false;
  invoke.mockReset().mockImplementation(async(name,args)=>{
   const b=args.req.body;
   if(name==='model_receipts')return ok(invoke.mock.calls.some(c=>c[0]==='model_dispatch')?[{request_id:TICKET,state:'usage_unknown',held:7,actual:null}]:[]);
   if(name==='model_authorize_scope')return ok({scope_sha:await scopeSha(b),revoked:false,preview_only:true,provider:b.provider,model:b.model});
   if(name==='model_prepare_send'){
    if(refuse)return {ok:false,error:{message:'本课程剩余金额或次数不足，未发送。'}};
    expect(b.selected.map((p:{page:number})=>p.page)).toEqual([1]);
    return ok({ticket:TICKET,worst_cents:7,already_cents:2,calls_used:1,valid_seconds:300});
   }
   if(name==='model_dispatch')return ok({request_id:TICKET,actual_cents:null,held_cents:7,pages:[{page:1,source:'notes',quote:'虚构原句',outline:'模拟备课提纲',narration:'请核实这段候选讲稿。',visual_note:''}]});
   if(name==='model_drop_ticket')return ok(true);
   throw Error('Unexpected IPC');
  });
  pinia=createPinia();setActivePinia(pinia);session=useImportSessionStore();editor=useEditorStore();
  session.loadDemoDeck();session.demoMode=false;session.deckSha256='a'.repeat(64);session.setScriptSource('qwen');
  session.slides[0]!.sourceNotes='虚构原句';session.pageScopes.forEach(p=>{p.includeText=p.page===1;p.includeImage=false;});
  editor.loadFromSlides(session.slides);editor.projectId='fictional-course';editor.activeRevision=1;editor.draftSeq=3;editor.saveState='saved';
  session.hasApiKey=true;expect(await session.authorizeCurrentScope()).toBe(true);
  view=mount(ModelAssistant,{global:{plugins:[pinia]}});
  const inputs=view.findAll('.model-rates input');for(const [i,value] of ['2025-01-01','16000','250','1000'].entries())await inputs[i]!.setValue(value);
 });
 afterEach(()=>{view?.unmount();disposePinia(pinia);delete (window as unknown as Record<string,unknown>).__TAURI_INTERNALS__;expect(fetch).not.toHaveBeenCalled();vi.unstubAllGlobals();});
 async function click(label:string){const btn=view.findAll('button').find(b=>b.text().includes(label));expect(btn).toBeDefined();await btn!.trigger('click');await flushPromises();}
 it('shows the material and quote; only a second click dispatches; stage and accept separately',async()=>{
  const first=editor.units[0]!;const original=first.narration;
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('USD 0.07'));
  expect(ops()).not.toContain('model_dispatch');
  await click('确认发送一次');expect(ops().filter(s=>s==='model_dispatch')).toHaveLength(1);
  expect(view.text()).toContain('用量未知');expect(first.narration).toBe(original);
  await click('送入语段对照');expect(first.narration).toBe(original);expect(first.ai_suggestion!.reason).toContain('虚构原句');
  editor.acceptAiSuggestion(first.id);expect(first.narration).toBe('请核实这段候选讲稿。');expect(first.reviewed).toBe(false);expect(first.model_source).toBe(TICKET+':P1');
 });
 it('mounts a validated gap-only rich proposal from the paid entry without manufacturing narration',async()=>{
  const original=editor.units.map(u=>u.narration);const impl=invoke.getMockImplementation()!;
  invoke.mockImplementation(async(name,args)=>name==='model_dispatch'?ok({request_id:TICKET,actual_cents:1,held_cents:7,pages:[],teaching:{schema_version:1,chapters:[],core_items:[],units:[],gaps:[{page:1,reason:'来源待人工补充'}],boards:[],review_notes:[]}}):impl(name,args));
  await view.get('select').setValue('teaching_plan');await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));
  expect(invoke.mock.calls.find(c=>c[0]==='model_prepare_send')![1].req.body.scope.task).toBe('teaching_plan');
  await click('确认发送一次');expect(view.get('[aria-label="教学建议审阅"]').text()).toContain('来源待人工补充');
  expect(view.text()).not.toContain('送入语段对照');expect(editor.units.map(u=>u.narration)).toEqual(original);
 });
 it('restores a completed window even against a fully spent budget and makes no provider dispatch',async()=>{
  const impl=invoke.getMockImplementation()!;
  invoke.mockImplementation(async(name,args)=>name==='model_prepare_send'?ok({ticket:'',already_cents:500,calls_used:100,worst_cents:0,cached:{request_id:TICKET,actual_cents:1,held_cents:7,pages:[]}}):impl(name,args));
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('从本机恢复'));
  expect(ops()).not.toContain('model_dispatch');expect(view.text()).not.toContain('确认发送一次');
 });
 it('masks nominated text in both source and separately confirmed second-review scripts; empty issues do not approve',async()=>{
  const impl=invoke.getMockImplementation()!;
  invoke.mockImplementation(async(name,args)=>name==='model_dispatch'?ok({request_id:TICKET,actual_cents:1,held_cents:7,pages:[],review:[]}):impl(name,args));
  await view.get('select').setValue('course_review');await view.get('textarea').setValue('虚构原句');
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));
  const b=invoke.mock.calls.find(c=>c[0]==='model_prepare_send')![1].req.body;
  expect(b.scope.task).toMatch(/^course_review:[a-f0-9]{64}$/);expect(b.selected[0].text[2]).toBe('【已遮盖】');expect(b.review_units[0].page).toBe(1);
  expect(view.text()).toContain('待审讲稿');await click('确认发送一次');expect(view.text()).toContain('仍需人工审稿');expect(editor.units.some(u=>u.reviewed)).toBe(false);
 });
 it('shows a budget refusal with no dispatch or draft modification',async()=>{
  refuse=true;const original=editor.units[0]!.narration;await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('次数不足'));
  expect(ops()).not.toContain('model_dispatch');expect(editor.units[0]!.narration).toBe(original);
 });
 it('invalidates a ticket on source edit, and refuses stale or locked suggestions',async()=>{
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));
  session.extraRequirements='范围已变化';await flushPromises();expect(ops()).toContain('model_drop_ticket');
  expect(view.text()).not.toContain('确认发送一次');expect(ops()).not.toContain('model_dispatch');
  const u=editor.units[0]!;u.ai_suggestion={base_text:'已过时',narration:'拒绝覆盖',reason:'测试'};
  const original=u.narration;editor.acceptAiSuggestion(u.id);expect(u.narration).toBe(original);
  u.ai_suggestion={base_text:original,narration:'拒绝覆盖',reason:'测试'};u.locked=true;editor.acceptAiSuggestion(u.id);expect(u.narration).toBe(original);
 });
 it('reads a deduplicated course ledger after dispatch and separates charged estimates from holds',async()=>{
  const orig=invoke.getMockImplementation()!; let dispatched=false;
  const row={request_id:TICKET,state:'usage_unknown',actual:null,held:7};
  invoke.mockImplementation(async(n,a)=>{if(n==='model_dispatch')dispatched=true;if(n==='model_receipts')return ok(dispatched?[row,row,{request_id:'old',state:'completed',actual:2,held:7}]:[]);return orig(n,a)});
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));await click('确认发送一次');
  expect(session.ledgerStatus).toContain('已发送');expect(session.receiptTotals).toEqual({calls:2,settled:2,held:7});
  expect(view.text()).toContain('待核预留 USD 0.07');expect(ops().filter(n=>n==='model_dispatch')).toHaveLength(1);
  view.unmount();view=mount(ModelAssistant,{global:{plugins:[pinia]}});await flushPromises();expect(session.receiptTotals.calls).toBe(2);expect(ops().filter(n=>n==='model_dispatch')).toHaveLength(1);
 });
 it('does not report settlement from an answer when independent accounting differs',async()=>{
  const orig=invoke.getMockImplementation()!;
  invoke.mockImplementation(async(n,a)=>n==='model_receipts'?ok([{request_id:TICKET,state:'completed',held:7,actual:2}]):orig(n,a));
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));await click('确认发送一次');
  expect(view.text()).toContain('账本回执待核对');expect(session.dispatchNote).toContain('待核对');expect(view.text()).not.toContain('用量未知，按预留金额');expect(ops().filter(n=>n==='model_dispatch')).toHaveLength(1);
 });
 it('allows an explicitly confirmed new attempt only for known billed invalid content',async()=>{
  const orig=invoke.getMockImplementation()!;
  invoke.mockImplementation(async(n,a)=>n==='model_prepare_send'?ok({ticket:TICKET,worst_cents:7,already_cents:1,calls_used:1,prior_status:'settled_invalid'}):orig(n,a));
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('我同意按新报价'));
  const button=view.findAll('button').find(b=>b.text().includes('确认发送一次'))!;
  expect(button.attributes('disabled')).toBeDefined();await view.get('.summary input[type=checkbox]').setValue(true);await button.trigger('click');await flushPromises();
  const dispatch=invoke.mock.calls.filter(c=>c[0]==='model_dispatch');expect(dispatch).toHaveLength(1);expect(dispatch[0]![1].req.body.retry_unknown).toBe(true);
 });
 it('blocks confirmation when a freshly read hold fills the budget after quoting',async()=>{
  const orig=invoke.getMockImplementation()!;
  invoke.mockImplementation(async(n,a)=>n==='model_receipts'?ok([{request_id:'another',state:'reserved',held:Math.round(session.budgetUsd*100),actual:null}]):orig(n,a));
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));await session.loadReceipts(editor.projectId);await flushPromises();
  expect(view.text()).toContain('超过课程剩余额度');expect(view.findAll('button').find(b=>b.text().includes('确认发送一次'))!.attributes('disabled')).toBeDefined();expect(ops()).not.toContain('model_dispatch');
 });
 it('withdraws a preview before any send and invalidates confirmation after budget edits',async()=>{
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));await click('撤回');
  expect(session.dispatchNote).toContain('未发取消');expect(ops()).not.toContain('model_dispatch');
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));session.budgetUsd+=0.1;await flushPromises();expect(session.requiresCloudAuth).toBe(true);expect(view.text()).not.toContain('确认发送一次');
 });
 it.each([['error','连接超时','送达和费用待核'],['service_rejected','服务限流','服务拒绝']])('never resends after %s',async(state,message,label)=>{
  const orig=invoke.getMockImplementation()!;let sent=0;
  invoke.mockImplementation(async(n,a)=>{if(n==='model_dispatch'){sent++;return {ok:false,error:{message}}}if(n==='model_receipts')return ok(sent?[{request_id:TICKET,state,actual:null,held:7}]:[]);if(n==='model_prepare_send'&&sent)return ok({ticket:'new',prior_status:state,worst_cents:7,already_cents:7,calls_used:1});return orig(n,a)});
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));await click('确认发送一次');
  expect(session.ledgerStatus).toContain(label);expect(session.receiptTotals.held).toBe(7);await click('仅重新报价未完成页窗');
  await vi.waitFor(()=>expect(view.text()).toContain('已有外发尝试'));expect(view.findAll('button').find(x=>x.text().includes('确认发送一次'))?.attributes('disabled')).toBeDefined();expect(sent).toBe(1);
 });
 it('cancel after dispatch keeps late confirmation out of results and reloads the native accounting only',async()=>{
  const orig=invoke.getMockImplementation()!;let release!:(v:unknown)=>void;
  invoke.mockImplementation(async(n,a)=>n==='model_dispatch'?new Promise(r=>{release=r}):n==='model_receipts'?ok([{request_id:TICKET,state:'cancelled_unknown',held:7,actual:null}]):orig(n,a));
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));await click('确认发送一次');await click('停止当前请求');
  release(ok({request_id:TICKET,actual_cents:null,held_cents:7,pages:[]}));await flushPromises();
  expect(view.text()).toContain('已请求中止');expect(view.text()).not.toContain('已有结果（不重发）');expect(session.ledgerStatus).toContain('送达未知');expect(session.receiptTotals.calls).toBe(1);
 });
 it('rejects delayed receipt loads from a different project and revokes the former scope',async()=>{
  const orig=invoke.getMockImplementation()!;let release!:(v:unknown)=>void;
  invoke.mockImplementation(async(n,a)=>n==='model_receipts'?(a.req.body.project==='fictional-course'?new Promise(r=>{release=r}):ok([])):orig(n,a));
  const old=session.loadReceipts(editor.projectId);editor.projectId='other-fictional';await flushPromises();release(ok([{request_id:TICKET,held:999,actual:null,state:'usage_unknown'}]));await old;
  expect(session.sendRecords).toEqual([]);expect(session.requiresCloudAuth).toBe(true);expect(session.ledgerStatus).toContain('无外发回执');
 });
});
