//! Authenticated, user-bound recovery hints. They never carry a speaker recording,
//! a synthesis grant, a human attestation or an absolute path accepted from IPC.
use super::*;
use serde::de::DeserializeOwned;
use std::path::Path;
use studio_export::MediaPlan;
const MAX: u64 = 16 * 1024 * 1024;
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Sample,
    Production,
    PlaybackGrant,
}
impl Kind {
    fn domain(self) -> &'static [u8] {
        match self {
            Self::Sample => b"studio/v1/sample-checkpoint",
            Self::Production => b"studio/v1/production-checkpoint",
            Self::PlaybackGrant => b"studio/v1/playback-only-grant",
        }
    }
}
fn file(root: &Path, kind: Kind, id: &str, make: bool) -> Option<PathBuf> {
    if !project::valid_id(id) {
        return None;
    }
    let parent = if make {
        render_worker::child(root, "native-checkpoints").ok()?
    } else {
        root.canonicalize().ok()?.join("native-checkpoints")
    };
    if !parent.is_dir() || parent.canonicalize().ok()? != parent {
        return None;
    }
    let mut key = kind.domain().to_vec();
    key.extend_from_slice(id.as_bytes());
    Some(parent.join(format!("{}.dpapi", studio_domain::sha256_hex(&key))))
}
pub(crate) fn read<T: DeserializeOwned>(root: &Path, kind: Kind, id: &str) -> Option<T> {
    let p = file(root, kind, id, false)?;
    if p.canonicalize().ok()? != p {
        return None;
    }
    let m = std::fs::symlink_metadata(&p).ok()?;
    if !m.is_file() || m.is_symlink() || m.len() > MAX {
        return None;
    }
    let value = studio_media::protected_cache::open(kind.domain(), &std::fs::read(p).ok()?)?;
    let (version, owner, data): (u16, String, T) = serde_json::from_slice(&value).ok()?;
    (version == 1 && owner == id).then_some(data)
}
pub(crate) fn save<T: Serialize>(root: &Path, kind: Kind, id: &str, data: &T) -> bool {
    let Some(payload) = serde_json::to_vec(&(1u16, id, data))
        .ok()
        .filter(|x| x.len() < MAX as usize - 2048)
    else {
        return false;
    };
    let Some(bytes) = studio_media::protected_cache::seal(kind.domain(), &payload) else {
        return false;
    };
    let Some(p) = file(root, kind, id, true) else {
        return false;
    };
    if p.exists() && p.canonicalize().ok().as_ref() != Some(&p) {
        return false;
    }
    studio_store::atomic_write(&p, &bytes).is_ok()
}
pub(crate) fn clear(root: &Path, kind: Kind, id: &str) -> Result<(), String> {
    let Some(p) = file(root, kind, id, false) else {
        return Ok(());
    };
    match std::fs::remove_file(p) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("无法清除旧的本机回放权限记录".into()),
    }
}
#[derive(Serialize, Deserialize)]
pub(crate) struct PlaybackGrant {
    speaker_id: String,
    pub(crate) revision: u32,
    source_sha: String,
    // Old DPAPI records were deliberately playback-only.
    #[serde(default = "legacy_playback")]
    keep_playback: bool,
    #[serde(default)]
    expires_unix: Option<u64>,
    #[serde(default)]
    pub(crate) revoked: bool,
}
fn legacy_playback() -> bool {
    true
}
pub(crate) fn voice_fingerprint(p: &VerifiedSpeakerProfile) -> String {
    // Reimporting the same recording with corrected reference text changes how it
    // is synthesized even if the process-local id/revision is reused after a restart.
    studio_domain::sha256_hex(
        &serde_json::to_vec(&(
            "voice-input/v2",
            &p.grant_id,
            &p.id,
            p.speaker_rev,
            &p.reference_audio_sha256,
            &p.reference_text,
        ))
        .expect("string tuple writes to memory"),
    )
}
pub(crate) fn remember_speaker(s: &AppState, p: &VerifiedSpeakerProfile) -> bool {
    !s.store.is_read_only()
        && !p.revoked
        && save(
            &s.data_dir,
            Kind::PlaybackGrant,
            &p.id,
            &PlaybackGrant {
                speaker_id: p.id.clone(),
                revision: p.speaker_rev,
                source_sha: voice_fingerprint(p),
                keep_playback: p.grant.keep_playback,
                expires_unix: p.grant.expires_unix,
                revoked: false,
            },
        )
}
pub(crate) fn retire_speaker(s: &AppState, id: &str, revision: u32) -> bool {
    !s.store.is_read_only()
        && save(
            &s.data_dir,
            Kind::PlaybackGrant,
            id,
            &PlaybackGrant {
                speaker_id: id.into(),
                revision,
                source_sha: String::new(),
                keep_playback: false,
                revoked: true,
                expires_unix: None,
            },
        )
}
pub(crate) fn remembered_voice(s: &AppState, id: &str, rev: u32) -> Option<String> {
    let v: PlaybackGrant = read(&s.data_dir, Kind::PlaybackGrant, id)?;
    (v.speaker_id == id
        && !v.revoked
        && v.keep_playback
        && v.expires_unix
            .is_none_or(|end| studio_engine::speaker::unix_now() < end)
        && v.revision == rev
        && v.source_sha.len() == 64
        && v.source_sha.bytes().all(|c| c.is_ascii_hexdigit()))
    .then_some(v.source_sha)
}
// Process-local explicit authorization epoch. An application restart never
// restores synthesis or review permission from a playback-only DPAPI record.
pub(crate) fn review_epoch(s: &AppState, p: &VerifiedSpeakerProfile) -> Result<String, String> {
    if s.store.is_read_only() || p.revoked {
        return Err("当前声音授权不可用于疑音复核".into());
    }
    static SESSION: std::sync::OnceLock<uuid::Uuid> = std::sync::OnceLock::new();
    Ok(studio_domain::sha256_hex(
        &serde_json::to_vec(&(
            SESSION.get_or_init(uuid::Uuid::new_v4).as_bytes(),
            &s.data_dir,
            p,
        ))
        .map_err(|_| "声音授权无效")?,
    ))
}
/// Only under the known native job namespace and expected producer naming.
pub(crate) fn relative_output(
    root: &Path,
    namespace: &str,
    p: &MediaPlan,
    files: &[(String, PathBuf)],
) -> Option<String> {
    if !matches!(namespace, "samples" | "productions") || !project::valid_id(&p.project_id) {
        return None;
    }
    let base = root
        .canonicalize()
        .ok()?
        .join(namespace)
        .join(&p.project_id)
        .join(if namespace == "productions" {
            format!("render-v{:04}", p.revision)
        } else {
            p.course_plan_sha256.clone()
        });
    let out = files.first()?.1.parent()?;
    let rel = out.strip_prefix(&base).ok()?;
    let mut c = rel.components();
    c.next()?;
    if c.next().is_some() {
        return None;
    }
    let id = rel.to_str()?;
    if !id.starts_with("render-")
        || !project::valid_id(id)
        || files.iter().any(|(name, path)| out.join(name) != *path)
    {
        return None;
    }
    Some(id.into())
}
pub(crate) fn restored_outputs(
    root: &Path,
    namespace: &str,
    p: &MediaPlan,
    dirname: &str,
) -> Option<Vec<(String, PathBuf)>> {
    if !matches!(namespace, "samples" | "productions")
        || !project::valid_id(&p.project_id)
        || !dirname.starts_with("render-")
        || !project::valid_id(dirname)
        || p.course_plan_sha256.len() != 64
        || !p.course_plan_sha256.bytes().all(|c| c.is_ascii_hexdigit())
        || p.chapter_ids.is_empty()
        || p.chapter_ids.len() > 4096
        || p.scene_ids.is_empty()
        || p.scene_ids.len() > 32768
    {
        return None;
    }
    let dir = root
        .canonicalize()
        .ok()?
        .join(namespace)
        .join(&p.project_id)
        .join(if namespace == "productions" {
            format!("render-v{:04}", p.revision)
        } else {
            p.course_plan_sha256.clone()
        })
        .join(dirname);
    if dir.canonicalize().ok()? != dir {
        return None;
    }
    let mut out = vec![];
    for chapter in &p.chapter_ids {
        for ext in ["mp4", "srt"] {
            let n = format!("chapter-{chapter}.{ext}");
            out.push((n.clone(), dir.join(n)));
        }
    }
    for n in ["course.mp4", "course.srt"] {
        out.push((n.to_owned(), dir.join(n)));
    }
    Some(out)
}

#[derive(Serialize, Deserialize)]
struct SavedRender {
    plan: MediaPlan,
    dir: String,
    probes: QcCheckInput,
    machine: studio_export::MachineReview,
    frames: std::collections::BTreeMap<String, Vec<studio_media::native_render::ReviewPoint>>,
}
pub(crate) fn persist_render(root: &Path, r: &delivery::Render) -> bool {
    if let Some(dir) = relative_output(root, "productions", &r.plan, &r.files) {
        save(
            root,
            Kind::Production,
            &r.plan.project_id,
            &SavedRender {
                plan: r.plan.clone(),
                dir,
                probes: r.probes.clone(),
                machine: r.machine.clone(),
                frames: r.frames.clone(),
            },
        )
    } else {
        false
    }
}

async fn restore_render(
    state: &AppState,
    receipts: &delivery::NativeReceipts,
    id: &str,
    r: u32,
    s: u32,
) -> Option<JobSnapshot> {
    let prior = receipts
        .0
        .lock()
        .ok()?
        .values()
        .filter(|e| e.plan.project_id == id && e.plan.revision == r && e.plan.draft_seq == s)
        .map(|e| (e.plan.job_id.clone(), e.plan.course_plan_sha256.clone()))
        .max();
    let (job, plan, rehydrate) = if let Some((j, p)) = prior {
        (j, p, None)
    } else {
        let v: SavedRender = read(&state.data_dir, Kind::Production, id)?;
        if v.plan.project_id != id || v.plan.revision != r || v.plan.draft_seq != s {
            return None;
        }
        let files = restored_outputs(&state.data_dir, "productions", &v.plan, &v.dir)?;
        (
            v.plan.job_id.clone(),
            v.plan.course_plan_sha256.clone(),
            Some(delivery::Render {
                plan: v.plan,
                files,
                probes: v.probes,
                machine: v.machine,
                frames: v.frames,
                opened: false,
                primary: None,
            }),
        )
    };
    let snap = state
        .jobs
        .current_production_job(&job, id, r, s)
        .await
        .ok()?;
    if snap.state != "succeeded" || snap.error_code.is_some() {
        return None;
    }
    render_inputs::validate_playback_source(state, id, r, s, &plan)
        .await
        .ok()?;
    let mut map = receipts.0.lock().ok()?;
    if let Some(render) = rehydrate {
        // Validate before inserting something reopened from disk; it does not
        // contain either human field. Verify exactly once for potentially large courses.
        render.check(id, r, s, &job)?;
        map.insert(job, render);
        return Some(snap);
    }
    let current = map.get_mut(&job)?;
    current.check(id, r, s, &job)?;
    // Reopening is a new human review session, never carry open/approval into it.
    current.primary = None;
    current.opened = false;
    Some(snap)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ResumeBody {}
#[derive(Serialize)]
pub(crate) struct ResumeState {
    sample: Option<sample_preview::SampleResult>,
    production: Option<JobSnapshot>,
}
#[tauri::command]
pub(crate) async fn project_resume_media(
    state: State<'_, Arc<AppState>>,
    samples: State<'_, sample_preview::Samples>,
    worker: State<'_, render_worker::WorkerState>,
    receipts: State<'_, delivery::NativeReceipts>,
    req: IpcRequest<ResumeBody>,
) -> Result<IpcResponse<ResumeState>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    if state.store.is_read_only()
        || project::render_snapshot(&state.store, id, r, s)
            .await
            .is_err()
    {
        return Ok(delivery::stale());
    }
    let mut production = None;
    if let Some(j) = worker.current_job(id, r, s) {
        production = state
            .jobs
            .current_production_job(&j, id, r, s)
            .await
            .ok()
            .filter(|v| matches!(v.state.as_str(), "queued" | "running" | "paused"));
    }
    if production.is_none() {
        production = restore_render(&state, &receipts, id, r, s).await;
    }
    if production.is_none() {
        production = state.jobs.latest_failed_production(id, r, s).await;
    }
    let sample = sample_preview::resume(&state, &samples, id, r, s).await;
    Ok(IpcResponse::success(
        ResumeState { sample, production },
        Some(r),
        Some(s),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn plan() -> MediaPlan {
        MediaPlan {
            project_id: "syn".into(),
            revision: 7,
            draft_seq: 2,
            job_id: "job-1".into(),
            course_plan_sha256: "1".repeat(64),
            chapter_ids: vec![1, 3],
            scene_ids: vec!["a1".into(), "a3".into()],
        }
    }
    #[test]
    fn recovery_paths_never_accept_ui_directories_or_other_namespaces() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let p = plan();
        let d = root.join("productions/syn/render-v0007/render-1");
        std::fs::create_dir_all(&d).unwrap();
        let out = restored_outputs(&root, "productions", &p, "render-1").unwrap();
        assert_eq!(out.len(), 6);
        assert_eq!(out[0].1, d.join("chapter-1.mp4"));
        assert!(restored_outputs(&root, "samples", &p, "render-1").is_none());
        assert!(restored_outputs(&root, "productions", &p, "render-../evil").is_none());
        assert_eq!(
            relative_output(&root, "productions", &p, &out).as_deref(),
            Some("render-1")
        );
        assert!(relative_output(&root, "samples", &p, &out).is_none());
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn s05_os_sealed_playback_expiry_withdrawal_and_write_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("owned");
        let store = StudioStore::open(&root).await.unwrap().store;
        let state = AppState {
            jobs: JobManager::new(store.clone()),
            store,
            tokens: FileRefRegistry::new(),
            speakers: Mutex::new(SpeakerRegistry::default()),
            credentials: Mutex::new(CredentialVault::default()),
            data_dir: root.clone(),
            app_root: root.clone(),
        };
        let mut p = VerifiedSpeakerProfile {
            id: "s05-test".into(),
            display_name: "TEST_ONLY".into(),
            speaker_rev: 4,
            operator_attested_by: "TEST_ONLY".into(),
            reference_text: "虚构参考句".into(),
            reference_audio_sha256: "a".repeat(64),
            reference_duration_ms: 4000,
            revoked: false,
            grant_id: "a".into(),
            grant: studio_engine::speaker::VoiceGrant {
                scope: studio_engine::speaker::LocalUse::Delivery,
                keep_playback: false,
                expires_unix: None,
            },
        };
        assert!(remember_speaker(&state, &p));
        assert!(remembered_voice(&state, &p.id, 4).is_none());
        p.grant.keep_playback = true;
        assert!(remember_speaker(&state, &p));
        let fp = voice_fingerprint(&p);
        assert_eq!(remembered_voice(&state, &p.id, 4), Some(fp));
        assert!(remembered_voice(&state, &p.id, 3).is_none());
        assert!(state
            .speakers
            .lock()
            .unwrap()
            .verify_use(&p.id, 4, studio_engine::speaker::LocalUse::Delivery)
            .is_err());
        let protected = file(&root, Kind::PlaybackGrant, &p.id, false).unwrap();
        let bytes = std::fs::read(&protected).unwrap();
        assert!(!bytes
            .windows(p.reference_text.len())
            .any(|x| x == p.reference_text.as_bytes()));
        p.grant.expires_unix = Some(1);
        assert!(remember_speaker(&state, &p));
        assert!(remembered_voice(&state, &p.id, 4).is_none());
        assert!(retire_speaker(&state, &p.id, 5));
        assert!(
            read::<PlaybackGrant>(&root, Kind::PlaybackGrant, &p.id)
                .unwrap()
                .revoked
        );
        assert!(remembered_voice(&state, &p.id, 4).is_none());
        // Controlled sharing violation in our own throwaway record only.
        use std::os::windows::fs::OpenOptionsExt;
        let denial = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(&protected)
            .unwrap();
        assert!(!retire_speaker(&state, &p.id, 6));
        drop(denial);
        assert!(retire_speaker(&state, &p.id, 6));
        state.store.pool().close().await;
        drop(state);
        // Fresh registries and a newly opened local store must not revive the old sample.
        let store = StudioStore::open(&root).await.unwrap().store;
        let reopened = AppState {
            jobs: JobManager::new(store.clone()),
            store,
            tokens: FileRefRegistry::new(),
            speakers: Mutex::new(SpeakerRegistry::default()),
            credentials: Mutex::new(CredentialVault::default()),
            data_dir: root.clone(),
            app_root: root,
        };
        assert!(remembered_voice(&reopened, &p.id, 4).is_none());
        assert!(
            read::<PlaybackGrant>(&reopened.data_dir, Kind::PlaybackGrant, &p.id)
                .is_some_and(|g| g.revoked && g.revision == 6)
        );
        reopened.store.pool().close().await;
    }
    #[cfg(windows)]
    #[test]
    fn sealed_checkpoint_round_trip_is_not_plain_json_and_cannot_replay_another_project_or_purpose()
    {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path();
        assert!(save(p, Kind::Sample, "s1", &vec!["factual"]));
        assert_eq!(
            read::<Vec<String>>(p, Kind::Sample, "s1").unwrap(),
            vec!["factual"]
        );
        let src = file(p, Kind::Sample, "s1", false).unwrap();
        std::fs::copy(&src, file(p, Kind::Production, "s1", false).unwrap()).unwrap();
        assert!(read::<Vec<String>>(p, Kind::Production, "s1").is_none());
        std::fs::copy(&src, file(p, Kind::Sample, "s2", false).unwrap()).unwrap();
        assert!(read::<Vec<String>>(p, Kind::Sample, "s2").is_none());
        std::fs::write(&src, br#"[1,"s1",["factual"]]"#).unwrap();
        assert!(read::<Vec<String>>(p, Kind::Sample, "s1").is_none());
    }
}
