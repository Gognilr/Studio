import type { ScopeDraft } from './scope';
type SubUnit={id:string;page:number;locked:boolean;narration:string};
/** Stable consecutive windows; no new permission is implied by crossing a boundary. */
export function windows(draft:ScopeDraft,from:number,to:number,cap=4):number[][]{
 if (![from,to,cap].every(Number.isInteger)||from<1||to>draft.pages.length||from>to||cap<1||cap>24) throw Error('页窗范围无效。');
 const parts:number[][]=[]; let run:number[]=[];let images=0;let chars=0;let prev=-1;
 for(const p of draft.pages){
  if(p.page<from||p.page>to||(!p.text&&!p.image))continue;
  const count=p.text?.reduce((s,t)=>s+new TextEncoder().encode(t).length,0)??0;
  if(count>80_000)throw Error('单页文字超过限制，请排除不必要的字段。');
  if(run.length&&(prev!==p.page-1||run.length>=cap||(p.image&&images>=3)||chars+count>80_000)){parts.push(run);run=[];images=0;chars=0;}
  run.push(p.page);prev=p.page;images+=p.image?1:0;chars+=count;
 }
 if(run.length)parts.push(run);
 if(!parts.length)throw Error('所选页窗内没有授权材料。');
 return parts;
}
export async function contextHash(pages:number[],units:ReadonlyArray<Pick<SubUnit,'id'|'page'|'locked'|'narration'>>){
 const lo=pages[0]!-1,hi=pages[pages.length-1]!+1;
 const data=units.filter(u=>u.page>=lo&&u.page<=hi).map(u=>[u.id,u.page,u.narration,u.locked]);
 const raw=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(JSON.stringify(data)));
 return [...new Uint8Array(raw)].map(b=>b.toString(16).padStart(2,'0')).join('');
}
export function redact(text:string|null,terms:string[]):string|null{
 if(text===null)return null;
 const ordered=[...new Set(terms.map(s=>s.trim()).filter(Boolean))].sort((a,b)=>b.length-a.length);
 return ordered.reduce((t,w)=>t.split(w).join('【已遮盖】'),text);
}
