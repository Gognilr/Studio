//! Formal-only worker. No audition cache/result can enter this request lane.
use super::*;
struct FormalRequest {
    plan: Value,
    units: Vec<OfflineUnit>,
    can_review: bool,
    reply: oneshot::Sender<Result<CheckedUnits, String>>,
}
static FORMAL: AsyncMutex<Option<Handle<FormalRequest>>> = AsyncMutex::const_new(None);
pub(crate) async fn stop() -> Result<(), String> {
    retire(&mut *FORMAL.lock().await, RETIRE_WAIT).await
}
pub(crate) async fn retire_unrelated(
    res: &Path,
    data: &Path,
    voice: &ActiveVoice,
    formal: bool,
) -> Result<(), String> {
    let mut slot = FORMAL.lock().await;
    if !formal
        || !slot.as_ref().is_some_and(|h| {
            h.resources == res
                && h.data == data
                && h.consent.same_channel(&voice.cancellation)
                && !*h.stop.borrow()
                && !h.requests.is_closed()
        })
    {
        retire(&mut *slot, RETIRE_WAIT).await?;
    }
    Ok(())
}
pub(crate) async fn render(
    resources: &Path,
    data: &Path,
    voice: ActiveVoice,
    plan: Value,
    units: Vec<OfflineUnit>,
    can_review: bool,
) -> Result<CheckedUnits, String> {
    let mut slot = FORMAL.lock().await;
    if !reuse_or_retire(&mut slot, resources, data, &voice.cancellation, RETIRE_WAIT).await? {
        let (requests, rx) = mpsc::channel(1);
        let (stop, stopped) = watch::channel(false);
        let (confirmed, done) = watch::channel(false);
        let consent = voice.cancellation.clone();
        let res = resources.to_path_buf();
        let dir = data.to_path_buf();
        tokio::spawn(async move {
            if actor_formal(res, dir, voice, rx, stopped).await.is_ok() {
                confirmed.send_replace(true);
            }
        });
        *slot = Some(Handle {
            resources: resources.to_owned(),
            data: data.to_owned(),
            consent,
            requests,
            stop,
            done,
        });
    }
    let tx = slot.as_ref().ok_or(FAILED)?.requests.clone();
    drop(slot);
    let (reply, result) = oneshot::channel();
    tx.send(FormalRequest {
        plan,
        units,
        can_review,
        reply,
    })
    .await
    .map_err(|_| FAILED)?;
    result.await.map_err(|_| FAILED)?
}
#[cfg(all(test, windows))]
tokio::task_local! { static FIXTURE_POLICY: (Resolve, Duration); }

async fn actor_formal(
    res: PathBuf,
    data: PathBuf,
    voice: ActiveVoice,
    mut rx: mpsc::Receiver<FormalRequest>,
    mut stop: watch::Receiver<bool>,
) -> Result<(), String> {
    // Neither the resolver nor the timeout can be configured by a production caller.
    let policy: (Resolve, Duration) = (pinned_runtime, Duration::from_secs(14400));
    #[cfg(all(test, windows))]
    let policy = FIXTURE_POLICY.try_with(|p| *p).unwrap_or(policy);
    let mut consent = voice.cancellation.clone();
    let mut rt: Option<Runtime> = None;
    loop {
        let mut req = tokio::select! {biased;_=invalid(&mut consent)=>break,_=invalid(&mut stop)=>break,
        v=timeout(IDLE,rx.recv())=>match v{Ok(Some(x))=>x,_=>break}};
        let res2 = res.clone();
        let start = std::time::Instant::now();
        let allowed = || {
            voice.profile.grant.permits(
                crate::speaker::LocalUse::Production,
                crate::speaker::unix_now(),
            )
        };
        let result = tokio::select! {biased;_=req.reply.closed()=>Err("正式请求已取消。".into()),_=invalid(&mut consent)=>Err(REVOKED.into()),_=invalid(&mut stop)=>Err(REVOKED.into()),
        v=timeout(policy.1,async{
            if !allowed(){return Err(REVOKED.into());}
            if rt.is_none(){
                let (root,pins)=tokio::task::spawn_blocking(move|| (policy.0)(&res2)).await.map_err(|_|IO)??;
                rt=Some(Runtime::new_lane(root,pins,&data,&voice,true)?);
            }
            let engine=rt.as_mut().ok_or(FAILED)?;
            let checked=run_formal(engine,&voice,&req.plan,&req.units,req.can_review).await?;
            if !allowed(){return Err(REVOKED.into());}
            Ok(checked)
        })=>v.unwrap_or_else(|_|Err("正式工作进程超时；未放行。".into()))};
        perf_event(
            "formal_worker_request",
            start,
            result.is_ok(),
            req.units.len(),
        );
        let fail = result.is_err();
        // If a caller disappears, retire the process; don't keep an abandoned job alive.
        if req.reply.send(result).is_err() || fail {
            rx.close();
            break;
        }
    }
    if let Some(r) = rt {
        r.shutdown().await?;
    }
    Ok(())
}
async fn run_formal(
    rt: &mut Runtime,
    voice: &ActiveVoice,
    plan: &Value,
    units: &[OfflineUnit],
    can_review: bool,
) -> Result<CheckedUnits, String> {
    if rt.enrolment.is_none() {
        rt.input
            .write_all(b"START-FORMAL-V1\n")
            .await
            .map_err(|_| FAILED)?;
        rt.input.flush().await.map_err(|_| FAILED)?;
        let v = rt.frame().await?;
        check_selftest(&v["ready"].to_string(), &rt.root)?;
        rt.enrolment = Some(EnrolmentPins::capture(
            rt.scratch.path(),
            voice,
            &v["enrolment"],
        )?);
        fs::remove_file(rt.scratch.path().join("reference.wav")).map_err(|_| IO)?;
        fs::remove_file(rt.scratch.path().join("recordings.json")).map_err(|_| IO)?;
    }
    rt.pins.check_paths(&rt.root)?;
    rt.enrolment.as_ref().ok_or(ENROLMENT_CHANGED)?.check()?;
    let job = Builder::new()
        .prefix("unit-")
        .tempdir_in(rt.scratch.path())
        .map_err(|_| IO)?;
    let name = job.path().file_name().and_then(|x| x.to_str()).ok_or(IO)?;
    write_json(&job.path().join("script.json"), plan)?;
    let digest = sha256_hex(&read_output(job.path(), "script.json", 4 * MIB)?);
    rt.input
        .write_all(format!("{}\n", json!({"v":1,"job":name})).as_bytes())
        .await
        .map_err(|_| FAILED)?;
    rt.input.flush().await.map_err(|_| FAILED)?;
    let frame = rt.frame().await?;
    if frame["job"] != name
        || frame["kind"] != "formal_guard_checked"
        || frame["script_sha256"] != digest
        || read_json(job.path(), "script.json")? != *plan
    {
        return Err(BAD_RECEIPT.into());
    }
    rt.enrolment.as_ref().ok_or(ENROLMENT_CHANGED)?.check()?;
    rt.pins.check_paths(&rt.root)?;
    check_units(
        &job.path().join("session"),
        units,
        &voice.profile.id,
        true,
        true,
        can_review,
    )
}

#[cfg(all(test, windows))]
#[path = "formal_worker_windows_negative.rs"]
mod windows_negative;
