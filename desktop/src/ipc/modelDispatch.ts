import type {TeachingProposal} from './teachingPlan';
import { invoke } from '@tauri-apps/api/core';
import { isTauriRuntime } from './client';
import { IPC_PROTOCOL_VERSION, type IpcResponse } from './types';
import { buildScope, scopeSha, type ScopeDraft } from './scope';

export interface Rates {
  max_context:number; input_cents_per_million:number; output_cents_per_million:number;
  effective_date:string; image_cents_each:number|null;
}
export interface Quote { ticket:string; worst_cents:number; already_cents:number; calls_used:number; valid_seconds:number;cached?:Answer|null;prior_status?:string|null }
export interface Suggestion {page:number;source:'title'|'body'|'notes'|'image'; quote:string; outline:string; narration:string; visual_note:string}
export interface ReviewUnit{id:string;page:number;narration:string}
export interface ReviewIssue{page:number;unit_key:string;source_id:string;quote:string;issue:string;suggestion:string}
export interface Answer {teaching?:TeachingProposal|null;review?:ReviewIssue[]|null;pages:Suggestion[];actual_cents:number|null;held_cents:number;request_id:string}
export async function local<T>(name:'model_prepare_probe'|'model_saved_key'|'model_clear_key'|'model_receipts'|'model_prepare_send'|'model_drop_ticket'|'model_dispatch',body:unknown):Promise<T>{
  if (!isTauriRuntime()) throw new Error('请使用本机桌面端，网页演示不会发送。');
  let response:IpcResponse<T>;
  try {response=await invoke(name,{req:{v:IPC_PROTOCOL_VERSION,request_id:crypto.randomUUID(),body}});}
  catch {throw new Error('未收到桌面端回执；不会自动重发。');}
  if (!response.ok) throw new Error(response.error.message);
  return response.data;
}
export async function prepare(draft:ScopeDraft,lock:{project:string;revision:number;seq:number},price:Rates,current:()=>boolean,local_context_sha:string,task='course_draft',review_units:ReviewUnit[]=[]){
  if(task==='course_review'){const sha=await crypto.subtle.digest('SHA-256',new TextEncoder().encode(JSON.stringify(review_units)));task+=':'+Array.from(new Uint8Array(sha),b=>b.toString(16).padStart(2,'0')).join('');}
  if(draft.demo) throw new Error('演示课件不允许发送。');
  const scope=await buildScope(draft,current,task);
  const confirmed_scope_sha=await scopeSha(scope);
  if(!current()) throw new Error('内容已变化，请重新预览。');
  return local<Quote>('model_prepare_send',{...lock,scope,confirmed_scope_sha,price,local_context_sha,review_units,
    context:[draft.audience,draft.teachingStyle,draft.requirements,draft.glossary],
    selected:draft.pages.filter(p=>p.text!==null||p.image!==null)});
}
export interface Crop{left:number;top:number;width:number;height:number}
export async function cropForPreview(raw:string,c:Crop,mask?:Crop):Promise<string>{
  if(!/^data:image\/png;base64,/.test(raw) || raw.length>20_000_000 ||
    ![c.left,c.top,c.width,c.height].every(Number.isInteger) || c.left<0||c.top<0||c.width<=0||c.height<=0||
    c.left+c.width>100||c.top+c.height>100||c.width*c.height>=10000)throw new Error('请选择有效的局部区域；不发送整页原图。');
  const img=new Image();img.src=raw;await img.decode();
  const sw=img.naturalWidth*c.width/100,sh=img.naturalHeight*c.height/100;
  const scale=Math.min(1,1280/Math.max(sw,sh)), cv=document.createElement('canvas');
  cv.width=Math.max(1,Math.floor(sw*scale));cv.height=Math.max(1,Math.floor(sh*scale));
  const ctx=cv.getContext('2d');if(!ctx)throw new Error('浏览器无法生成裁切预览。');
  ctx.drawImage(img,img.naturalWidth*c.left/100,img.naturalHeight*c.top/100,sw,sh,0,0,cv.width,cv.height);
  if(mask){
    if(![mask.left,mask.top,mask.width,mask.height].every(Number.isInteger)||mask.left<0||mask.top<0||mask.width<=0||mask.height<=0||mask.left+mask.width>100||mask.top+mask.height>100)throw new Error('遮盖区域必须完全位于本次裁切图中。');
    ctx.fillStyle='#161616';
    const l=Math.floor(cv.width*mask.left/100),t=Math.floor(cv.height*mask.top/100);
    ctx.fillRect(l,t,Math.ceil(cv.width*(mask.left+mask.width)/100)-l,Math.ceil(cv.height*(mask.top+mask.height)/100)-t);
  }
  return cv.toDataURL('image/png');
}
