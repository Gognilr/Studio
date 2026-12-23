import { createHash, webcrypto } from 'node:crypto';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { loadSampleStream, SAMPLE_CHUNK_SIZE, SAMPLE_STREAM_CAP } from '../ipc/sampleStream';
const {invoke}=vi.hoisted(()=>({invoke:vi.fn()}));
vi.mock('@tauri-apps/api/core',()=>({invoke}));
const lock={project_id:'p',base_revision:3,draft_seq:9};
const receipt={job_id:'sample1',scene_ids:['s1','s2'],duration_ms:5000};
const ack=(data:unknown)=>({ok:true,data,revision:3,draft_seq:9});
const bytes=Buffer.alloc(SAMPLE_CHUNK_SIZE+19,72);
const sha=createHash('sha256').update(bytes).digest('hex');
const info={job_id:'sample1',bytes:bytes.length,sha256:sha,duration_ms:5000,cues:[
 {scene_id:'s1',text:'前半段',start_ms:0,end_ms:1000},
 {scene_id:'s1',text:'后半段',start_ms:1000,end_ms:2250},
 {scene_id:'s2',text:'第二段',start_ms:2300,end_ms:4950}],peaks:[0,.5,1,.25]};
function chunk(offset:number){return {job_id:'sample1',offset,bytes_base64:bytes.subarray(offset,offset+SAMPLE_CHUNK_SIZE).toString('base64')};}
describe('verified native sample stream',()=>{
 beforeEach(()=>{invoke.mockReset();vi.stubGlobal('crypto',webcrypto);(window as any).__TAURI_INTERNALS__={};});
 afterEach(()=>{vi.unstubAllGlobals();delete (window as any).__TAURI_INTERNALS__;});
 it('reads ordered exact chunks, verifies real SHA, and preserves multi-cue scene times and wave peaks',async()=>{
   invoke.mockResolvedValueOnce(ack(info)).mockResolvedValueOnce(ack(chunk(0))).mockResolvedValueOnce(ack(chunk(SAMPLE_CHUNK_SIZE)));
   const progress=vi.fn();
   const loaded=await loadSampleStream(lock,receipt,()=>true,progress);
   expect(loaded?.blob.size).toBe(bytes.length);
   expect(loaded?.info.cues).toEqual(info.cues);
   expect(loaded?.info.peaks).toEqual(info.peaks);
   expect(progress).toHaveBeenLastCalledWith(bytes.length,bytes.length);
   expect(invoke).toHaveBeenLastCalledWith('media_sample_read_chunk',{req:expect.objectContaining({...lock,body:{job_id:'sample1',offset:SAMPLE_CHUNK_SIZE}})});
 });
 it('rejects corrupt chunks/hash, wrong cue coverage and oversize before fetching any media',async()=>{
   invoke.mockResolvedValueOnce(ack({...info,bytes:SAMPLE_STREAM_CAP+1}));
   await expect(loadSampleStream(lock,receipt,()=>true,()=>{})).rejects.toThrow('96 MiB');
   expect(invoke).toHaveBeenCalledTimes(1);
   invoke.mockResolvedValueOnce(ack({...info,cues:info.cues.slice(0,2)}));
   await expect(loadSampleStream(lock,receipt,()=>true,()=>{})).rejects.toThrow('覆盖');
   invoke.mockResolvedValueOnce(ack(info)).mockResolvedValueOnce(ack({...chunk(0),offset:1}));
   await expect(loadSampleStream(lock,receipt,()=>true,()=>{})).rejects.toThrow('媒体块');
   invoke.mockResolvedValueOnce(ack({...info,sha256:'a'.repeat(64)})).mockResolvedValueOnce(ack(chunk(0))).mockResolvedValueOnce(ack(chunk(SAMPLE_CHUNK_SIZE)));
   await expect(loadSampleStream(lock,receipt,()=>true,()=>{})).rejects.toThrow('内容校验失败');
 });
 it('does not expose a blob when the project becomes stale between chunk requests',async()=>{
   let current=true,resolve!:(x:unknown)=>void;
   invoke.mockResolvedValueOnce(ack(info)).mockReturnValueOnce(new Promise(r=>{resolve=r;}));
   const pending=loadSampleStream(lock,receipt,()=>current,()=>{});
   await vi.waitFor(()=>expect(invoke).toHaveBeenCalledTimes(2));
   current=false;resolve(ack(chunk(0)));
   expect(await pending).toBeNull();
   expect(invoke).toHaveBeenCalledTimes(2);
 });
});
