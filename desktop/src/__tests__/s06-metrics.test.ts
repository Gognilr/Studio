import {describe,it,expect} from 'vitest';
import {contiguous,medianMs,phaseEstimate,jobClock,diagnosticSummary} from '../productionMetrics';
import type {JobEvent} from '../ipc/types';
const make=(t:number,patch:Partial<JobEvent>={}):JobEvent=>({v:1,job_id:'J-secret',project_id:'客户姓名',revision:1,seq:1,stage:'render',status:'running',event:'processing_unit',unit_id:'u-1',done:0,total:12,at_ms:t,...patch});
describe('S06 production event projection',()=>{
  it('requires three positive comparable observations and caps chronological window at twenty before sorting',()=>{
    expect(medianMs([])).toBeNull();expect(medianMs([10,20])).toBeNull();
    expect(medianMs([10,20,100000])).toBe(20);
    expect(medianMs(Array.from({length:21},(_,i)=>i+1))).toBe(11.5);
  });
  it('a pause never consumes elapsed time and no future phase creates an estimate',()=>{
    expect(jobClock([make(0),make(100,{status:'paused'}),make(60100)],60200)).toBe(200);
    expect(phaseEstimate([make(0,{total:null})])).toBeNull();
  });
  it('does not mix cache hits with re-encoding, even with an outlier',()=>{
    const e:JobEvent[]=[];let t=0;let n=0;
    for(const [duration,reused] of [[10,0],[20,0],[3000,0],[1,1],[2,1]]){
      e.push(make(t,{done:n}));t+=duration!;e.push(make(t,{done:++n,event:reused?'unit_reused':'unit_computed'}));
      if(n===3)expect(phaseEstimate(e)?.remaining).toBe(180);
    }
    expect(phaseEstimate(e)).toBeNull();
  });
  it('never exports raw identifiers or event text, even for unknown enumerations',()=>{
    const e=make(0,{stage:'host-private',unit_id:'recording-X',event:'sk-demo path X:/secret 演示讲稿',status:'private'});
    const text=diagnosticSummary([e]);for(const v of ['host-private','recording-X','sk-demo','secret','客户姓名','讲稿','private'])expect(text).not.toContain(v);
  });
});

it('replays duplicates, out-of-order delivery, torn prefixes and late old jobs without manufacturing a phase',()=>{
 const a=make(1),b=make(2,{seq:2}),c=make(3,{seq:3});
 const take=(events:JobEvent[])=>contiguous([a],events,a.job_id,a.project_id,a.revision);
 expect(take([c,b,a,b])).toEqual([b,c]);expect(take([c])).toBeNull();
 expect(take([b,{...b,total:999}])).toBeNull();expect(take([{...b,job_id:'old'}])).toBeNull();
});

it('seeds an explicitly observed class with local previous jobs but never projects future stages',()=>{
 const es=[make(0),make(10,{event:'unit_reused',done:1})];
 expect(phaseEstimate(es,{unit_reused:[10,20],unit_computed:[1000,1000,1000]})?.remaining).toBe(110);
 expect(phaseEstimate([make(1,{stage:'mux',total:null})],{unit_reused:[10,20,30]})).toBeNull();
});
