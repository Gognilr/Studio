import {expect,it} from 'vitest';
import {windows,contextHash,redact} from '../ipc/windowPlan';
import type {ScopeDraft} from '../ipc/scope';
const scope=(flags:number[])=>({pages:flags.map((f,i)=>({page:i+1,text:f?['title','body','notes']:null,image:f===2?'fake':null}))}) as ScopeDraft;
it('keeps contiguous windows, separates unselected gaps, splits at three pictures and excludes every omitted page',()=>{
 expect(windows(scope([2,2,2,2,1,0,1,1,0,1]),1,10,24)).toEqual([[1,2,3],[4,5],[7,8],[10]]);
 expect(windows(scope(Array.from({length:70},()=>1)),10,50,7).map(s=>s.length)).toEqual([7,7,7,7,7,6]);
 expect(()=>windows(scope([0,0]),1,2)).toThrow();expect(()=>windows(scope([1]),1,2)).toThrow();
});
it('isolates checkpoint identities by neighboring or locked scripts but not by unrelated pages',async()=>{
 const units=[1,2,3,4,5].map(page=>({page,id:'u'+page,locked:false,narration:'虚构原文'+page}));
 const h=await contextHash([2],units);units[4]!.narration+='改';expect(await contextHash([2],units)).toBe(h);
 units[2]!.locked=true;expect(await contextHash([2],units)).not.toBe(h);
 expect(redact('虚构甲公司；虚构甲',['虚构甲','虚构甲公司'])).toBe('【已遮盖】；【已遮盖】');
});
