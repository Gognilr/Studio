import language from '../../../crates/domain/src/quiz-language.json';
import type { DraftUnit } from './types';
const compact=(s:string)=>s.replace(/\s/gu,'').toLowerCase();
export const DISCLOSURE='问题画面、字幕或实际读法可能提前揭示答案，请分到讲评段。';
export function revealsAnswer(text:string,options:string[],answer:string):boolean{
  const key=compact(answer);if(!key)return false;
  const names=[key],i=options.indexOf(answer),ordinal=language.ordinals[i];
  if(ordinal){const letter=String.fromCharCode(97+i);names.push('第'+ordinal+'项','第'+(i+1)+'项','选项'+letter);
    if(key[0]===letter && '.．、:：'.includes(key[1]??'\0')){names.push(letter);if(key.slice(2))names.push(key.slice(2));}}
  // Same finite cue/option grammar as studio-domain. Punctuation pauses may
  // separate an explicit cue from its operand, not arbitrary words.
  const opts=options.map(compact);
  const full=[...compact(text.replace(/[\r\n]/gu,'。'))].filter(c=>!language.quotation.includes(c)).join('');
  const enumerated=opts.length>=2 && opts.every(o=>full.includes(o));
  const trimPause=(s:string)=>{let i=0;while(i<s.length && language.pauses.includes(s[i]!))i++;return s.slice(i);};
  let prior='';
  for(const raw of full.split(/[。！？!?；;]/u).filter(Boolean)){
    const chars=[...raw];while(chars.length && language.trim.includes(chars[0]!))chars.shift();
    while(chars.length && language.trim.includes(chars.at(-1)!))chars.pop();
    const s=chars.join('');if(!enumerated && names.includes(s))return true;
    const says=(left:string,right:string,reverse:boolean)=>{
      const complete=(head:string,rhs:string)=>{
        rhs=trimPause(rhs);if(!rhs.startsWith(right))return false;
        if(!reverse && opts.some(o=>o!==key && o.length>right.length && o.startsWith(right) && rhs.startsWith(o)))return false;
        if(reverse && opts.some(o=>o!==key && o.length>left.length && o.endsWith(left) && head.endsWith(o.slice(0,-left.length))))return false;
        if(language.question_heads.some(p=>head.endsWith(p)) || (reverse && language.alternatives.some(p=>head.endsWith(p))))return false;
        const tail=rhs.slice(right.length),rest=trimPause(tail);
        if(reverse && right==='正确' && rest.startsWith('答案'))return false;
        if(language.question_particles.some(p=>rest.startsWith(p)) || language.question_continuations.some(p=>tail.startsWith(p)))return false;
        if(language.alternatives.some(a=>rest.startsWith(a) && opts.some(o=>rest.slice(a.length).startsWith(o))))return false;
        return !(tail!==rest && opts.some(o=>o!==key && rest.startsWith(o) &&
          language.choice_tails.some(p=>trimPause(rest.slice(o.length)).startsWith(p))));
      };
      for(let i=s.indexOf(left);i>=0;i=s.indexOf(left,i+left.length))
        if(complete(s.slice(0,i),s.slice(i+left.length)))return true;
      return !!prior && prior.endsWith(left) && complete(prior.slice(0,-left.length),s);
    };
    if(names.some(n=>language.prefix.some(p=>says(p,n,false)) || language.suffix.some(p=>says(n,p,true)) ||
      language.frames.some(([v,end])=>!!v && !!end && (says(v,n+end,false) || says(v+n,end,false)))))return true;
    prior=language.prefix.some(p=>s.endsWith(p))?s:'';
  }
  return false;
}
export function questionProblem(q:DraftUnit,units:DraftUnit[]){
  if(q.kind!=='question'||!q.card)return '';
  const a=units.find(u=>u.kind==='answer'&&q.question_id&&u.question_id===q.question_id)?.card?.answer;
  return a && [q.card.question,q.narration,q.tts_input??''].some(s=>revealsAnswer(s,q.card!.options,a))?DISCLOSURE:'';
}