import type { JobEvent } from './ipc/types';

const stages = ['preflight','voice','render','mux','qc','completion'];
const statuses = ['queued','running','pausing','paused','interrupted','low_disk','succeeded','cancelled','failed','blocked'];
const safe = (x:string, choices:string[]) => choices.includes(x) ? x : 'unknown';
export function diagnosticSummary(events:JobEvent[]):string {
  // Anonymous, export-local unit ordinals. No raw IDs, host/user names, error strings, paths or narration.
  const ids = new Map<string,number>();
  return JSON.stringify({version:1,events:events.map(e=>{
    if(e.unit_id && !ids.has(e.unit_id)) ids.set(e.unit_id,ids.size+1);
    return {seq:Number.isSafeInteger(e.seq)?e.seq:null,stage:safe(e.stage,stages),status:safe(e.status,statuses),
      unit:e.unit_id?ids.get(e.unit_id):null,done:Number.isSafeInteger(e.done)?e.done:null,total:Number.isSafeInteger(e.total)?e.total:null};
  })});
}
export function medianMs(values:number[]):number|null {
  const a=values.filter(x=>Number.isFinite(x)&&x>0).slice(-20).sort((x,y)=>x-y);
  if(a.length<3)return null;
  const i=a.length>>1;
  return a.length%2?a[i]!:(a[i-1]!+a[i]!)/2;
}
export function jobClock(events:JobEvent[],now:number):number {
  if(!events.length)return 0;
  let ms=0;
  for(let i=0;i<events.length;i++){
    const e=events[i]!;
    if(e.status==='running') ms+=Math.max(0,(events[i+1]?.at_ms??now)-e.at_ms);
  }
  return ms;
}
// Only explicitly measured completed units of the same stage and cache class contribute.
// Old unsplit timings and legacy records cannot manufacture an ETA.
export function phaseEstimate(events:JobEvent[],history:Record<string,number[]>={}):{remaining:number; mode:string}|null {
  const last=events.at(-1);
  if(!last||last.total===null||last.status!=='running'||!last.total)return null;
  const samples=new Map<string,number[]>(); let current:JobEvent|undefined;let mode:string|undefined;
  for(const e of events){
    if(e.job_id!==last.job_id||e.stage!==last.stage){current=undefined;continue;}
    if(e.status!=='running'){current=undefined;continue;}
    if(e.event==='processing_unit'){current=e;continue;}
    if(e.event!=='unit_reused'&&e.event!=='unit_computed')continue;
    mode=e.event;
    if(current&&current.unit_id===e.unit_id&&e.at_ms>current.at_ms){
      const a=samples.get(mode)??[];a.push(e.at_ms-current.at_ms);samples.set(mode,a);
    }
    current=undefined;
  }
  if(!mode)return null;
  const prior=last.stage==='render' && Array.isArray(history?.[mode]) ? history[mode]! : [];
  const median=medianMs([...prior,...(samples.get(mode)??[])]);
  return median===null?null:{remaining:median*Math.max(0,last.total-last.done),mode};
}

// Only a contiguous, validated database prefix enters the store. Late / duplicate frames
// are idempotent, but conflicting duplicates are evidence of corruption, not updates.
export function contiguous(history:JobEvent[],incoming:JobEvent[],job:string,project:string,revision:number):JobEvent[]|null {
  const cursor=history.at(-1)?.seq??0;
  const seen=new Map<number,JobEvent>();const known=new Map(history.map(e=>[e.seq,e]));
  const identity=(e:JobEvent)=>JSON.stringify([e.v,e.project_id,e.revision,e.stage,e.status,e.unit_id,e.done,e.total,e.event,e.at_ms]);
  for(const e of incoming) {
    if(e.job_id!==job||e.project_id!==project||e.revision!==revision||e.v!==1||!Number.isSafeInteger(e.seq)||e.seq<1)return null;
    const prior=known.get(e.seq)??seen.get(e.seq);
    if(prior && identity(prior)!==identity(e))return null;
    if(e.seq>cursor)seen.set(e.seq,e);
  }
  const sorted=[...seen.values()].sort((a,b)=>a.seq-b.seq);
  return sorted.some((e,i)=>e.seq!==cursor+i+1)?null:sorted;
}
