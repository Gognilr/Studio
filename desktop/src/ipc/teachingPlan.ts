import type { MarkKind, QuizCard, UnitKind, VoiceTone } from './types';

export type TeachingMark = { target: string; anchor: string; kind: MarkKind };
export type TeachingBoard = { unit_index: number; title: string; items: { text: string; anchor: string }[] };
export type TeachingUnit = {
  page: number; chapter: string; kind: UnitKind; narration: string; core_keys: string[]; tone: VoiceTone;
  pair?: string | null; card?: QuizCard | null; mark?: TeachingMark | null;
};
export interface TeachingProposal {
  schema_version: 1;
  chapters: { key: string; title: string }[];
  core_items: { key: string; page: number; source_id: string; quote: string; text: string }[];
  units: TeachingUnit[];
  gaps: { page: number; reason: string }[];
  boards: TeachingBoard[];
  review_notes: { page: number; unit_index: number | null; code: string; message: string }[];
}
export type Box = [number, number, number, number];
export interface Edition {
  narration: string;
  useMark: boolean; mark: TeachingMark | null; box: Box | null; imageHash: string | null;
  useBoard: boolean; board: TeachingBoard | null;
  question: string; options: string[]; answer: string; takeaway: string; thinkSeconds: number;
}
export interface Group { key: number; indices: number[] }
export interface Adoption { project: string; revision: number; source: string; request: string }
export const copy = <T>(x:T):T => JSON.parse(JSON.stringify(x));
export function groups(plan: TeachingProposal): Group[] {
  const used = new Set<number>(), out: Group[] = [];
  plan.units.forEach((unit, i) => {
    if (used.has(i)) return;
    const indices = unit.kind === 'question' && unit.pair
      ? [i, ...plan.units.flatMap((u,k) => k>i && u.kind==='answer' && u.pair===unit.pair ? [k] : [])] : [i];
    indices.forEach(n => used.add(n)); out.push({ key:i, indices });
  });
  return out;
}
export function editions(plan: TeachingProposal): Edition[] {
  return plan.units.map((u, i) => {
    const board = plan.boards.find(b=>b.unit_index===i);
    const answer = u.kind === 'question' ? plan.units.find(a=>a.kind==='answer' && a.pair===u.pair)?.card : u.card;
    return { narration:u.narration, useMark:false, mark: u.mark ? copy(u.mark) : null,
      box:null,imageHash:null,useBoard:false,board:board?copy(board):null,
      question:u.card?.question??'',options:[...(u.card?.options??[])],answer:answer?.answer??'',
      takeaway:answer?.takeaway??'',thinkSeconds:4 };
  });
}
export function validBox(b: Box | null): b is Box {
  return !!b && b.every(Number.isInteger) && b[0]>=0 && b[1]>=0 && b[2]>=1 && b[3]>=1 &&
    b[0]+b[2]<=1920 && b[1]+b[3]<=1080;
}
function once(text:string,term:string) { return term.trim()!=='' && text.indexOf(term)>=0 && text.indexOf(term)===text.lastIndexOf(term); }
export function quizProblem(question:string, options:string[], answer:string, takeaway:string, seconds:number, narration:string) {
  const valid=(s:string)=>!!s.trim() && [...s].length<=1000 && !/[\x00-\x09\x0b-\x1f\x7f-\x9f]/u.test(s);
  if(!valid(question)||options.length<2||options.length>12||options.some(o=>!valid(o))||
     new Set(options.map(o=>o.trim())).size!==options.length) return '题干和选项各最多 1000 字，须有 2 至 12 个不同选项。';
  if(!options.includes(answer)) return '请从当前选项中重新选择正确答案。';
  if(takeaway && !valid(takeaway)) return '小结最多 1000 字。';
  if(!Number.isInteger(seconds)||seconds<0||seconds>120) return '思考留白应为 0 到 120 秒的整数。';
  if(narration.includes(answer)||question.includes(answer)||/(?:正确答案|答案(?:是|为|[：:])|正确选项(?:是|为|[：:]))\s*[^？?\s]/u.test(narration+' '+question))return '问题画面或问题旁白可能提前揭示答案，请分到讲评段。';
  return '';
}
export function validateEdition(plan:TeachingProposal,group:Group,edits:Edition[]):string {
  const first=plan.units[group.key], lead=edits[group.key];
  if(!first || !lead) return '没有可采纳的语段。';
  if(first.kind==='question' || first.kind==='answer'){
    if(first.kind!=='question'||group.indices.length!==2||plan.units[group.indices[1]!]!.kind!=='answer') return '问题与讲评没有配对，不可写入。';
    if(group.indices.some(i=>plan.units[i]?.chapter!==first.chapter))return '问题与讲评不能跨章。';
    const defect=quizProblem(lead.question,lead.options,lead.answer,lead.takeaway,lead.thinkSeconds,lead.narration); if(defect)return defect;
  }
  for(const i of group.indices){
    const u=plan.units[i], e=edits[i]; if(!u||!e||!e.narration.trim())return '请填写旁白。';
    if([...e.narration].length>1800)return '单段旁白最多 1800 字，请先缩短或拆分，再加入讲稿。';
    if(!u.core_keys.length||!u.core_keys.every(k=>plan.core_items.some(c=>c.key===k && c.page===u.page && c.quote.trim())))return '有要点缺少本页出处，不可写入。';
    if(e.useMark&&e.useBoard) return '本段请选择一种画面动作，以免两个笔迹重叠。';
    if((u.kind==='answer'||u.kind==='question')&&(e.useBoard||e.useMark))return '互动题使用自己的画面，不能叠加圈画或板书。';
    if(e.useMark && (!e.mark?.target.trim()||!once(e.narration,e.mark.anchor)||!validBox(e.box)||!e.imageHash))
      return '请在本页原图圈定位置，填写目标和在讲稿中仅出现一次的触发词。';
    if(e.useBoard && (!e.board?.title.trim()||e.board.items.length<1||e.board.items.length>4||
        e.board.items.some(t=>!t.text.trim()||[...t.text.trim()].length>12||!once(e.narration,t.anchor))||
        new Set(e.board.items.map(t=>t.anchor)).size!==e.board.items.length))
      return '板书需 1 至 4 个短语，每项不超过 12 字，并各有唯一且不重复的讲稿触发词。';
  }
  return '';
}
export const teachingUnitId=(request:string,index:number)=>'tp-'+request.toLowerCase()+'-'+(index+1);
