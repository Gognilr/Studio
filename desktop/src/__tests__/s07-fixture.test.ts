/** Create only from S01's synthetic F1b. The same UI actions are used on fresh imports. */
import {it,expect} from 'vitest';
import {createPinia,setActivePinia} from 'pinia';
import {useEditorStore} from '../stores/editor';
import {useImportSessionStore} from '../stores/session';
import {createDemoSlides} from '../fixtures/demoCourse';
import {readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import {createHash} from 'node:crypto';
it.skipIf(!process.env.STUDIO_S07_F1B || !process.env.STUDIO_S07_EVIDENCE)('builds F1b from source notes with explicit neutral synthetic narration, two offline quiz pairs, second chapter and board',()=>{
 const dir=process.env.STUDIO_S07_F1B!,out=process.env.STUDIO_S07_EVIDENCE!;
 const fixture=JSON.parse(readFileSync(join(dir,'expected.json'),'utf8'));
 expect(fixture.seed).toBe(20261226);expect(fixture.pages.length).toBe(4);
 setActivePinia(createPinia());const e=useEditorStore(),s=useImportSessionStore();s.demoMode=false;s.deckTitle='虚构培训';
 s.deckSha256=createHash('sha256').update(readFileSync(join(dir,"虚构 课件's.pptx"))).digest('hex');
 const template=createDemoSlides()[0]!;
 s.slides=fixture.pages.map((p:{title:string,page:number,paragraphs:string[]})=>({...template,title:p.title,page:p.page,sourceNotes:p.paragraphs.join('\n')}));
 e.loadFromSlides(s.slides);const anchor=(p:number)=>e.units.find(u=>u.page===p&&u.kind!=='question'&&u.kind!=='answer')!;
 for(const q of fixture.questions)e.saveManualQuiz(anchor(q.page).id,{question:q.prompt,options:[q.answer,'直接操作'],answer:q.answer,takeaway:'先核对，再操作。',questionVoice:q.prompt,answerVoice:'先核对虚构记录。',seconds:q.think_seconds});
 e.editChapter(1,'rename','第一章：核对');e.editChapter(3,'split','第二章：记录;#=复核');e.saveManualBoard(anchor(2).id,'复核',[{text:'复核',anchor:'核对'}]);
 const draft=e.buildDraftCoursePayload('虚构培训','测试',s.deckSha256);expect(draft.units.length).toBe(12);expect(draft.units.filter(u=>u.page===3&&!u.question_id)[1]?.narration).toContain("第3页第二句");expect(draft.units.filter(u=>u.kind==='question').length).toBe(2);
 writeFileSync(join(out,'f1b-draft.json'),JSON.stringify(draft,null,2));
});
