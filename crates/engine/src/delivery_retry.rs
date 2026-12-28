//! Volatile Delivery-only checkpoint. Never queried by audition/course/playback.
//! The directory is parked EMPTY. Only authenticated, per-account sealed bytes
//! live in this process; there is no disk index, reusable grant or user approval.
use super::*;
use std::{
    collections::BTreeMap,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use tempfile::TempDir;
use tokio::sync::watch;

const TTL: Duration = Duration::from_secs(600);
const BUDGET: usize = 96 * MIB;
static NEXT: AtomicU64 = AtomicU64::new(1);
static PARKED: Mutex<Option<Parked>> = Mutex::new(None);
struct Parked {
    key: String,
    owner: watch::Receiver<bool>,
    at: Instant,
    ticket: u64,
    anchor: TempDir,
    identity: same_file::Handle,
    files: Saved,
}
pub(super) struct Saved {
    enrol: Vec<Blob>,
    units: BTreeMap<String, (String, Vec<Blob>)>,
}
struct Blob {
    name: String,
    bytes: Vec<u8>,
    digest: String,
}

pub(super) fn key(
    data: &Path,
    root: &Path,
    voice: &ActiveVoice,
    req: &VoiceRequest<'_>,
) -> Result<String, String> {
    let d = data.canonicalize().map_err(|_| IO)?;
    Ok(sha256_hex(
        &serde_json::to_vec(&(
            d,
            root,
            "Studio.Delivery.v1/standalone-singleton",
            PINNED,
            &voice.profile,
            req.script,
            req.glossary,
            req.speed,
        ))
        .map_err(|_| BAD_RECEIPT)?,
    ))
}
fn unit_key(u: &OfflineUnit) -> Result<String, String> {
    Ok(sha256_hex(&serde_json::to_vec(u).map_err(|_| BAD_RECEIPT)?))
}
pub(super) fn begin(
    data: &Path,
    key: Option<&str>,
    voice: &ActiveVoice,
) -> Result<(TempDir, Option<Saved>), String> {
    let old = PARKED.lock().map_err(|_| IO)?.take();
    if let Some(old) = old.filter(|p| {
        Some(p.key.as_str()) == key
            && p.owner.same_channel(&voice.cancellation)
            && !*p.owner.borrow()
            && p.at.elapsed() < TTL
    }) {
        let path = old.anchor.path();
        if same_file::Handle::from_path(path).ok().as_ref() != Some(&old.identity)
            || path.canonicalize().ok().as_ref()
                != data
                    .canonicalize()
                    .ok()
                    .and_then(|d| path.file_name().map(|n| d.join(n)))
                    .as_ref()
            || fs::read_dir(path)
                .map_err(|_| BAD_RECEIPT)?
                .next()
                .is_some()
        {
            return Err(BAD_RECEIPT.into());
        }
        return Ok((old.anchor, Some(old.files)));
    }
    Ok((
        Builder::new()
            .prefix(".speech-")
            .tempdir_in(data)
            .map_err(|_| IO)?,
        None,
    ))
}
fn domain(key: &str, path: &Path, tag: &str, name: &str) -> Result<Vec<u8>, String> {
    serde_json::to_vec(&("Studio.Delivery.retry.v1", key, path, tag, name))
        .map_err(|_| BAD_RECEIPT.into())
}
fn capture(work: &Path, key: &str, tag: &str, name: &str, max: usize) -> Result<Blob, String> {
    let raw = read_output(work, name, max)?;
    let bytes =
        studio_media::protected_cache::seal(&domain(key, work, tag, name)?, &raw).ok_or(IO)?;
    Ok(Blob {
        name: name.into(),
        bytes,
        digest: sha256_hex(&raw),
    })
}
fn restore(work: &Path, key: &str, tag: &str, blob: &Blob) -> Result<(), String> {
    let raw =
        studio_media::protected_cache::open(&domain(key, work, tag, &blob.name)?, &blob.bytes)
            .ok_or(BAD_RECEIPT)?;
    if sha256_hex(&raw) != blob.digest {
        return Err(BAD_RECEIPT.into());
    }
    let dest = work.join(&blob.name);
    let parent = dest.parent().ok_or(IO)?;
    fs::create_dir_all(parent).map_err(|_| IO)?;
    if parent.canonicalize().ok()
        != Some(
            work.canonicalize()
                .map_err(|_| IO)?
                .join(Path::new(&blob.name).parent().ok_or(IO)?),
        )
    {
        return Err(BAD_RECEIPT.into());
    }
    use std::io::Write;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .and_then(|mut f| f.write_all(&raw))
        .map_err(|_| IO.into())
}
impl Saved {
    pub(super) fn verify_reused(
        &self,
        work: &Path,
        units: &[OfflineUnit],
        stdout: &str,
    ) -> Result<usize, String> {
        let mut n = 0;
        for u in units {
            let tag = unit_key(u)?;
            if let Some((_, blobs)) = self.units.get(&u.id).filter(|(k, _)| *k == tag) {
                for prefix in ["VOICE_CACHED", "ALIGN_CACHED"] {
                    let marker = format!("{prefix} {}", u.id);
                    if stdout.lines().filter(|l| l.trim() == marker).count() != 1 {
                        return Err(BAD_RECEIPT.into());
                    }
                }
                for b in blobs {
                    if sha256_hex(&read_output(work, &b.name, 32 * MIB)?) != b.digest {
                        return Err(BAD_RECEIPT.into());
                    }
                }
                n += 1;
            }
        }
        Ok(n)
    }
    pub(super) fn restore(
        &self,
        work: &Path,
        key: &str,
        units: &[OfflineUnit],
    ) -> Result<usize, String> {
        for b in &self.enrol {
            restore(work, key, "enrol", b)?;
        }
        let mut count = 0;
        for u in units {
            let tag = unit_key(u)?;
            if let Some((_, blobs)) = self.units.get(&u.id).filter(|(k, _)| *k == tag) {
                for b in blobs {
                    restore(work, key, &tag, b)?;
                }
                count += 1;
            }
        }
        Ok(count)
    }
}
fn quality(sub: &Value) -> bool {
    sub["needs_speech_review"] == false
        && sub["signal_ok"] == true
        && sub["phoneme_ratio"]
            .as_f64()
            .is_some_and(|x| (0.95..=1.0).contains(&x))
        && sub["critical_flags"]
            .as_array()
            .is_some_and(|x| x.is_empty())
        && sub["recognized"]
            .as_str()
            .is_some_and(|x| !x.trim().is_empty())
        && sub["alignment_policy"] == super::ALIGN_POLICY
        && sub["human_listening_performed"] == false
}
// Caller may enter ONLY after a successful complete fresh Python input guard,
// source plan equality, enrolment check, live Delivery grant and runtime leases.
pub(super) fn capture_qualified(
    work: &Path,
    key: &str,
    units: &[OfflineUnit],
    speaker: &str,
) -> Result<Option<Saved>, String> {
    let out = work.join("session");
    let mut saved = BTreeMap::new();
    let mut size = 0usize;
    for u in units {
        let sub = read_json(&out, &format!("subtitle/{}.json", u.id))?;
        if sub["needs_speech_review"] == true {
            continue;
        }
        if !quality(&sub) || !super::receipt_facts_current(u, &sub) {
            return Err(BAD_RECEIPT.into());
        }
        // Do not convert merely generated/unknown rows into qualified items.
        // Verify PCM/guarded ASR and every subtitle character against its samples.
        check_units(&out, std::slice::from_ref(u), speaker, false, true, false)?;
        let tag = unit_key(u)?;
        let mut blobs = Vec::new();
        for (name, limit) in [
            (format!("session/voice/{}.wav", u.id), 32 * MIB),
            (format!("session/voice/{}.json", u.id), 4 * MIB),
            (format!("session/subtitle/{}.json", u.id), 4 * MIB),
        ] {
            let blob = capture(work, key, &tag, &name, limit)?;
            size += blob.bytes.len();
            if size > BUDGET {
                return Ok(None);
            }
            blobs.push(blob);
        }
        saved.insert(u.id.clone(), (tag, blobs));
    }
    if saved.is_empty() {
        return Ok(None);
    }
    let enrol = vec![
        capture(work, key, "enrol", "speaker/speaker.json", 4 * MIB)?,
        capture(
            work,
            key,
            "enrol",
            "speaker/references/neutral.wav",
            8 * MIB,
        )?,
    ];
    Ok(Some(Saved {
        enrol,
        units: saved,
    }))
}
pub(super) fn park(
    anchor: TempDir,
    key: String,
    mut owner: watch::Receiver<bool>,
    files: Saved,
) -> Result<(), String> {
    // The generated subtree and original reference must not survive idle time.
    fs::remove_dir_all(anchor.path().join("run")).map_err(|_| IO)?;
    if *owner.borrow()
        || fs::read_dir(anchor.path())
            .map_err(|_| IO)?
            .next()
            .is_some()
    {
        return Err(REVOKED.into());
    }
    let ticket = NEXT.fetch_add(1, Ordering::Relaxed);
    let identity = same_file::Handle::from_path(anchor.path()).map_err(|_| IO)?;
    *PARKED.lock().map_err(|_| IO)? = Some(Parked {
        key,
        owner: owner.clone(),
        at: Instant::now(),
        ticket,
        anchor,
        identity,
        files,
    });
    tokio::spawn(async move {
        tokio::select! {_=tokio::time::sleep(TTL)=>(),_=owner.wait_for(|off|*off)=>()}
        if let Ok(mut slot) = PARKED.lock() {
            if slot.as_ref().is_some_and(|p| p.ticket == ticket) {
                *slot = None;
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sub(u: &OfflineUnit, sha: &str, flag: bool) -> Value {
        let count = u.narration.chars().count();
        json!({"needs_speech_review":flag,"signal_ok":true,"audio_sha256":sha,
           "narration":u.narration,"recognized":u.narration,"raw_phoneme_ratio":1.0,"phoneme_ratio":1.0,
           "critical_flags":[],"alignment_policy":super::ALIGN_POLICY,"human_listening_performed":false,
           "seconds":1.0,"char_times":(0..=count).map(|i|i as f64/count as f64).collect::<Vec<_>>(),
           "cues":[{"text":u.narration,"start":0.0,"end":1.0}]})
    }
    #[test]
    fn delivery_retry_rejects_quality_flags_threshold_and_missing_evidence() {
        let units = standalone_plan("甲。", "", None).unwrap();
        let v = sub(&units[0], "fake", false);
        assert!(quality(&v));
        for (k, x) in [
            ("critical_flags", json!(["numeric_or_unit_mismatch"])),
            ("critical_flags", json!(["negation_scope_mismatch"])),
            ("critical_flags", json!(["特别条款"])),
            ("phoneme_ratio", json!(0.9499)),
            ("signal_ok", json!(false)),
            ("human_listening_performed", json!(true)),
            ("recognized", json!("")),
            ("needs_speech_review", json!(true)),
        ] {
            let mut bad = v.clone();
            bad[k] = x;
            assert!(!quality(&bad));
        }
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn delivery_retry_sealed_two_good_units_no_approval_no_cross_session() {
        use crate::{
            speaker::{LocalUse, VoiceGrant},
            LegacySpeakerInput,
        };
        let _serial = TEST_SERIAL.lock().await;
        let _lane = VOICE_BUSY.lock().await;
        let signal = |seconds: u32, amplitude: i16| {
            let pcm = (0..32000 * seconds)
                .flat_map(|i| (if i % 40 < 20 { amplitude } else { -amplitude }).to_le_bytes())
                .collect::<Vec<_>>();
            mono_wave(32000, &pcm).unwrap()
        };
        let data = tempfile::tempdir().unwrap();
        let input = LegacySpeakerInput {
            id: "FIX_DELIVERY".into(),
            display_name: "数学测试".into(),
            external_authorized_flag: false,
            reference_text: "虚构数学信号".into(),
            reference_audio_bytes: signal(4, 4000),
        };
        let mut reg = SpeakerRegistry::default();
        let grant = VoiceGrant {
            scope: LocalUse::Delivery,
            keep_playback: false,
            expires_unix: None,
        };
        let profile = reg
            .import_scoped(input, true, "fixture", grant, 0, "fixture".into())
            .unwrap();
        let actor = reg.snapshot(&profile.id, profile.speaker_rev).unwrap();
        let script = "甲句。\n乙句。\n丙句。";
        let req = VoiceRequest {
            speaker_id: &profile.id,
            speaker_rev: profile.speaker_rev,
            script,
            glossary: "",
            speed: 1.,
            mode: VoiceMode::Standalone,
        };
        let key = key(data.path(), data.path(), &actor, &req).unwrap();
        let units = standalone_plan(script, "", None).unwrap();
        let (anchor, none) = begin(data.path(), Some(&key), &actor).unwrap();
        assert!(none.is_none());
        let original = anchor.path().to_owned();
        let run = original.join("run");
        for d in ["session/voice", "session/subtitle", "speaker/references"] {
            fs::create_dir_all(run.join(d)).unwrap();
        }
        fs::write(run.join("speaker/speaker.json"), b"synthetic fixture only").unwrap();
        fs::write(
            run.join("speaker/references/neutral.wav"),
            b"synthetic reference",
        )
        .unwrap();
        for (i, u) in units.iter().enumerate() {
            let wav = signal(1, 2000 + i as i16);
            let sha = sha256_hex(&wav);
            fs::write(run.join(format!("session/voice/{}.wav", u.id)), wav).unwrap();
            write_json(&run.join(format!("session/voice/{}.json",u.id)),&json!({"speaker_id":profile.id,"sha256":sha,
              "rate":32000,"reference":"neutral","model_hash":[T2S,VITS],"request":{"text":u.tts_input,"speed_factor":u.speed}})).unwrap();
            write_json(
                &run.join(format!("session/subtitle/{}.json", u.id)),
                &sub(u, &sha, i == 2),
            )
            .unwrap();
        }
        let saved = capture_qualified(&run, &key, &units, &profile.id)
            .unwrap()
            .unwrap();
        assert_eq!(saved.units.len(), 2);
        park(anchor, key.clone(), actor.cancellation.clone(), saved).unwrap();
        assert!(!run.exists());
        assert_eq!(fs::read_dir(&original).unwrap().count(), 0);
        let (anchor, Some(saved)) = begin(data.path(), Some(&key), &actor).unwrap() else {
            panic!("missing current session")
        };
        assert_eq!(original, anchor.path());
        fs::create_dir(&run).unwrap();
        let mut revised = units.clone();
        revised[2].tts_input = "新的替读".into();
        assert_eq!(saved.restore(&run, &key, &revised).unwrap(), 2);
        assert!(!run.join("session/voice/u0003.wav").exists());
        let trace="VOICE_CACHED u0001\nVOICE_CACHED u0002\nVOICE_READY u0003\nALIGN_CACHED u0001\nALIGN_CACHED u0002";
        assert_eq!(saved.verify_reused(&run, &revised, trace).unwrap(), 2);
        assert!(saved
            .verify_reused(&run, &revised, "VOICE_READY u0001")
            .is_err());
        let b = &saved.units["u0001"].1[0];
        fs::remove_file(run.join(&b.name)).unwrap(); // ensure failure is not caused by create_new on pre-existing file
        assert!(restore(&run, "changed grant", &unit_key(&units[0]).unwrap(), b).is_err());
        assert!(restore(&run, &key, &unit_key(&units[1]).unwrap(), b).is_err());
        restore(&run, &key, &unit_key(&units[0]).unwrap(), b).unwrap();
        let outside = data.path().join("other");
        fs::create_dir(&outside).unwrap();
        assert!(restore(&outside, &key, &unit_key(&units[0]).unwrap(), b).is_err());
        fs::write(run.join("session/subtitle/u0001.json"), b"forged").unwrap();
        assert!(saved.verify_reused(&run, &revised, trace).is_err());
        park(anchor, key.clone(), actor.cancellation.clone(), saved).unwrap();
        reg.revoke(&profile.id).unwrap();
        assert!(reg
            .verify_use(&profile.id, profile.speaker_rev, LocalUse::Delivery)
            .is_err());
        tokio::time::timeout(Duration::from_secs(5), async {
            while original.exists() {
                tokio::time::sleep(Duration::from_millis(10)).await
            }
        })
        .await
        .unwrap();
        assert!(!data.path().join("audio-exports").exists());
    }
    #[cfg(windows)]
    #[test]
    fn delivery_retry_restart_boundary() {
        if let Some(anchor) = std::env::var_os("STUDIO_FIX_RESTART_FIXTURE") {
            assert!(PARKED.lock().unwrap().is_none());
            assert_eq!(fs::read_dir(anchor).unwrap().count(), 0);
        }
    }
    #[cfg(windows)]
    #[tokio::test]
    async fn delivery_retry_scope_expiry_and_process_restart() {
        use crate::{
            speaker::{LocalUse, VoiceGrant},
            LegacySpeakerInput,
        };
        let _serial = TEST_SERIAL.lock().await;
        let _lane = VOICE_BUSY.lock().await;
        let data = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let pcm = (0..128000)
            .flat_map(|i| (if i % 40 < 20 { 4000_i16 } else { -4000_i16 }).to_le_bytes())
            .collect::<Vec<_>>();
        let input = LegacySpeakerInput {
            id: "fixture".into(),
            display_name: "fixture".into(),
            external_authorized_flag: false,
            reference_text: "synthetic".into(),
            reference_audio_bytes: mono_wave(32000, &pcm).unwrap(),
        };
        let mut a = SpeakerRegistry::default();
        let mut b = SpeakerRegistry::default();
        let grant = VoiceGrant {
            scope: LocalUse::Delivery,
            keep_playback: false,
            expires_unix: None,
        };
        let register = |reg: &mut SpeakerRegistry, grant, id: &str| {
            let p = reg
                .import_scoped(input.clone(), true, "fixture", grant, 0, id.into())
                .unwrap();
            reg.snapshot(&p.id, p.speaker_rev).unwrap()
        };
        let actor = register(&mut a, grant, "grant-a");
        let req = |script, glossary, speed| VoiceRequest {
            speaker_id: "fixture",
            speaker_rev: 1,
            script,
            glossary,
            speed,
            mode: VoiceMode::Standalone,
        };
        let root = data.path();
        let base = key(root, root, &actor, &req("A", "", 1.)).unwrap();
        for different in [
            key(root, root, &actor, &req("B", "", 1.)),
            key(root, root, &actor, &req("A", "B", 1.)),
            key(root, root, &actor, &req("A", "", 1.1)),
            key(other.path(), root, &actor, &req("A", "", 1.)),
            key(root, other.path(), &actor, &req("A", "", 1.)),
        ] {
            assert_ne!(base, different.unwrap());
        }
        let park_empty = |root: &Path, actor: &ActiveVoice, k: &str| {
            let (anchor, none) = begin(root, Some(k), actor).unwrap();
            assert!(none.is_none());
            let path = anchor.path().to_owned();
            fs::create_dir(path.join("run")).unwrap();
            park(
                anchor,
                k.to_string(),
                actor.cancellation.clone(),
                Saved {
                    enrol: vec![],
                    units: BTreeMap::new(),
                },
            )
            .unwrap();
            path
        };
        let path = park_empty(root, &actor, &base);
        let exe = std::env::current_exe().unwrap();
        let child = std::process::Command::new(exe)
            .args([
                "--exact",
                "voice::delivery_retry::tests::delivery_retry_restart_boundary",
                "--nocapture",
            ])
            .env("STUDIO_FIX_RESTART_FIXTURE", &path)
            .output()
            .unwrap();
        assert!(
            child.status.success() && String::from_utf8_lossy(&child.stdout).contains("1 passed")
        );
        // Even if every profile field is identical, a new live actor/channel cannot resurrect it.
        let duplicate = register(&mut b, grant, "grant-a");
        assert_eq!(
            base,
            key(root, root, &duplicate, &req("A", "", 1.)).unwrap()
        );
        let (fresh, none) = begin(root, Some(&base), &duplicate).unwrap();
        assert!(none.is_none());
        assert_ne!(fresh.path(), path);
        drop(fresh);
        let actor = register(
            &mut b,
            VoiceGrant {
                expires_unix: Some(crate::speaker::unix_now() + 2),
                ..grant
            },
            "new-grant",
        );
        let k = key(root, root, &actor, &req("A", "", 1.)).unwrap();
        assert_ne!(k, base);
        let path = park_empty(root, &actor, &k);
        tokio::time::timeout(Duration::from_secs(6), async {
            while path.exists() {
                tokio::time::sleep(Duration::from_millis(20)).await
            }
        })
        .await
        .unwrap();
        assert!(b
            .verify_use("fixture", actor.profile.speaker_rev, LocalUse::Delivery)
            .is_err());
    }
}
