import disclosureExamples from '../../../crates/domain/tests/fixtures/quiz-disclosure.json';
import {revealsAnswer} from '../ipc/quizDisclosure';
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

it('fix07 blocks the ordinary question edit before review and preserves it for correction',()=>{
 e.saveManualQuiz(e.units[0]!.id,pair);const q=e.units[1]!;
 e.updateUnitNarration(q.id,'正确答案是乙项。');for(const u of e.units)e.markUnitReviewed(u.id,true);
 console.log('R09 actual pending',e.unreviewedCount,'text',q.narration,'think',q.thinking_ms);
 expect(q.narration).toBe('正确答案是乙项。');expect(e.unreviewedCount).toBe(1);
 e.undoLastEdit();e.updateUnitTtsInput(q.id,'正确答案是乙项。');e.reviewAndAdvance(q.id);expect(q.reviewed).toBe(false);
 const draft=e.buildDraftCoursePayload('练习','内部',s.deckSha256);
 e.restoreProject({draft,workspace:{reviewed_ids:e.units.map(u=>u.id),annotations:[]},project:{id:'f1b',active_rev:1}} as any,8);
 expect(e.units[1]?.reviewed).toBe(false);expect(e.units[1]?.tts_input).toBe('正确答案是乙项。');
 e.updateUnitTtsInput(q.id,'');e.updateUnitNarration(q.id,'甲项、乙项，哪项符合条件？');e.markUnitReviewed(q.id,true);expect(e.units[1]?.reviewed).toBe(true);
});

it('fix07 binds to the paired answer after reorder, answer switch and undo',()=>{
 e.saveManualQuiz(e.units[0]!.id,pair);const q=e.units[1]!, id=q.id;
 e.markUnitReviewed(id,true);e.saveManualQuiz(id,{...pair,options:['乙项','甲项'],answer:'甲项'});
 expect(e.units[1]!.reviewed).toBe(false);expect(e.units[2]!.card?.answer).toBe('甲项');
 expect(()=>e.saveManualQuiz(id,{...pair,options:['乙项','甲项'],answer:'甲项',questionVoice:'正确答案是第二项。'})).toThrow(/提前揭示/);
 e.undoTeachingEdit();expect(e.units[2]!.card?.answer).toBe('乙项');expect(e.units[1]!.card?.options).toEqual(['甲项','乙项']);expect(e.units[1]!.reviewed).toBe(false);
 expect(()=>e.saveManualQuiz(id,{...pair,question:'正确答案是乙项。'})).toThrow(/提前揭示/);
 expect(()=>e.saveManualQuiz(id,{...pair,questionVoice:'答案是乙项还是甲项？'})).not.toThrow();
});

it('fix07 distinguishes option enumeration and prompts from disclosures in the same text',()=>{
 for(const text of ['逐项考虑：甲项。乙项。','请选择：甲项或乙项。','正确答案是哪项？','正确答案是乙项还是甲项？','答案是乙项吗？','甲项或乙项符合条件吗？'])
   expect(revealsAnswer(text,pair.options,pair.answer),text).toBe(false);
 for(const text of ['正确答案是乙项。','选项为甲项、乙项。正确答案是乙项。','乙项。','乙项是正确的。','正确答案是：“乙项”。','正确答案是第二项。'])
   expect(revealsAnswer(text,pair.options,pair.answer),text).toBe(true);
});

it('fix07 review timeline holds the question for six seconds before selecting the answer',()=>{
 e.saveManualQuiz(e.units[0]!.id,pair);
 const q=e.units[1]!,a=e.units[2]!,qs=e.timeline.find(x=>x.unitId===q.id)!,as=e.timeline.find(x=>x.unitId===a.id)!;
 const begin=qs.startMs+q.duration_ms+q.pause_after_ms;
 console.log('quiz planning ms: question starts',qs.startMs,'silent hold begins',begin,'answer starts',as.startMs);
 expect(as.startMs-begin).toBe(6000);e.seekToMs(begin+5999);expect(e.selectedUnitId).toBe(q.id);e.seekToMs(begin+6000);expect(e.selectedUnitId).toBe(a.id);
});

it('r204 retains a valid question through creation and checks the three independent pre-reveal channels',()=>{
 const source=e.units[0]!.id;
 e.saveManualQuiz(source,pair);
 const initial=e.buildDraftCoursePayload('题组','内部',s.deckSha256);
 const ids=initial.units.map(u=>u.id);
 const restore=(draft:typeof initial)=>e.restoreProject({draft,workspace:{reviewed_ids:ids,annotations:[]},project:{id:'f1b',active_rev:1}} as any,8);
 for(const [text,allow] of [['正确答案是，乙项。',false],['本题选乙项。',false],['乙项就是正确答案。',false],['正确答案是乙项。',false],['甲项还是乙项？',true],['答案是乙项吗？',true]] as const) {
   for(const field of ['narration','tts_input','question'] as const){
     restore(initial);
     const q=e.units[1]!;
     if(field==='narration') e.updateUnitNarration(q.id,text);
     else if(field==='tts_input') e.updateUnitTtsInput(q.id,text);
     else if(!allow){expect(()=>e.saveManualQuiz(q.id,{...pair,question:text})).toThrow(/提前揭示/);}
     else e.saveManualQuiz(q.id,{...pair,question:text});
     // A legacy payload may already contain an unverified card/reading and old reviewed IDs.
     const d=JSON.parse(JSON.stringify(initial)) as typeof initial;
     if(field==='question'){for(const u of d.units.slice(1,3))u.card!.question=text;}
     else d.units[1]![field]=text;
     restore(d);e.markUnitReviewed(q.id,true);
     expect(e.units[1]!.reviewed,text+' / '+field).toBe(allow);
     expect(e.units[1]!.thinking_ms).toBe(6000);
     expect(e.units[2]!.narration).toBe(pair.answerVoice);
   }
 }
});

it('r204 shared quiz disposition: punctuation, enumeration, predicates, interrogatives, ordinal and overlapping options',()=>{
 const faults=[];
 for(const g of disclosureExamples)for(const [text,leak] of g.cases){
   if(typeof text!=='string'||typeof leak!=='boolean')throw Error('invalid quiz fixture');
   if(revealsAnswer(text,g.options,g.answer)!==leak)faults.push({text,leak});
 }
 expect(faults).toEqual([]);
});
