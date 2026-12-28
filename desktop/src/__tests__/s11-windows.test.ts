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
 it('keeps two completed windows while the third expires; only that window is requoted and confirmed again',async()=>{
  session.pageScopes.forEach(p=>{p.includeText=p.page<=3;p.includeImage=false});
  session.hasApiKey=true;expect(await session.authorizeCurrentScope()).toBe(true);
  const orig=invoke.getMockImplementation()!, quotes:number[]=[], sent:number[]=[];
  let clock=0;const issued=new Map<string,{page:number;at:number}>();
  invoke.mockImplementation(async(name,args)=>{
   if(name==='model_receipts')return ok(sent.map(page=>({request_id:'test-'+page,state:'completed',held:1,actual:1})));
   if(name==='model_prepare_send'){
    const page=args.req.body.selected[0].page;quotes.push(page);const ticket=String(quotes.length);
    issued.set(ticket,{page,at:clock});return ok({ticket,worst_cents:1,already_cents:0,calls_used:0,valid_seconds:300});
   }
   if(name==='model_dispatch'){
    const t=issued.get(args.req.body.ticket);issued.delete(args.req.body.ticket);
    if(!t||clock-t.at>=300)return {ok:false,error:{message:'授权已过期，请重新预览。'}};
    sent.push(t.page);clock+=151;
    return ok({request_id:'test-'+t.page,held_cents:1,actual_cents:1,pages:[]});
   }
   return orig(name,args);
  });
  await view.findAll('input[type=checkbox]')[0]!.setValue(true);
  const nums=view.findAll('fieldset')[0]!.findAll('input[type=number]');
  await nums[0]!.setValue('1');await nums[2]!.setValue('3');
  await click('预览本次发送');await vi.waitFor(()=>expect(view.text()).toContain('确认依次发送 3'));
  expect(quotes).toEqual([1,2,3]);expect(sent).toEqual([]);
  await click('确认依次发送 3');await vi.waitFor(()=>expect(view.text()).toContain('授权已过期'));
  expect(session.dispatchNote).toContain('部分发送');expect(sent).toEqual([1,2]);
  await click('仅重新报价未完成页窗');await vi.waitFor(()=>expect(view.text()).toContain('确认发送一次'));
  expect(quotes).toEqual([1,2,3,3]);expect(sent).toEqual([1,2]);
  await click('确认发送一次');expect(sent).toEqual([1,2,3]);
 });
});
