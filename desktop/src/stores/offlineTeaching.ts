import type {DraftCourse} from '../ipc/types';
import type {DemoUnitExtended as Unit} from '../fixtures/demoCourse';
import {questionProblem} from '../ipc/quizDisclosure';
import {quizProblem} from '../ipc/teachingPlan';

export interface QuizInput {question:string;options:string[];answer:string;takeaway:string;questionVoice:string;answerVoice:string;seconds:number}
type ChapterOp='split'|'rename'|'merge';
interface Access {units():Unit[];draft():DraftCourse;template(d:DraftCourse):void;scope():string;readonly():boolean;hasMarks(id:string):boolean;select(id:string):void;changed(p:number[]):void}
const copy=<T>(x:T):T=>JSON.parse(JSON.stringify(x));const key=(x:unknown)=>JSON.stringify(x);
const usable=(s:string)=>!!s.trim()&&[...s].length<=1800&&!s.includes('\0');
function clearMedia(u:Unit){u.reviewed=false;delete u.audioDataUrl;u.peaks=[];u.duration_ms=Math.max(2400,[...u.narration].length*190);}
export function offlineTeaching(a:Access){
 const history:{scope:string;reverse:()=>void}[]=[];
 function edit(){if(a.readonly())throw Error('只读或版本冲突，未更改。');}
 function target(id:string){edit();const u=a.units().find(u=>u.id===id);if(!u||u.locked)throw Error('原句不存在或已锁定。');return u;}
 function checkpoint(fn:()=>void){history.push({scope:a.scope(),reverse:fn});}
 function saveManualQuiz(id:string,input:QuizInput){
  const anchor=target(id),units=a.units(),d=a.draft(),p=anchor.page;
  const args={...input,question:input.question.trim(),options:input.options.map(o=>o.trim()),answer:input.answer.trim(),takeaway:input.takeaway.trim(),questionVoice:input.questionVoice.trim(),answerVoice:input.answerVoice.trim()};
  const problem=quizProblem(args.question,args.options,args.answer,args.takeaway,args.seconds,args.questionVoice);
  if(problem)throw Error(problem);if(!usable(args.questionVoice)||!usable(args.answerVoice))throw Error('问题和讲评均须有 1 到 1800 字旁白。');
  const editing=anchor.kind==='question'||anchor.kind==='answer';const pair=editing?units.filter(u=>u.question_id===anchor.question_id):[];
  if(editing&&(pair.length!==2||pair[0]!.kind!=='question'||pair[1]!.kind!=='answer'||pair.some(u=>u.locked||u.chapter!==anchor.chapter)))throw Error('题组不完整、已锁定或跨章。');
  const uid=crypto.randomUUID(),qid=editing?pair[0]!.id:'manual-q-'+uid,aid=editing?pair[1]!.id:'manual-a-'+uid;
  const coreId='manual-source-'+uid;
  const before=pair.map(copy);const card={question:args.question,options:args.options};
  const make=(base:Unit|undefined,kind:'question'|'answer',idx:number):Unit=>{
   const question=kind==='question',voice=question?args.questionVoice:args.answerVoice;
   const u:Unit=base?copy(base):{id:idx?aid:qid,page:p,chapter:anchor.chapter,kind,narration:voice,core_ids:[...anchor.core_ids,coreId],reference:'neutral',speed:1,pause_after_ms:400,thinking_ms:0,seed:100+idx,temperature:0.7,locked:false,reviewed:false,peaks:[],duration_ms:0};
   u.narration=voice;if(base?.narration!==voice)delete u.tts_input;
   u.card=question?{...card}:{...card,answer:args.answer,...(args.takeaway?{takeaway:args.takeaway}:{})};u.thinking_ms=question?args.seconds*1000:0;u.question_id=base?.question_id??qid;clearMedia(u);return u;
  };
  if(!editing && units.some(u=>u.kind==='question'&&u.page===p&&u.card?.question===args.question))throw Error('本页已有相同题干，未重复加入。');
  const next=[make(pair[0],'question',0),make(pair[1],'answer',1)];
  const leak=questionProblem(next[0]!,next);if(leak)throw Error(leak);
  if(editing){for(let i=0;i<2;i++)units.splice(units.indexOf(pair[i]!),1,next[i]!);}
  else {a.template({...d,core_items:[...d.core_items,{id:coreId,page:p,text:'人工题组原句',source_id:anchor.id,quote:anchor.narration}]});units.splice(units.indexOf(anchor)+1,0,...next);}
  const verify=next.map(key);const pages=[...new Set(next.map(x=>x.page))];
  checkpoint(()=>{const live=next.map(x=>units.find(y=>y.id===x.id));if(live.some((x,i)=>!x||key(x)!==verify[i]))throw Error('题组已有后续编辑，不能覆盖。');
   if(editing){live.forEach((x,i)=>{const restored=copy(before[i]!);clearMedia(restored);units.splice(units.indexOf(x!),1,restored);});}
   else{live.forEach(u=>units.splice(units.indexOf(u!),1));const draft=a.draft();a.template({...draft,core_items:draft.core_items.filter(c=>c.id!==coreId||units.some(u=>u.core_ids.includes(c.id)))});}
   a.select(anchor.id);a.changed(pages);
  });a.select(qid);a.changed(pages);
 }
 function editChapter(page:number,op:ChapterOp,value:string){
  edit();const units=a.units(),d=a.draft(),chapters=copy(d.chapters),first=units.find(u=>u.page===page);if(!first)throw Error('页面没有语段。');
  const id=first.chapter,ix=chapters.findIndex(c=>c.id===id),start=units.find(u=>u.chapter===id)?.page,title=value.trim();
  if(ix<0)throw Error('章节不存在。');
  if(op!=='merge'&&(!title||[...title].length>160||/[\u0000-\u001f\u007f]/u.test(title)))throw Error('章标题须为 1 至 160 字的单行文字。');
  if(op==='split'&&page===start)throw Error('本页已经是章节起点。');
  if(op==='merge'&&(ix===0||page!==start))throw Error('请选择非首章的起始页。');
  const affected=units.filter(u=>u.chapter===id&&(op!=='split'||u.page>=page));
  if(affected.some(u=>u.locked))throw Error('章节包含锁定语段，请先解除锁定。');
  const nextId=op==='split'?Math.max(...chapters.map(c=>c.id))+1:op==='merge'?chapters[ix-1]!.id:id;
  if(op==='split'){const moving=new Set(affected.map(u=>u.id));if(affected.some(u=>u.question_id&&units.some(v=>v.question_id===u.question_id&&!moving.has(v.id))))throw Error('不能把一道题及其讲评分在两章。');chapters.splice(ix+1,0,{id:nextId,title});}
  if(op==='rename'){if(title===chapters[ix]!.title)return;chapters[ix]!.title=title;}
  if(op==='merge')chapters.splice(ix,1);
  const pages=[...new Set(affected.map(u=>u.page))];const expected=affected.map(u=>u.id);const saved=copy(d.chapters);
  affected.forEach(u=>{u.chapter=nextId;u.reviewed=false;});a.template({...d,chapters});a.changed(pages);
  checkpoint(()=>{const draft=a.draft(),live=expected.map(uid=>units.find(u=>u.id===uid));if(key(draft.chapters)!==key(chapters)||live.some(u=>!u||u.chapter!==nextId||u.locked)||units.some(u=>u.chapter===nextId&&!expected.includes(u.id)&&op==='split'))throw Error('章节已有后续更改，未撤销。');
   live.forEach(u=>{u!.chapter=id;u!.reviewed=false;});a.template({...draft,chapters:saved});a.changed(pages);});
 }
 function saveManualBoard(id:string,title:string,items:{text:string;anchor:string}[]){
  const u=target(id);if(u.kind==='question'||u.kind==='answer'||u.visual?.marks.length)throw Error('题卡或现有圈画与板书冲突。');
  if(!title.trim()||items.length<1||items.length>4||items.some(t=>!t.text.trim()||[...t.text.trim()].length>12||!t.anchor.trim()||u.narration.indexOf(t.anchor)<0||u.narration.indexOf(t.anchor)!==u.narration.lastIndexOf(t.anchor))||new Set(items.map(t=>t.anchor)).size!==items.length)throw Error('板书需要 1 至 4 个短语及各自唯一的原句触发词。');
  if(a.hasMarks(id))throw Error('原句已有手工圈画，不能叠加板书。');
  const prior=u.visual?copy(u.visual):undefined;u.visual={...u.visual,marks:[],board:{title:title.trim(),flow:false,items:copy(items)}};const stamp=key(u.visual),original=u.narration;clearMedia(u);a.changed([u.page]);
  checkpoint(()=>{const live=target(id);if(key(live.visual)!==stamp||live.narration!==original)throw Error('原句或板书已改变。');live.visual=prior;clearMedia(live);a.changed([live.page]);});
 }
 return {saveManualQuiz,editChapter,saveManualBoard,undoTeachingEdit(){edit();const entry=history.at(-1);if(!entry||entry.scope!==a.scope())throw Error('当前项目没有可撤销的编排。');entry.reverse();history.pop();},clear:()=>{history.length=0;}};
}
