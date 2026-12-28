import rules from '../../../crates/media/src/reading-policy.json';

// Match complete, ordered quantities. Never generalize numbers inside identifiers.
// Normalization is deliberately limited to the two approved reading contexts.
const ord=new RegExp(rules.ordinal,'gu'), minute=new RegExp(rules.minute,'gu');
const number=new RegExp(rules.number,'gu'), negative=new RegExp(rules.negative,'gu'), id=new RegExp(rules.identifier,'gu');
const clauseBreak=new RegExp(rules.clauseBreak,'u'), action=new RegExp(rules.action,'u'), quantityContext=new RegExp(rules.quantityContext,'u');
const sentenceBreak=new RegExp(rules.sentenceBreak,'u');
const ordinaryClause=new RegExp(rules.ordinaryClause,'u'), readyClause=new RegExp(rules.readyClause,'u'), pageHeading=new RegExp(rules.pageHeading,'u'), sectionLabel=new RegExp(rules.sectionLabel,'u');
const hasNumber=new RegExp(rules.number,'u'), hasNegative=new RegExp(rules.negative,'u');
const digit=(d:string)=>'一二三四五六七八九'[Number(d)-1]??d;
function signature(raw:string) {
  const t=raw.replace(ord,(_,d:string)=>'第'+digit(d)+'页').replace(minute,(_,v:string,d:string)=>v+digit(d)+'分钟').replaceAll('頁','页').replaceAll('鐘','钟');
  const tight=(x:string)=>x.replace(/[\s"'“”‘’「」]/gu,'');
  const scope=(x:string)=>tight(x.replace(/\.+$/u,''));
  const quantities:string[]=[]; const actions:string[]=[];
  for (const sentence of t.split(sentenceBreak)) {
    let actionHere=false, numberHere=false;
    const context:string[]=[];
    for (const part of sentence.split(clauseBreak)) {
      const clause=scope(part);
      if(action.test(clause)||hasNegative.test(clause)){actions.push(clause);actionHere=true;}
      const numeric=hasNumber.test(clause);
      if(numeric&&quantityContext.test(clause))quantities.push(clause);
      numberHere||=Array.from(clause.matchAll(number)).some(m=>!sectionLabel.test(tight(m[0])));
      // Complete instructional reading expressions have a narrow canonical
      // spelling; all other clauses (including unknown conditions) stay exact.
      if(ordinaryClause.test(clause))context.push(clause.replace('叶面','页面').replace('首册','手册'));
      else if(readyClause.test(clause))context.push(clause.replace('就序','就绪'));
      else context.push(clause.replace(pageHeading,'$1页$2')); // numeric guard still refuses 页→夜
    }
    // A critical fact may depend on any clause of its own sentence. Do not
    // discard an unknown preceding/following proposition based on vocabulary.
    const bound='@'+context.join('，');
    if(actionHere)actions.push(bound);
    if(numberHere)quantities.push(bound);
  }
  return [Array.from(t.matchAll(number),m=>tight(m[0])),Array.from(t.matchAll(negative),m=>tight(m[0])),Array.from(t.matchAll(id),m=>m[0]).filter(s=>/\d/u.test(s)&&/[A-Za-z_-]/u.test(s)),quantities,actions];
}
export function sameReadingFacts(source:string,reading:string,terms:readonly string[]=[]):boolean {
  return source===reading || (terms.every(t=>!t||source.split(t).length===reading.split(t).length)
    && JSON.stringify(signature(source))===JSON.stringify(signature(reading)));
}
