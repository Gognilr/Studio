//! A representative MP4 is a separate, non-deliverable artifact. Its native
//! manifest locks a subset of *the same* saved course, inputs and authorized voice.
use crate::native_checkpoint::{self, Kind};
use crate::{delivery, render_inputs, render_worker, review_delivery, *};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use studio_export::{media_bundle_sha256, MediaPlan};
use studio_media::sample_stream::{Cue, CHUNK, MAX_INLINE};

static NEXT: AtomicU64 = AtomicU64::new(1);
type InlineSample = (Arc<Vec<u8>>, String, Vec<f32>, Vec<Cue>);
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SampleBody {
    #[serde(default)]
    extra_ids: Vec<String>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct SampleResult {
    // Recomputed on every resume (also for legacy checkpoints). Not a grant.
    #[serde(default, skip_deserializing)]
    playback: Option<PlaybackBinding>,
    #[serde(default)]
    extra_ids: Vec<String>,
    job_id: String,
    scene_ids: Vec<String>,
    duration_ms: u64,
}
#[derive(Clone, Serialize)]
struct PlaybackBinding {
    speaker_id: String,
    speaker_rev: u32,
    purpose: &'static str,
}
impl From<(String, u32)> for PlaybackBinding {
    fn from((speaker_id, speaker_rev): (String, u32)) -> Self {
        Self {
            speaker_id,
            speaker_rev,
            purpose: "sample_playback",
        }
    }
}
#[derive(Clone)]
struct Entry {
    cues: Vec<Cue>,
    plan: MediaPlan,
    files: Vec<(String, PathBuf)>,
    sha: String,
    result: SampleResult,
}
#[derive(Default)]
pub(crate) struct Samples {
    entries: Mutex<HashMap<String, Entry>>,
    busy: Mutex<BTreeSet<String>>,
    stream: Mutex<Option<ReadLease>>,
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
        let ordered=select(&draft,&req.body.extra_ids)?; let selected=ordered.iter().cloned().collect::<BTreeSet<_>>();
        let sample_root=render_worker::child(&state_copy.data_dir,"samples")?;
        let parent=render_worker::child(&sample_root,&rev_id)?;
        let job_dir=render_worker::child(&parent,&job_id)?;
        let prepared=handle.block_on(render_inputs::prepare_selected(&state_copy,&resources,(&rev_id,rev,seq),&job_dir,Some(&selected),|_,_|Ok(())))?;
        let ids:Vec<_>=prepared.scenes.iter().map(|s|s.id.clone()).collect();
        if ids!=ordered{return Err("样片语段与所选范围不一致".into());}
        let chapters: BTreeSet<_>=prepared.scenes.iter().map(|s|s.chapter).collect();
        let work=render_worker::child(&parent,&prepared.plan_sha)?;
        let output=studio_media::native_render::render_course(&work,&prepared.ffmpeg,&prepared.ffprobe,&prepared.scenes,|_|Ok(()))?;
        let binding=handle.block_on(render_inputs::validate_sample_source(&state_copy,&rev_id,rev,seq,&prepared.plan_sha,&ids,false))?;
        let plan=MediaPlan{project_id:rev_id,revision:rev,draft_seq:seq,job_id:job_id.clone(),course_plan_sha256:prepared.plan_sha,chapter_ids:chapters.into_iter().collect(),scene_ids:ids.clone()};
        let sha=media_bundle_sha256(&plan,&output.files).map_err(|_|"样片媒体校验失败")?;
        let cues=studio_media::sample_stream::timeline(&output.srt_content,&ids,&output.review_points,output.duration_ms)?;
        let extra_ids=draft.units.iter().filter(|u|req.body.extra_ids.contains(&u.id)).map(|u|u.id.clone()).collect();
        let result=SampleResult{playback:Some(binding.into()),job_id,scene_ids:ids,extra_ids,duration_ms:output.duration_ms};
        let manifest=serde_json::json!({"purpose":"sample_only","plan":&plan,"sample":&result,"media_sha256":&sha});
        studio_store::atomic_write(&job_dir.join("sample-manifest.json"),&serde_json::to_vec_pretty(&manifest).map_err(|_|"样片清单不可用")?).map_err(|_|"无法写入样片清单")?;
        Ok(Entry{plan,files:output.files,sha,result,cues})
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
    entry.path(&id, rev, seq, &job)?;
    entry.checkpoint(&state.data_dir);
    let out = entry.result.clone();
    let mut m = samples.entries.lock().map_err(|_| "样片回执不可用")?;
    // An older sample must never supersede the new selection.
    m.retain(|_, e| e.plan.project_id != id);
    m.insert(job, entry);
    if let Ok(mut l) = samples.stream.lock() {
        *l = None;
    }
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
    let binding = samples.entries.lock().ok().and_then(|m| {
        m.get(job)
            .map(|e| (e.plan.course_plan_sha256.clone(), e.plan.scene_ids.clone()))
    });
    let Some((sha, scene_ids)) = binding else {
        return Ok(delivery::stale());
    };
    if render_inputs::validate_sample_source(&state, id, rev, seq, &sha, &scene_ids, true)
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

#[derive(Serialize, Deserialize)]
struct Saved {
    plan: MediaPlan,
    dir: String,
    sha: String,
    result: SampleResult,
    cues: Vec<Cue>,
}
impl Entry {
    fn checkpoint(&self, root: &Path) {
        if let Some(dir) =
            native_checkpoint::relative_output(root, "samples", &self.plan, &self.files)
        {
            native_checkpoint::save(
                root,
                Kind::Sample,
                &self.plan.project_id,
                &Saved {
                    plan: self.plan.clone(),
                    dir,
                    sha: self.sha.clone(),
                    result: self.result.clone(),
                    cues: self.cues.clone(),
                },
            );
        }
    }
}
pub(crate) async fn resume(
    state: &AppState,
    samples: &Samples,
    id: &str,
    r: u32,
    s: u32,
) -> Option<SampleResult> {
    let existing = samples
        .entries
        .lock()
        .ok()?
        .values()
        .find(|e| e.plan.project_id == id && e.plan.revision == r && e.plan.draft_seq == s)
        .cloned();
    let mut entry = if let Some(e) = existing {
        e
    } else {
        let v: Saved = native_checkpoint::read(&state.data_dir, Kind::Sample, id)?;
        if v.plan.project_id != id
            || v.plan.revision != r
            || v.plan.draft_seq != s
            || v.result.scene_ids != v.plan.scene_ids
            || v.plan.job_id != v.result.job_id
        {
            return None;
        }
        Entry {
            files: native_checkpoint::restored_outputs(
                &state.data_dir,
                "samples",
                &v.plan,
                &v.dir,
            )?,
            plan: v.plan,
            sha: v.sha,
            result: v.result,
            cues: v.cues,
        }
    };
    let binding = render_inputs::validate_sample_source(
        state,
        id,
        r,
        s,
        &entry.plan.course_plan_sha256,
        &entry.plan.scene_ids,
        true,
    )
    .await
    .ok()?;
    entry.path(id, r, s, &entry.plan.job_id).ok()?;
    entry.result.playback = Some(binding.into());
    let result = entry.result.clone();
    let mut m = samples.entries.lock().ok()?;
    m.retain(|_, v| v.plan.project_id != id);
    m.insert(result.job_id.clone(), entry);
    Some(result)
}
struct ReadLease {
    project: String,
    rev: u32,
    seq: u32,
    job: String,
    stamp: String,
    plan_sha: String,
    scene_ids: Vec<String>,
    data: Arc<Vec<u8>>,
    expires: Instant,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ChunkRequest {
    job_id: String,
    offset: u64,
}
#[derive(Serialize)]
pub(crate) struct StreamInfo {
    job_id: String,
    bytes: u64,
    sha256: String,
    duration_ms: u64,
    cues: Vec<Cue>,
    peaks: Vec<f32>,
}
#[derive(Serialize)]
pub(crate) struct StreamChunk {
    job_id: String,
    offset: u64,
    bytes_base64: String,
}
#[tauri::command]
pub(crate) async fn media_sample_stream_info(
    app: tauri::AppHandle,
    state: State<'_, Arc<AppState>>,
    samples: State<'_, Samples>,
    req: IpcRequest<MachineQcBody>,
) -> Result<IpcResponse<StreamInfo>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    let job = &req.body.job_id;
    let Some(e) = samples
        .entries
        .lock()
        .ok()
        .and_then(|m| m.get(job).cloned())
        .filter(|e| e.plan.project_id == id && e.plan.revision == r && e.plan.draft_seq == s)
    else {
        return Ok(delivery::stale());
    };
    if render_inputs::validate_sample_source(
        &state,
        id,
        r,
        s,
        &e.plan.course_plan_sha256,
        &e.plan.scene_ids,
        true,
    )
    .await
    .is_err()
    {
        return Ok(delivery::stale());
    }
    let resources = app.path().resource_dir().map_err(|_| "引擎目录不可用")?;
    let own = id.to_owned();
    let j = job.clone();
    let plan = e.plan.course_plan_sha256.clone();
    let scene_ids = e.plan.scene_ids.clone();
    let duration = e.result.duration_ms;
    let handle = tokio::task::spawn_blocking(move || -> Result<Option<InlineSample>, String> {
        let p = e.path(&own, r, s, &j)?;
        let size = std::fs::metadata(p).map_err(|_| "样片不完整")?.len();
        if size > MAX_INLINE || duration > 14_400_000 {
            return Ok(None);
        }
        let mut rd = std::fs::File::open(p).map_err(|_| "样片不可读")?;
        use std::io::Read;
        let mut data = Vec::with_capacity(size as usize);
        std::io::Read::take(&mut rd, MAX_INLINE + 1)
            .read_to_end(&mut data)
            .map_err(|_| "样片加载失败")?;
        if data.len() as u64 != size || size == 0 {
            return Err("样片已变化".into());
        }
        let (ffmpeg, _) = studio_engine::voice::production_media_tools(&resources)?;
        let peaks = studio_media::sample_stream::peaks(&ffmpeg, p, duration)?;
        e.path(&own, r, s, &j)?;
        let sha = studio_domain::sha256_hex(&data);
        Ok(Some((Arc::new(data), sha, peaks, e.cues)))
    })
    .await
    .map_err(|_| "样片读取已中断")?;
    let (data, sha, peaks, cues) = match handle {
        Ok(Some(v)) => v,
        Ok(None) => {
            return Ok(IpcResponse::failure(
                "SAMPLE_EXTERNAL_ONLY",
                "此样片较大，请使用系统播放器。",
                true,
                None,
            ))
        }
        Err(_) => {
            return Ok(IpcResponse::failure(
                "SAMPLE_UNAVAILABLE",
                "无法验证或解码当前样片。",
                true,
                None,
            ))
        }
    };
    if render_inputs::validate_sample_source(&state, id, r, s, &plan, &scene_ids, true)
        .await
        .is_err()
    {
        return Ok(delivery::stale());
    }
    let stamp = render_inputs::playback_stamp(&state, id, r, s).await?;
    let size = data.len() as u64;
    let current = samples
        .entries
        .lock()
        .ok()
        .is_some_and(|m| m.contains_key(job));
    if !current {
        return Ok(delivery::stale());
    }
    *samples.stream.lock().map_err(|_| "样片读取已中断")? = Some(ReadLease {
        project: id.into(),
        rev: r,
        seq: s,
        job: job.clone(),
        stamp,
        plan_sha: plan,
        scene_ids,
        data,
        expires: Instant::now() + std::time::Duration::from_secs(60),
    });
    Ok(IpcResponse::success(
        StreamInfo {
            job_id: job.clone(),
            bytes: size,
            sha256: sha,
            duration_ms: duration,
            cues,
            peaks,
        },
        Some(r),
        Some(s),
    ))
}
#[tauri::command]
pub(crate) async fn media_sample_read_chunk(
    state: State<'_, Arc<AppState>>,
    samples: State<'_, Samples>,
    req: IpcRequest<ChunkRequest>,
) -> Result<IpcResponse<StreamChunk>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    let job = &req.body.job_id;
    let stamp = match render_inputs::playback_stamp(&state, id, r, s).await {
        Ok(v) => v,
        Err(_) => return Ok(delivery::stale()),
    };
    let (data, plan, scene_ids) = {
        let mut v = samples.stream.lock().map_err(|_| "播放授权已失效")?;
        if v.as_ref().is_some_and(|x| x.expires <= Instant::now()) {
            v.take();
        }
        let Some(l) = v.as_mut().filter(|l| {
            l.project == id && l.rev == r && l.seq == s && l.job == *job && l.stamp == stamp
        }) else {
            return Ok(delivery::stale());
        };
        l.expires = Instant::now() + std::time::Duration::from_secs(60);
        (l.data.clone(), l.plan_sha.clone(), l.scene_ids.clone())
    };
    let Ok(offset) = usize::try_from(req.body.offset) else {
        return Ok(delivery::stale());
    };
    if offset >= data.len() || offset % CHUNK != 0 {
        return Ok(delivery::stale());
    }
    let end = (offset + CHUNK).min(data.len());
    if end == data.len() {
        if render_inputs::validate_sample_source(&state, id, r, s, &plan, &scene_ids, true)
            .await
            .is_err()
        {
            return Ok(delivery::stale());
        }
        if let Ok(mut l) = samples.stream.lock() {
            if l.as_ref()
                .is_some_and(|v| v.job == *job && Arc::ptr_eq(&v.data, &data))
            {
                l.take();
            }
        }
    }
    Ok(IpcResponse::success(
        StreamChunk {
            job_id: job.clone(),
            offset: req.body.offset,
            bytes_base64: encode_base64_std(&data[offset..end]),
        },
        Some(r),
        Some(s),
    ))
}
