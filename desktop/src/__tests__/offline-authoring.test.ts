import {beforeEach,it,expect} from 'vitest';
import {createPinia,setActivePinia} from 'pinia';
import {useEditorStore} from '../stores/editor';
import {useImportSessionStore} from '../stores/session';
import {createDemoSlides} from '../fixtures/demoCourse';
const pair={question:'本节选哪项？',options:['甲项','乙项'],answer:'乙项',takeaway:'',questionVoice:'请选出符合条件的一项。',answerVoice:'乙项符合条件。',seconds:6};
let e:ReturnType<typeof useEditorStore>,s:ReturnType<typeof useImportSessionStore>;
beforeEach(()=>{setActivePinia(createPinia());e=useEditorStore();s=useImportSessionStore();s.deckSha256='a'.repeat(64);s.demoMode=false;s.slides=createDemoSlides().slice(0,4);e.loadFromSlides(s.slides);e.projectId='f1b';});
it('accepts an offline pair from this sentence, rejects unsafe edits atomically and undoes a whole pair',()=>{
 const anchor=e.units[0]!,n=e.units.length;e.saveManualQuiz(anchor.id,pair);const [q,a]=e.units.slice(1,3);
 expect(q).toMatchObject({kind:'question',thinking_ms:6000,core_ids:expect.arrayContaining(anchor.core_ids)});expect(q?.model_source).toBeUndefined();expect(q?.card).not.toHaveProperty('answer');expect(a?.question_id).toBe(q?.id);
 expect(()=>e.saveManualQuiz(q!.id,{...pair,answer:'不存在'})).toThrow();expect(e.units.length).toBe(n+2);
 e.saveManualQuiz(q!.id,{...pair,seconds:9});expect(e.units[1]?.thinking_ms).toBe(9000);e.undoTeachingEdit();expect(e.units[1]?.thinking_ms).toBe(6000);e.undoTeachingEdit();expect(e.units.length).toBe(n);
});
it('keeps stable chapter IDs after split/merge/undo, rejects empty titles, preserves an edited unrelated sentence',()=>{
 const u=e.units.find(x=>x.page===3)!;e.editChapter(3,'split','第二章; #例=题');const chapter=u.chapter;expect(chapter).not.toBe(1);expect(()=>e.editChapter(3,'rename',' ')).toThrow();
 e.editChapter(3,'merge','');expect(u.chapter).toBe(1);e.updateUnitNarration(e.units[0]!.id,'新旁白');e.undoTeachingEdit();expect(u.chapter).toBe(chapter);expect(e.units[0]!.narration).toBe('新旁白');
});
it('preserves four real slide IDs, two question pairs, six seconds, original attribution, titles and board through draft reopening',()=>{
 const orig=[...e.units];const p1=orig.find(u=>u.page===1)!,p3=orig.find(u=>u.page===3)!;
 e.saveManualQuiz(p1.id,pair);e.saveManualQuiz(p3.id,{...pair,question:'第二道题？'});e.editChapter(3,'split','新章;#=标题');
 e.saveManualBoard(p1.id,'原句板书',[{text:'原句',anchor:p1.narration}]);const draft=e.buildDraftCoursePayload('练习','内部',s.deckSha256);
 expect(draft.chapters.map(c=>c.title)).toEqual(['第 1 章','新章;#=标题']);expect(draft.units.filter(u=>u.kind==='question').map(q=>q.thinking_ms)).toEqual([6000,6000]);
 expect(draft.core_items.filter(c=>c.id.startsWith('manual-source-')).map(c=>c.source_id)).toEqual([p1.id,p3.id]);
 e.restoreProject({draft,workspace:null,project:{id:'f1b',active_rev:1}} as any,8);
 expect(e.buildDraftCoursePayload('练习','内部',s.deckSha256)).toEqual(draft);
});
it('refuses locked, read-only, half-pair, cross-chapter, bad duration, long card, thirteen options, reused trigger and duplicate add without changing the draft',()=>{
 const id=e.units[0]!.id;const snapshot=()=>JSON.stringify(e.buildDraftCoursePayload('课','学员',s.deckSha256));
 for(const data of [{seconds:-1},{seconds:121},{options:Array.from({length:13},(_,i)=>'件'+i)},{question:'𠀀'.repeat(1001)},{answer:'不存在'},{questionVoice:'正确答案是乙项'}]){
  const before=snapshot();expect(()=>e.saveManualQuiz(id,{...pair,...data})).toThrow();expect(snapshot()).toBe(before);
 }
 e.toggleUnitLock(id);expect(()=>e.saveManualQuiz(id,pair)).toThrow();e.toggleUnitLock(id);
 s.readOnly=true;expect(()=>e.saveManualQuiz(id,pair)).toThrow();s.readOnly=false;
 e.saveManualQuiz(id,pair);expect(()=>e.saveManualQuiz(id,pair)).toThrow();
 const q=e.units[1]!,a=e.units[2]!;a.page=3;
 expect(()=>e.editChapter(3,'split','第二章')).toThrow(/两章/);e.units.splice(e.units.indexOf(a),1);
 expect(()=>e.saveManualQuiz(q.id,pair)).toThrow(/不完整/);
 e.updateUnitNarration(id,'原句原句');expect(()=>e.saveManualBoard(id,'板书',[{text:'触发',anchor:'原句'}])).toThrow();
});
it('rejects definite differences in negation / factual digits and leaves review pending',()=>{
 const u=e.units[0]!;e.updateUnitNarration(u.id,'不得提高到10。');for(const reading of ['可以提高到10。','不得提高到100。']){
 e.updateUnitTtsInput(u.id,reading);e.markUnitReviewed(u.id,true);expect(u.reviewed).toBe(false);expect(e.impactNotice).toContain('数字或否定');}
});
