export interface ReviewAnchor {
 project:string;revision:number;seq:number;job:string;receipt:string;page:number;unit:string;time:number;label:string;
}
type Scope=Pick<ReviewAnchor,'project'|'revision'|'seq'|'job'|'receipt'>;
export function canLocate(a:ReviewAnchor,s:Scope,units:{id:string;page:number}[],scenes:string[]):boolean{
 return !!s.project&&!!s.job&&!!s.receipt&&a.project===s.project&&a.revision===s.revision&&a.seq===s.seq&&a.job===s.job&&a.receipt===s.receipt&&
   Number.isSafeInteger(a.time)&&a.time>=0&&scenes.includes(a.unit)&&units.some(u=>u.id===a.unit&&u.page===a.page);
}
