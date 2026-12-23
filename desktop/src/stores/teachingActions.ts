import type { DemoUnitExtended } from '../fixtures/demoCourse';
import type { DraftCourse, DraftUnit } from '../ipc/types';
import { teachingUnitId, validateEdition, groups, type Adoption, type Edition, type TeachingProposal } from '../ipc/teachingPlan';

interface Access {
  context(): { project:string; revision:number; source:string; readonly:boolean };
  units(): DemoUnitExtended[]; draft():DraftCourse; setTemplate(next:DraftCourse):void;
  image(page:number):string|undefined;
  hasAnnotations(id:string):boolean;
  invalidate(pageNumbers:number[]):void;
  select(id:string):void; selected():string;
}
interface Receipt { stamp:Adoption; ids:string[]; fingerprints:string[]; addedCores:string[]; pages:number[]; previousUnit:string }
const uuid=/^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i;
function fingerprint(u:DemoUnitExtended) { return JSON.stringify(u); }
function assertUsable(a:Access,s:Adoption) {
  const ctx=a.context();
  if(ctx.readonly||!ctx.project||ctx.project!==s.project||ctx.revision!==s.revision||
    !ctx.source||ctx.source!==s.source||!uuid.test(s.request)) throw Error('项目、修订或来源已变化，请重新打开建议。');
}
export function makeTeachingActions(a:Access) {
  const receipts=new Map<string,Receipt>();
  const groupId=(s:Adoption,i:number)=>s.project+':'+s.revision+':'+s.request+':'+i;
  function adoptTeachingGroup(s:Adoption,plan:TeachingProposal,key:number,edits:Edition[]) {
    assertUsable(a,s);
    const group=groups(plan).find(g=>g.key===key);
    if(!group) throw Error('找不到选中的教学建议。');
    const problem=validateEdition(plan,group,edits); if(problem) throw Error(problem);
    const units=a.units(),draft=a.draft(),coreItems=[...draft.core_items],addedCores:string[]=[];
    const previousUnit=a.selected(),ids=group.indices.map(i=>teachingUnitId(s.request,i));
    if(ids.some(id=>units.some(u=>u.id===id))) throw Error('这组建议已经在讲稿中，不能重复加入。');
    const coreNames=new Map(plan.core_items.map((c,i)=>[c.key,'tc-'+s.request.toLowerCase()+'-'+(i+1)]));
    const lead=edits[key]!, proposed:DemoUnitExtended[]=[];
    for(const i of group.indices){
      const original=plan.units[i]!, e=edits[i]!, page=original.page, pageTail=units.filter(u=>u.page===page).at(-1);
      if(!pageTail||page<1||page>draft.page_count) throw Error('项目中找不到该页，未写入。');
      const coreIds=original.core_keys.map(k=>{
        const c=plan.core_items.find(p=>p.key===k && p.page===page)!;
        const id=coreNames.get(k)!, next={id,page,text:c.text,source_id:c.source_id,quote:c.quote};
        const previous=coreItems.find(p=>p.id===id);
        if(previous&&(previous.page!==page||previous.text!==c.text||previous.source_id!==c.source_id||previous.quote!==c.quote)) throw Error('要点与已保存的来源不同，未写入。');
        if(!previous){coreItems.push(next);addedCores.push(id);}
        return id;
      });
      let visual:DraftUnit['visual'];
      if(e.useMark && e.mark && e.box) {
        if(e.imageHash!==a.image(page)) throw Error('原页图已变更，请重新框选。');
        visual={marks:[{kind:e.mark.kind,target:e.mark.target.trim(),anchor:e.mark.anchor.trim(),
          box:[...e.box],color:'C75B39',draw_ms:650}]};
      }
      if(e.useBoard && e.board) visual={marks:[],board:{title:e.board.title.trim(),flow:false,
        items:e.board.items.map(t=>({text:t.text.trim(),anchor:t.anchor.trim()}))}};
      const quiz=original.kind==='question'||original.kind==='answer';
      const id=teachingUnitId(s.request,i);
      const item:DemoUnitExtended={id,page,chapter:pageTail.chapter,kind:original.kind,narration:e.narration.trim(),
        reference:original.tone,core_ids:coreIds,speed:1,temperature:0.7,pause_after_ms:400,
        thinking_ms:original.kind==='question'?lead.thinkSeconds*1000:0,seed:100+i,locked:false,
        ...(quiz?{question_id:ids[0]!,card:{question:lead.question.trim(),options:lead.options.map(o=>o.trim()),
          ...(original.kind==='answer'?{answer:lead.answer.trim(),...(lead.takeaway.trim()?{takeaway:lead.takeaway.trim()}:{})}:{})}}:{}),
        ...(visual?{visual}:{}),model_source:s.request+':P'+page,reviewed:false,peaks:[],
        duration_ms:Math.max(2400,Array.from(e.narration.trim()).length*190)};
      proposed.push(item);
    }
    // All validation finished; keep every existing unit (and its chapter/lock). Append below its own page only.
    a.setTemplate({...draft,core_items:coreItems});
    for(const u of proposed){const at=units.findIndex(x=>x.page>u.page); units.splice(at<0?units.length:at,0,u);}
    const pages=[...new Set(proposed.map(u=>u.page))];
    receipts.set(groupId(s,key),{stamp:{...s},ids,fingerprints:proposed.map(fingerprint),addedCores,pages,previousUnit});
    a.invalidate(pages); a.select(ids[0]!);
  }
  function canUndoTeachingGroup(s:Adoption,key:number){ return receipts.has(groupId(s,key)); }
  function undoTeachingGroup(s:Adoption,key:number) {
    assertUsable(a,s);
    const receipt=receipts.get(groupId(s,key)); if(!receipt)throw Error('没有本次可撤销的采纳。');
    const units=a.units(), ids=new Set(receipt.ids);
    if(receipt.ids.some((id,j)=>{const u=units.find(x=>x.id===id);return !u||a.hasAnnotations(id)||fingerprint(u)!==receipt.fingerprints[j];}))
      throw Error('新增语段已编辑、审核、配音或添加标注，已保留你的修改，不自动撤销。');
    const nextUnits=units.filter(u=>!ids.has(u.id)), used=new Set(nextUnits.flatMap(u=>u.core_ids));
    const draft=a.draft(),created=new Set(receipt.addedCores);
    // Imported cores shared by a later group survive, then are garbage-collected after the last reference disappears.
    const prefix='tc-'+s.request.toLowerCase()+'-';
    a.setTemplate({...draft,core_items:draft.core_items.filter(c=>used.has(c.id)||(!created.has(c.id)&&!c.id.startsWith(prefix)))});
    units.splice(0,units.length,...nextUnits);
    if(ids.has(a.selected()))a.select(nextUnits.find(u=>u.id===receipt.previousUnit)?.id??nextUnits[0]!.id);
    a.invalidate(receipt.pages);receipts.delete(groupId(s,key));
  }
  return {adoptTeachingGroup,canUndoTeachingGroup,undoTeachingGroup,clearTeachingReceipts:()=>receipts.clear()};
}
