import type {ExportDeliverResult,MediaReviewInfo,ProductionLock,ProjectDeliveryHistoryEntry} from './ipc/client';

const sha=(s:unknown)=>typeof s==='string' && /^[a-f0-9]{64}$/.test(s);
type Entry=ExportDeliverResult['index']['files'][number];
const valid=(f:Entry)=>!!f && typeof f.relative_path==='string' && Number.isSafeInteger(f.bytes) && f.bytes>0 && sha(f.sha256);
function dir(path:string){
  if(typeof path!=='string')return '';
  // Both strings originate in the Windows native picker. Do not expand relative paths or
  // fold distinct names in a case-sensitive directory.
  const p=path.replaceAll('/','\\').replace(/^\\\\\?\\UNC\\/i,'\\\\').replace(/^\\\\\?\\/,'');
  if(!/^(?:[A-Za-z]:\\|\\\\[^\\]+\\[^\\]+\\)/.test(p) || p.split('\\').some(x=>x==='.'||x==='..'))return '';
  return p;
}
export function signedInventory(r:MediaReviewInfo|null):boolean{
  const fs=r?.source_files;
  if(!r?.reviewed||typeof r.reviewer!=='string'||!r.reviewer.trim()||!sha(r.media_bundle_sha256)||!Array.isArray(fs))return false;
  const n=new Set<string>();
  for(const f of fs){if(!valid(f)||!(/^(course|chapter-[1-9]\d*)\.(mp4|srt)$/.test(f.relative_path))||n.has(f.relative_path))return false;n.add(f.relative_path);}
  return n.has('course.mp4')&&n.has('course.srt')&&[...n].every(k=>n.has(k.replace(/\.(mp4|srt)$/,k.endsWith('.mp4')?'.srt':'.mp4')));
}
export function matchesPublication(d:ExportDeliverResult,r:MediaReviewInfo,target:string,name:string){
  const i=d?.index, actual=dir(target), leaf=actual.split('\\').pop()||'';
  const source=r.source_files;
  if(d?.files_verified!==true||!signedInventory(r)||!actual||dir(d?.target_dir)!==actual||i?.bundle_name!==leaf||
    !(leaf===name || (leaf.startsWith(name+'_v') && /^(?:[2-9]|[1-9]\d+)$/.test(leaf.slice(name.length+2))))||
    !r.reviewed||!r.reviewer||i.reviewer!==r.reviewer||d.job_id!==r.job_id||d.qc_receipt_id!==r.qc_receipt_id||
    !sha(r.media_bundle_sha256)||i.media_bundle_sha256!==r.media_bundle_sha256||
    typeof d.history_recorded!=='boolean'||typeof i.exported_at!=='string'||!/^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})$/.test(i.exported_at)||!Number.isFinite(Date.parse(i.exported_at))||
    !Array.isArray(source)||!Array.isArray(i.files)||source.length+1!==i.files.length)return false;
  const copies=new Map<string,Entry>();
  for(const f of i.files){if(!valid(f)||copies.has(f.relative_path))return false;copies.set(f.relative_path,f);}
  const names=new Set<string>();
  for(const f of source){
    if(!valid(f)||!(/^(course|chapter-\d+)\.(mp4|srt)$/.test(f.relative_path))||names.has(f.relative_path))return false;
    names.add(f.relative_path);const c=copies.get(f.relative_path);if(!c||c.bytes!==f.bytes||c.sha256!==f.sha256)return false;
  }
  return names.has('course.mp4')&&names.has('course.srt')&&copies.has('review.json');
}
export function registered(d:ExportDeliverResult,lock:ProductionLock,rows:ProjectDeliveryHistoryEntry[]){
  const i=d.index, files=i.files.map(f=>f.relative_path).sort();
  return Array.isArray(rows)&&rows.some(row=>row?.media_bundle_sha256===i.media_bundle_sha256&&row.delivered_at===i.exported_at&&row.version===lock.base_revision&&row.seq===lock.draft_seq&&row.delivery_name===i.bundle_name&&Array.isArray(row.files)&&JSON.stringify([...row.files].sort())===JSON.stringify(files));
}
