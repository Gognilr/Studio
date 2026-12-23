import { mount, type VueWrapper } from '@vue/test-utils';
import { createPinia, disposePinia, setActivePinia, type Pinia } from 'pinia';
import { nextTick } from 'vue';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import TeachingPlan from '../components/TeachingPlan.vue';
import TeachingMark from '../components/TeachingMark.vue';
import type { OpenProjectResult } from '../ipc/client';
import { editions,groups,validateEdition, type TeachingProposal } from '../ipc/teachingPlan';
import { useEditorStore } from '../stores/editor';
import { useImportSessionStore } from '../stores/session';
import { createDemoSlides } from '../fixtures/demoCourse';

const requestId='027baef8-5c14-4e2b-a23c-52d42e220218', sha='a'.repeat(64);
const pair={question:'下列哪种做法符合资料？',options:['A. 不登记','B. 登记']};
const plan=():TeachingProposal=>({schema_version:1,chapters:[{key:'c',title:'登记课程'}],
 core_items:[{key:'k',page:1,source_id:'p1_body',quote:'记录负责人',text:'行动要素'}],
 units:[
  {page:1,chapter:'c',kind:'lecture',tone:'neutral',narration:'需要记录负责人。',core_keys:['k'],mark:{target:'负责人',anchor:'记录负责人',kind:'circle'}},
  {page:1,chapter:'c',kind:'question',tone:'question',narration:'请选出符合资料的做法。',core_keys:['k'],pair:'p',card:{...pair}},
  {page:1,chapter:'c',kind:'answer',tone:'explanation',narration:'这项登记保证交接清楚。',core_keys:['k'],pair:'p',card:{...pair,answer:'B. 登记',takeaway:'核对记录。'}}],
 gaps:[{page:2,reason:'只有图片，请核对'}],boards:[{unit_index:0,title:'行动',items:[{text:'负责人',anchor:'记录负责人'}]}],
 review_notes:[{page:1,unit_index:0,code:'mark_needs_review',message:'请确认目标位置'}]});

const { invoke }=vi.hoisted(()=>({invoke:vi.fn()}));
vi.mock('@tauri-apps/api/core',()=>({invoke}));
let pinia:Pinia,view:VueWrapper,editor:ReturnType<typeof useEditorStore>,session:ReturnType<typeof useImportSessionStore>;
const original=()=>editor.units.map(u=>u.narration);
beforeEach(()=>{
  pinia=createPinia();setActivePinia(pinia);session=useImportSessionStore();editor=useEditorStore();
  session.deckSha256=sha;session.sourceSlug='training';session.demoMode=false;
  const slides=createDemoSlides().slice(0,2);slides[0]!.bodyText='记录负责人';session.slides=slides;
  editor.loadFromSlides(slides);editor.projectId='course-a';editor.activeRevision=1;
  view=mount(TeachingPlan,{props:{teaching:plan(),requestId},global:{plugins:[pinia]}});
});
afterEach(()=>{view.unmount();disposePinia(pinia);vi.unstubAllGlobals();vi.restoreAllMocks();});
function group(i:number){return view.findAll('.group')[i]!;}
const btn=(i:number)=>group(i).get('.btn-secondary');
async function check(i:number){await group(i).findAll('input[type=checkbox]').at(-1)!.setValue(true);}
it('does not invent a separate closing reference for the last imported slide',()=>{
 expect(editor.units.at(-1)?.kind).toBe('summary');
 expect(editor.units.every(u=>u.reference==='neutral')).toBe(true);
});
it('retains a long proposed narration intact, but requires editing to fit the native 1800-codepoint bound',async()=>{
 const long='𠀀'.repeat(1801), candidate=plan();candidate.units[0]!.narration=long;await view.setProps({teaching:candidate});
 const text=group(0).get('textarea');expect((text.element as HTMLTextAreaElement).value).toBe(long);
 await check(0);expect(btn(0).attributes('disabled')).toBeDefined();expect(group(0).text()).toContain('最多 1800 字');
 await text.setValue('𠀀'.repeat(1800));await check(0);expect(btn(0).attributes('disabled')).toBeUndefined();
});
it('shows sourced chapters, critiques and gaps without reviewing or modifying the source script',()=>{
 const before=original();expect(view.text()).toContain('登记课程');expect(view.text()).toContain('第 1 页 · 正文');
 expect(view.text()).toContain('记录负责人');expect(view.text()).toContain('请确认目标位置');expect(view.text()).toContain('只有图片，请核对');
 expect(btn(0).attributes('disabled')).toBeDefined();expect(original()).toEqual(before);expect(editor.units.every(u=>!u.reviewed)).toBe(true);
});
it('appends an edited suggestion after human review without touching a locked prior; undoes only that addition',async()=>{
 editor.toggleUnitLock(editor.units[0]!.id);
 const before=original();await check(0);expect(btn(0).attributes('disabled')).toBeUndefined();
 await group(0).get('textarea').setValue('现在先记录负责人。');expect(btn(0).attributes('disabled')).toBeDefined();
 await check(0);await btn(0).trigger('click');expect(editor.units).toHaveLength(before.length+1);
 expect(editor.units[1]).toMatchObject({page:1,narration:'现在先记录负责人。',reviewed:false,model_source:requestId+':P1'});
 expect(editor.units[1]!.visual).toBeUndefined();
 await view.setProps({stale:true});await group(0).get('.btn-ghost').trigger('click');
 expect(original()).toEqual(before);expect(editor.units[0]!.locked).toBe(true);
});
it('refuses late writes across projects and preserves any later human edits when undo is unsafe',async()=>{
 await check(0);editor.projectId='course-b';await nextTick();await btn(0).trigger('click');expect(editor.units).toHaveLength(2);
 editor.projectId='course-a';await nextTick();await btn(0).trigger('click');
 editor.updateUnitNarration(editor.units[1]!.id,'保留手工改稿');await group(0).get('.btn-ghost').trigger('click');
 expect(view.text()).toContain('不自动撤销');expect(editor.units[1]!.narration).toBe('保留手工改稿');
});
it('requires an actual rect on the current page image; can turn the proposed mark off',async()=>{
 const g=group(0);await g.findAll('input[type=checkbox]')[0]!.setValue(true);await check(0);
 expect(view.text()).toContain('没有本页可核对的原图');expect(btn(0).attributes('disabled')).toBeDefined();
 const slide=session.slides[0]!;slide.imageDataUrl='data:image/png;base64,AA==';slide.missingImage=false;session.slideImages[1]='b'.repeat(64);await nextTick();
 const picker=g.getComponent(TeachingMark);const img=picker.get('img');await img.trigger('load');
 const inputs=picker.findAll('input');for(const [i,n] of [100,120,300,64].entries())await inputs[i]!.setValue(n);
 await check(0);await btn(0).trigger('click');expect(editor.units[1]!.visual!.marks).toMatchObject([{target:'负责人',box:[100,120,300,64],kind:'circle',anchor:'记录负责人'}]);
 expect(editor.annotations).toHaveLength(0);
});
it('writes corrected paired cards and chosen board to the actual DraftCourse; mock desktop save/reopen retains provenance',async()=>{
 vi.stubGlobal('__TAURI_INTERNALS__',{});
 const before=original(),g0=group(0);await g0.findAll('input[type=checkbox]')[1]!.setValue(true);
 await check(0);await btn(0).trigger('click');
 const option=group(1).findAll('label').find(l=>l.text().startsWith('选项 2'))!.get('input');await option.setValue('B. 登记负责人');
 expect(view.text()).toContain('重新选择正确答案');
 await group(1).get('select').setValue('B. 登记负责人');await check(1);await btn(1).trigger('click');
 const u=editor.units;expect(u[0]!.narration).toBe(before[0]);expect(u[4]!.narration).toBe(before[1]);
 expect(u[1]?.visual?.board).toEqual({title:'行动',flow:false,items:[{text:'负责人',anchor:'记录负责人'}]});
 expect([u[2]!.reference,u[3]!.reference]).toEqual(['question','explanation']);
 expect(u[2]!.question_id).toBe(u[3]!.question_id);expect(u[2]?.card).not.toHaveProperty('answer');expect(u[2]?.card).not.toHaveProperty('takeaway');
 expect(u[3]?.card?.answer).toBe('B. 登记负责人');expect(u[2]?.card?.options).toEqual(u[3]?.card?.options);
 invoke.mockReset().mockImplementation(async (cmd,args)=>{
    const req=args.req,seq=cmd==='draft_save'?req.draft_seq+1:req.draft_seq;
    if(!['draft_save','project_save_workspace'].includes(cmd))throw new Error(cmd);
    return {ok:true,data:seq,draft_seq:seq,revision:req.base_revision};});
 expect(await editor.saveCurrentDraft()).toBe(true);
 const draft=invoke.mock.calls.find(([c])=>c==='draft_save')![1].req.body.draft;
 const workspace=invoke.mock.calls.find(([c])=>c==='project_save_workspace')![1].req.body;
 expect(draft.core_items.filter((c:{source_id?:string})=>c.source_id==='p1_body')).toHaveLength(1);expect(workspace.reviewed_ids).toEqual([]);
 const result={draft,workspace,project:{id:'course-a',active_rev:1,last_unit:null}} as OpenProjectResult;
 editor.restoreProject(result,1);expect(editor.units[1]?.visual?.board?.title).toBe('行动');expect(editor.units[3]?.card?.answer).toBe('B. 登记负责人');
 expect(editor.units[2]?.model_source).toBe(requestId+':P1');
});
it('keeps window-only material gaps as gaps; rejects quiz leaks, ambiguous triggers and oversized board phrases',async()=>{
 const p=plan(),e=editions(p),g=groups(p);e[1]!.narration='正确答案是第二项。';
 expect(validateEdition(p,g[1]!,e)).toContain('提前揭示');e[0]!.useBoard=true;e[0]!.narration='记录负责人，记录负责人。';
 expect(validateEdition(p,g[0]!,e)).toContain('触发词');e[0]!.narration='记录负责人。';e[0]!.board!.items[0]!.text='字'.repeat(13);
 expect(validateEdition(p,g[0]!,e)).toContain('12');
 await view.setProps({teaching:{...p,core_items:[],chapters:[],units:[],boards:[],review_notes:[]}});expect(view.findAll('.group')).toHaveLength(0);
 expect(view.text()).toContain('只有图片，请核对');expect(editor.units).toHaveLength(2);
});
