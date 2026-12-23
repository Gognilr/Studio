//! A representative MP4 is a separate, non-deliverable artifact. Its native
//! manifest locks a subset of *the same* saved course, inputs and authorized voice.
use crate::{delivery, project, render_inputs, render_worker, review_delivery, *};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use studio_export::{media_bundle_sha256, MediaPlan};

static NEXT: AtomicU64 = AtomicU64::new(1);
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampleBody {
    #[serde(default)]
    extra_ids: Vec<String>,
}
#[derive(Clone, Serialize)]
pub struct SampleResult {
    job_id: String,
    scene_ids: Vec<String>,
    duration_ms: u64,
}
struct Entry {
    plan: MediaPlan,
    files: Vec<(String, PathBuf)>,
    sha: String,
    result: SampleResult,
}
#[derive(Default)]
pub(crate) struct Samples {
    entries: Mutex<HashMap<String, Entry>>,
    busy: Mutex<BTreeSet<String>>,
}
struct Busy<'a>(&'a Samples, String);
impl Drop for Busy<'_> {
    fn drop(&mut self) {
        if let Ok(mut s) = self.0.busy.lock() {
            s.remove(&self.1);
        }
    }
}
fn select(draft: &DraftCourse, extra: &[String]) -> Result<Vec<String>, String> {
    if extra.len() > draft.units.len()
        || extra.iter().collect::<BTreeSet<_>>().len() != extra.len()
        || extra
            .iter()
            .any(|x| !draft.units.iter().any(|u| &u.id == x))
    {
        return Err("自选语段不属于当前版本或重复".into());
    }
    let wanted = select_representative_units(draft, extra)
        .selected_unit_ids
        .into_iter()
        .collect::<BTreeSet<_>>();
    Ok(draft
        .units
        .iter()
        .filter(|u| wanted.contains(&u.id))
        .map(|u| u.id.clone())
        .collect())
}
impl Entry {
    fn path(&self, project: &str, rev: u32, seq: u32, job: &str) -> Result<&Path, String> {
        let p = &self.plan;
        if p.project_id != project
            || p.revision != rev
            || p.draft_seq != seq
            || p.job_id != job
            || media_bundle_sha256(p, &self.files).map_err(|_| "样片文件缺失或发生变化")?
                != self.sha
        {
            return Err("样片已变化，请重新制作".into());
        }
        self.files
            .iter()
            .find(|x| x.0 == "course.mp4")
            .map(|x| x.1.as_path())
            .ok_or("样片视频缺失".into())
    }
}
#[tauri::command]
pub(crate) async fn media_make_sample(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    samples: State<'_, Samples>,
    req: IpcRequest<SampleBody>,
) -> Result<IpcResponse<SampleResult>, String> {
    let Some((id, rev, seq)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    if state.store.is_read_only() {
        return Ok(IpcResponse::failure(
            "READ_ONLY",
            "资料库是只读的。",
            false,
            None,
        ));
    }
    if !samples
        .busy
        .lock()
        .map_err(|_| "样片任务不可用")?
        .insert(id.into())
    {
        return Ok(IpcResponse::failure(
            "SAMPLE_BUSY",
            "该项目的样片仍在制作。",
            true,
            None,
        ));
    }
    let _busy = Busy(samples.inner(), id.into());
    let resources = app
        .path()
        .resource_dir()
        .map_err(|_| "找不到应用资源目录")?;
    let job = format!(
        "sample-{}-{}",
        chrono::Utc::now().timestamp_micros(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let id = id.to_string();
    let rev_id = id.clone();
    let job_id = job.clone();
    let state_copy = state.inner().clone();
    let handle = tokio::runtime::Handle::current();
    let made=tokio::task::spawn_blocking(move||->Result<Entry,String>{
        let (draft,current)=handle.block_on(state_copy.store.load_verified_draft(&rev_id,rev)).map_err(|_|"请先保存当前讲稿")?;
        if current!=seq{return Err("讲稿版本已变化".into());}
        let selected=select(&draft,&req.body.extra_ids)?.into_iter().collect::<BTreeSet<_>>();
        let sample_root=render_worker::child(&state_copy.data_dir,"samples")?;
        let parent=render_worker::child(&sample_root,&rev_id)?;
        let job_dir=render_worker::child(&parent,&job_id)?;
        let prepared=handle.block_on(render_inputs::prepare_selected(&state_copy,&resources,&rev_id,rev,seq,&job_dir,Some(&selected),|_|Ok(())))?;
        let ids:Vec<_>=prepared.scenes.iter().map(|s|s.id.clone()).collect();
        if ids.len()!=selected.len() || !ids.iter().all(|s|selected.contains(s)){return Err("样片语段与所选范围不一致".into());}
        let chapters: BTreeSet<_>=prepared.scenes.iter().map(|s|s.chapter).collect();
        let work=render_worker::child(&parent,&prepared.plan_sha)?;
        let output=studio_media::native_render::render_course(&work,&prepared.ffmpeg,&prepared.ffprobe,&prepared.scenes,|_|Ok(()))?;
        handle.block_on(render_inputs::validate_source(&state_copy,&rev_id,rev,seq,&prepared.plan_sha))?;
        let plan=MediaPlan{project_id:rev_id,revision:rev,draft_seq:seq,job_id:job_id.clone(),course_plan_sha256:prepared.plan_sha,chapter_ids:chapters.into_iter().collect(),scene_ids:ids.clone()};
        let sha=media_bundle_sha256(&plan,&output.files).map_err(|_|"样片媒体校验失败")?;
        let result=SampleResult{job_id,scene_ids:ids,duration_ms:output.duration_ms};
        let manifest=serde_json::json!({"purpose":"sample_only","plan":&plan,"sample":&result,"media_sha256":&sha});
        studio_store::atomic_write(&job_dir.join("sample-manifest.json"),&serde_json::to_vec_pretty(&manifest).map_err(|_|"样片清单不可用")?).map_err(|_|"无法写入样片清单")?;
        Ok(Entry{plan,files:output.files,sha,result})
    }).await.map_err(|_|"样片任务意外中断")?;
    let entry = match made {
        Ok(v) => v,
        Err(e) => {
            return Ok(IpcResponse::failure(
                "SAMPLE_FAILED",
                render_worker::safe_reason(&e),
                true,
                None,
            ))
        }
    };
    let path = entry.path(&id, rev, seq, &job)?;
    if let Err(e) = review_delivery::show_movie(path) {
        return Ok(IpcResponse::failure("PLAYER_UNAVAILABLE", e, true, None));
    }
    let out = entry.result.clone();
    let mut m = samples.entries.lock().map_err(|_| "样片回执不可用")?;
    // An older sample must never supersede the new selection.
    m.retain(|_, e| e.plan.project_id != id);
    m.insert(job, entry);
    Ok(IpcResponse::success(out, Some(rev), Some(seq)))
}
#[tauri::command]
pub(crate) async fn media_open_sample(
    state: State<'_, Arc<AppState>>,
    samples: State<'_, Samples>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<bool>, String> {
    let Some((id, rev, seq)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    let job = &req.body.job_id;
    let sha = samples
        .entries
        .lock()
        .ok()
        .and_then(|m| m.get(job).map(|e| e.plan.course_plan_sha256.clone()));
    let Some(sha) = sha else {
        return Ok(delivery::stale());
    };
    if render_inputs::validate_source(&state, id, rev, seq, &sha)
        .await
        .is_err()
    {
        return Ok(delivery::stale());
    }
    let guard = samples.entries.lock().map_err(|_| "样片回执不可用")?;
    let Some(e) = guard.get(job) else {
        return Ok(delivery::stale());
    };
    match e
        .path(id, rev, seq, job)
        .and_then(review_delivery::show_movie)
    {
        Ok(()) => Ok(IpcResponse::success(true, Some(rev), Some(seq))),
        Err(e) => Ok(IpcResponse::failure("SAMPLE_UNAVAILABLE", e, true, None)),
    }
}
