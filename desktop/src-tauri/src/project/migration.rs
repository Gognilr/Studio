//! Rebind a missing immutable PPTX without recreating a lesson, and fork a verified
//! revision without carrying a human approval or touching the old export folder.
use super::*;
use crate::{AppState,delivery, decode_base64_std,render_office};
use std::{sync::{Arc,atomic::{AtomicU64,Ordering}}};
use tauri::State;
#[derive(Deserialize)]#[serde(deny_unknown_fields)]pub(crate) struct Rebind{file_name:String,bytes_base64:String,expected_source_sha256:String}
#[derive(Deserialize)]#[serde(deny_unknown_fields)]pub(crate) struct ForkBody{}
static COUNTER:AtomicU64=AtomicU64::new(1);
fn clean_workspace(w:Option<Workspace>,draft:&DraftCourse)->Workspace{
 let mut w=w.unwrap_or(Workspace{speaker_id:None,speaker_rev:None,source_slug:None,slide_images:BTreeMap::new(),last_unit:draft.units.first().map(|u|u.id.clone()),last_step:"script".into(),teaching_style:"practical".into(),reviewed_ids:vec![],annotations:vec![]});
 w.reviewed_ids.clear();w.speaker_id=None;w.speaker_rev=None;w.last_step="script".into();w
}
fn err<T>(msg:&str)->IpcResponse<T>{IpcResponse::failure("PROJECT_RECOVERY_REFUSED",msg,false,None)}
fn scoped<T>(id:&str,r:u32,s:u32,body:T)->IpcRequest<T>{IpcRequest{v:IPC_PROTOCOL_VERSION,request_id:"native-recovery".into(),project_id:Some(id.into()),base_revision:Some(r),draft_seq:Some(s),body}}
async fn finish(store:&StudioStore,id:&str,r:u32,s:u32,w:Workspace)->IpcResponse<Opened>{
 match save_workspace(store,scoped(id,r,s,w)).await {
 IpcResponse::Ok{..}=>match open(store,scoped(id,r,s,OpenBody{})).await{
  ok@IpcResponse::Ok{revision:Some(rev),draft_seq:Some(seq),..}if rev==r&&seq==s=>ok,
  _=>err("打开期间版本再度变化。请重新从项目库打开。")},
 IpcResponse::Err{error,..}=>IpcResponse::Err{ok:false,error}}
}
#[tauri::command]pub(crate) async fn project_fork_revision(state:State<'_,Arc<AppState>>,req:IpcRequest<ForkBody>)->Result<IpcResponse<Opened>,String>{Ok(fork(&state.store,req).await)}
pub(super) async fn fork(store:&StudioStore,req:IpcRequest<ForkBody>)->IpcResponse<Opened>{
 let Some((id,r,s))=delivery::scope(&req) else{return delivery::stale()};
 let (draft,seq)=match store.load_verified_draft(id,r).await{Ok(v)=>v,Err(e)=>return error(e)};
 if seq!=s{return delivery::stale()}
 let w=clean_workspace(load_workspace(store,id,r,s,&draft),&draft);
 let new_rev=match store.fork_current_revision(id,r,s).await{Ok(v)=>v,Err(e)=>return error(e)};
 finish(store,id,new_rev,1,w).await
}
#[tauri::command]pub(crate) async fn project_rebind_source(state:State<'_,Arc<AppState>>,req:IpcRequest<Rebind>)->Result<IpcResponse<Opened>,String>{Ok(rebind(&state.store,req,render_office).await)}
pub(super) async fn rebind(store:&StudioStore,req:IpcRequest<Rebind>,office:impl FnOnce(&Path,&ParsedDeckResult)+Send+'static)->IpcResponse<Opened>{
 let Some((id,r,s))=delivery::scope(&req) else{return delivery::stale()};let id=id.to_owned();let b=req.body;
 if (b.bytes_base64.len()as u64)>((200*MIB).div_ceil(3)*4)||b.file_name.contains(['\\','/'])||!b.file_name.to_ascii_lowercase().ends_with(".pptx"){return err("只接受手动选取、最多 200 MiB 的原始 .pptx 课件。")}
 if store.is_editable_revision(&id,r).await.ok()!=Some(true){return err("当前版本不可编辑或已切换。")}
 let (draft,seq)=match store.load_verified_draft(&id,r).await{Ok(v)=>v,Err(e)=>return error(e)};
 if s!=seq||draft.source_sha256!=b.expected_source_sha256 || !images::valid_hash(&draft.source_sha256){return delivery::stale()}
 let old=load_workspace(store,&id,r,s,&draft);
 if old.as_ref().and_then(|w|restore_deck(store.data_root(),w,&draft)).is_some(){return err("当前版本原件有效，不需要重绑。")}
 let root=store.data_root().to_owned(); let expected=draft.source_sha256.clone();let pages=draft.page_count;
 let staged=tokio::task::spawn_blocking(move||->Result<String,String>{
   let bytes=decode_base64_std(&b.bytes_base64)?;if sha256_hex(&bytes)!=expected{return Err("课件与原稿的内容指纹不同；未改动讲稿或原件。".into())}
   let slug=format!("rebind-{}-{}",chrono::Utc::now().timestamp_micros(),COUNTER.fetch_add(1,Ordering::Relaxed));
   let dir=images::allocate_deck(&root,&slug)?;let owned=dir.canonicalize().map_err(|_|"创建本机快照失败")?;
   let result=(||{
      let parsed=studio_engine::parse_pptx_bytes(&b.file_name,&bytes,&dir).map_err(|_|"无法读入该原始课件")?;
      if parsed.page_count!=pages||parsed.snapshot.sha256!=expected{return Err("原课件页数或指纹与讲稿不符".into())}
      index_deck(&root,&slug,&parsed)?;office(&dir,&parsed);images::record_native_images(&dir,&parsed)?;
      checked_deck(&owned,&expected).ok_or("新的课程快照未通过读取复验")?;Ok(slug)
   })();
   // Remove only the private, newly allocated failed stage; never the selected source.
   if result.is_err() && dir.canonicalize().ok().as_ref()==Some(&owned){let _=std::fs::remove_dir_all(&owned);}
   result
 }).await;
 let slug=match staged{Ok(Ok(v))=>v,Ok(Err(e))=>return err(&e),Err(_)=>return err("本地课件解析中断，原稿未被替换")};
 let mut w=clean_workspace(old,&draft);w.source_slug=Some(slug);w.slide_images.clear();
 // Change the sequence before publishing the new workspace. A crash between
 // these writes is a recoverable unreviewed draft, never previous approval.
 let seq=match store.save_draft(&id,r,s,&draft).await{Ok(v)=>v,Err(e)=>return error(e)};
 finish(store,&id,r,seq,w).await
}

#[tauri::command]
pub(crate) async fn project_delivery_history(state:State<'_,Arc<AppState>>,req:IpcRequest<ForkBody>)->Result<IpcResponse<Vec<studio_store::delivery_history::DeliveryRecord>>,String>{
 let Some((id,r,s))=delivery::scope(&req) else{return Ok(delivery::stale())};
 Ok(match state.store.project_delivery_records(id,r,s).await{Ok(v)=>IpcResponse::success(v,Some(r),Some(s)),Err(e)=>err(&e)})
}
