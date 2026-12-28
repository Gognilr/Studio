//! Only a precise, already guarded course utterance can enter this lane.
//! The machine still rejects it; an explicit OS-user decision is independent.
use super::*;
use std::{
    collections::BTreeMap,
    io::Write,
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};
use studio_media::protected_cache::{open, read_bounded, seal};
const DOMAIN: &[u8] = b"studio/v1/formal-speech-review";
const DECISION_DOMAIN: &[u8] = b"studio/v1/formal-speech-review-decision";
const COVERED_DECISION_DOMAIN: &[u8] = b"studio/v2/formal-speech-review-covered-decision";
const AUDIO_DOMAIN: &[u8] = b"studio/v1/formal-speech-review-audio";
const CHUNK: usize = 3 * MIB;
const PENDING: &str = "正式疑音待复听：请听原始正式语段后明确接受或拒绝，未导出。";
const REJECTED: &str = "正式疑音已拒绝：请修正讲稿或声音并重新保存，未导出。";
const INVALID: &str = "正式疑音记录、版本或音频已失效，未导出。";

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
pub struct ReviewBinding {
    pub project_id: String,
    pub revision: u32,
    pub draft_seq: u32,
    pub source_sha: String,
    pub snapshot_sha: String,
    pub plan_sha: String,
    pub unit_id: String,
    pub page: u32,
    pub unit_sha: String,
    pub consent_epoch: String,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Segment {
    id: String,
    source: String,
    spoken: String,
    recognized: String,
    wav_sha: String,
    wav_bytes: usize,
    voice_receipt: Vec<u8>,
    voice_sha: String,
    alignment_receipt: Vec<u8>,
    alignment_sha: String,
    srt: String,
    srt_sha: String,
    decision: Option<Decision>,
}
#[derive(Clone, serde::Serialize, serde::Deserialize)]
struct Decision {
    accepted: bool,
    at_ms: u64,
    reviewer: String,
    basis: String,
    wav_sha: String,
    alignment_sha: String,
    key: String,
    segment: String,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct Record {
    key: String,
    binding: ReviewBinding,
    speaker: crate::VerifiedSpeakerProfile,
    runtime: String,
    policy: String,
    ordinary_cache_key: String,
    course: VoiceReceipt,
    course_bytes: usize,
    segments: Vec<Segment>,
}
pub(super) struct Captured {
    seg: Segment,
    wav: Vec<u8>,
}
#[derive(serde::Serialize, Clone)]
pub struct ReviewItem {
    pub review_id: String,
    pub unit_id: String,
    pub page: u32,
    pub segment_id: String,
    pub source: String,
    pub spoken: String,
    pub recognized: String,
    pub wav_sha: String,
    pub seconds: f64,
    pub machine_reason: String,
    pub decision: String,
    pub reviewer: Option<String>,
    pub srt_sha: String,
    pub machine_receipt_sha: String,
    pub diagnostic_expires_ms: Option<u64>,
}
#[derive(serde::Serialize)]
pub struct ReviewPlayback {
    pub item: ReviewItem,
    pub ticket: String,
    #[serde(skip)]
    pub wav: Vec<u8>,
}
fn timestamp() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn mutex() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(()))
}
struct PlaybackTicket {
    project: String,
    binding_key: String,
    segment: String,
    issued: std::time::Instant,
    duration_ms: u64,
    wav_sha: String,
}
type PendingTickets = Mutex<BTreeMap<String, PlaybackTicket>>;
fn tickets() -> &'static PendingTickets {
    static T: OnceLock<PendingTickets> = OnceLock::new();
    T.get_or_init(|| Mutex::new(BTreeMap::new()))
}

// The original machine flags remain untouched. A single exact explicit page
// ordinal, recognized as the homophone 夜, can be reviewed by a real user ONLY.
// Compare all remaining characters literally (explicit punctuation/simplified
// display spellings only); numbers, durations, negation and protected terms
// must not differ. No general phonetic similarity or wildcard is used.
fn reviewable(unit: &OfflineUnit, sub: &Value) -> bool {
    if sub["alignment_policy"] != super::ALIGN_POLICY
        || sub["needs_speech_review"] != true
        || sub["signal_ok"] != true
        || sub["raw_phoneme_ratio"].as_f64() != Some(1.0)
        || sub["phoneme_ratio"].as_f64() != Some(1.0)
        || sub["critical_flags"] != json!(["numeric_or_unit_mismatch"])
    {
        return false;
    }
    let Some(rec) = sub["recognized"].as_str() else {
        return false;
    };
    let numeric = |c: char| {
        c.is_numeric()
            || "零〇一二两兩三四五六七八九十百千万萬亿億壹贰貳叁參肆伍陆陸柒捌玖拾佰仟".contains(c)
    };
    let clean = |s: &str| {
        let a: Vec<_> = s.chars().collect();
        a.iter()
            .enumerate()
            .filter_map(|(i, &c)| {
                let near_number = i
                    .checked_sub(1)
                    .and_then(|j| a.get(j))
                    .is_some_and(|c| numeric(*c))
                    || a.get(i + 1).is_some_and(|c| numeric(*c));
                if !near_number && (c.is_whitespace() || "：:。！？!?，,；;".contains(c)) {
                    None
                } else {
                    Some(match c {
                        '頁' => '页',
                        '鐘' => '钟',
                        c => c,
                    })
                }
            })
            .collect::<Vec<_>>()
    };
    // Source/actual reading must likewise be identical except the Studio
    // default, exact single digit spelling in the same two allowed contexts.
    // This path is not permission to waive a user-supplied numeric rewrite.
    let mut source: Vec<char> = unit.narration.chars().collect();
    for i in 0..source.len() {
        let c = source[i];
        if !('1'..='9').contains(&c) {
            continue;
        }
        let page = i >= 1
            && source[i - 1] == '第'
            && matches!(source.get(i + 1).copied(), Some('页' | '頁'));
        let minute = i >= 2
            && matches!((source[i - 2], source[i - 1]), ('等', '待' | '候'))
            && source.get(i + 1) == Some(&'分')
            && matches!(source.get(i + 2).copied(), Some('钟' | '鐘'));
        if page || minute {
            source[i] = "一二三四五六七八九"
                .chars()
                .nth((c as u8 - b'1') as usize)
                .unwrap()
        }
    }
    if clean(&source.iter().collect::<String>()) != clean(&unit.tts_input) {
        return false;
    }
    let a = clean(&unit.tts_input);
    let b = clean(rec);
    if a.len() != b.len() {
        return false;
    }
    let diffs: Vec<_> = a
        .iter()
        .zip(&b)
        .enumerate()
        .filter(|(_, (x, y))| x != y)
        .map(|(i, _)| i)
        .collect();
    if diffs.len() != 1 {
        return false;
    }
    let i = diffs[0];
    i >= 2
        && a[i] == '页'
        && b[i] == '夜'
        && a[i - 2] == '第'
        && b[i - 2] == '第'
        && "一二三四五六七八九".contains(a[i - 1])
        && a[i - 1] == b[i - 1]
        && i + 1 < a.len()
        && a[i + 1] == '第'
        && b[i + 1] == '第'
}

pub(super) fn capture(
    out: &Path,
    unit: &OfflineUnit,
    sub: &Value,
    wav: &[u8],
) -> Result<Captured, String> {
    if !reviewable(unit, sub) {
        return Err(format!(
            "第 {} 段转写与读音不一致，需核对讲稿或词表后重新生成，未导出。",
            unit.id
        ));
    }
    capture_raw(out, unit, sub, wav)
}
fn capture_raw(
    out: &Path,
    unit: &OfflineUnit,
    sub: &Value,
    wav: &[u8],
) -> Result<Captured, String> {
    let voice = read_output(out, &format!("voice/{}.json", unit.id), MIB)?;
    let alignment = read_output(out, &format!("subtitle/{}.json", unit.id), MIB)?;
    let parsed: Value = serde_json::from_slice(&alignment).map_err(|_| INVALID)?;
    if &parsed != sub {
        return Err(INVALID.into());
    }
    let pcm = decode_pcm16(wav).map_err(|_| INVALID)?;
    let (cues, _) = aligned_cues(sub, &unit.narration, &pcm, 0)?;
    let srt = studio_media::build_srt(
        &cues
            .into_iter()
            .enumerate()
            .map(|(i, c)| studio_media::SrtCue {
                index: i + 1,
                start_ms: c.start_ms,
                end_ms: c.end_ms,
                text: c.text,
            })
            .collect::<Vec<_>>(),
    );
    let srt_sha = sha256_hex(srt.as_bytes());
    Ok(Captured {
        seg: Segment {
            id: unit.id.clone(),
            source: unit.narration.clone(),
            spoken: unit.tts_input.clone(),
            recognized: sub["recognized"].as_str().ok_or(INVALID)?.into(),
            wav_sha: sha256_hex(wav),
            wav_bytes: wav.len(),
            voice_sha: sha256_hex(&voice),
            voice_receipt: voice,
            alignment_sha: sha256_hex(&alignment),
            alignment_receipt: alignment,
            srt,
            srt_sha,
            decision: None,
        },
        wav: wav.to_vec(),
    })
}
// A diagnostic is deliberately volatile, single-slot and not a Record or VoiceReceipt.
struct Diagnostic {
    key: String,
    issued: std::time::Instant,
    segment: Captured,
    item: ReviewItem,
}
fn diagnostics() -> &'static Mutex<Option<Diagnostic>> {
    static SLOT: OnceLock<Mutex<Option<Diagnostic>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}
fn diagnostic_slot() -> Result<std::sync::MutexGuard<'static, Option<Diagnostic>>, String> {
    let mut slot = diagnostics().lock().map_err(|_| IO)?;
    if slot
        .as_ref()
        .is_some_and(|x| x.issued.elapsed() >= std::time::Duration::from_secs(600))
    {
        *slot = None;
    }
    Ok(slot)
}
pub(super) fn capture_diagnostic(
    b: &ReviewBinding,
    v: &crate::VerifiedSpeakerProfile,
    out: &Path,
    unit: &OfflineUnit,
    sub: &Value,
    wav: &[u8],
) -> Result<(), String> {
    if reviewable(unit, sub)
        || sub["alignment_policy"] != ALIGN_POLICY
        || sub["needs_speech_review"] != true
        || sub["signal_ok"] != true
        || wav.len() > 32 * MIB
        || !v.grant.permits(
            crate::speaker::LocalUse::Production,
            crate::speaker::unix_now(),
        )
    {
        return Err(INVALID.into());
    }
    let seg = capture_raw(out, unit, sub, wav)?;
    let k = key(b, v)?;
    let pcm = decode_pcm16(wav).map_err(|_| INVALID)?;
    let item = ReviewItem {
        review_id: k.clone(),
        unit_id: b.unit_id.clone(),
        page: b.page,
        segment_id: unit.id.clone(),
        source: unit.narration.clone(),
        spoken: unit.tts_input.clone(),
        recognized: seg.seg.recognized.clone(),
        wav_sha: seg.seg.wav_sha.clone(),
        seconds: pcm.frames as f64 / f64::from(pcm.rate),
        machine_reason: "正式机检拒绝；仅诊断复听，不能签收或续做。请更正读法并重新保存制作。"
            .into(),
        decision: "diagnostic".into(),
        reviewer: None,
        srt_sha: seg.seg.srt_sha.clone(),
        machine_receipt_sha: seg.seg.alignment_sha.clone(),
        diagnostic_expires_ms: Some(
            timestamp().saturating_add(600_000).min(
                v.grant
                    .expires_unix
                    .map(|t| t.saturating_mul(1000))
                    .unwrap_or(u64::MAX),
            ),
        ),
    };
    let issued = std::time::Instant::now();
    *diagnostic_slot()? = Some(Diagnostic {
        key: k,
        issued,
        segment: seg,
        item,
    });
    Ok(())
}
// Production task owns the cancellation receiver; no durable file and no replay grant.
pub(super) fn monitor_diagnostic(
    mut cancel: tokio::sync::watch::Receiver<bool>,
    expires: Option<u64>,
) -> Result<(), String> {
    let issued = diagnostic_slot()?.as_ref().ok_or(INVALID)?.issued;
    let remaining = expires
        .map(|t| t.saturating_sub(crate::speaker::unix_now()).min(600))
        .unwrap_or(600);
    tokio::spawn(async move {
        if !*cancel.borrow() {
            tokio::select! { _=cancel.changed()=>{}, _=tokio::time::sleep(std::time::Duration::from_secs(remaining))=>{} }
        }
        if let Ok(mut slot) = diagnostics().lock() {
            if slot.as_ref().is_some_and(|d| d.issued == issued) {
                *slot = None;
            }
        }
    });
    Ok(())
}
fn diagnostic_key(b: &ReviewBinding, v: &crate::VerifiedSpeakerProfile) -> Result<String, String> {
    if !v.grant.permits(
        crate::speaker::LocalUse::Production,
        crate::speaker::unix_now(),
    ) {
        return Err(INVALID.into());
    }
    key(b, v)
}
fn root(data: &Path, make: bool) -> Option<PathBuf> {
    let data = data.canonicalize().ok()?;
    let p = data.join("protected-speech-reviews");
    if make {
        match fs::create_dir(&p) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            _ => return None,
        }
    }
    (p.is_dir() && p.canonicalize().ok()?.eq(&p)).then_some(p)
}
fn key(binding: &ReviewBinding, speaker: &crate::VerifiedSpeakerProfile) -> Result<String, String> {
    if binding.revision == 0
        || binding.draft_seq == 0
        || binding.page == 0
        || speaker.revoked
        || [
            &binding.source_sha,
            &binding.snapshot_sha,
            &binding.plan_sha,
            &binding.unit_sha,
            &binding.consent_epoch,
        ]
        .iter()
        .any(|s| s.len() != 64 || !s.bytes().all(|c| c.is_ascii_hexdigit()))
    {
        return Err(INVALID.into());
    }
    Ok(sha256_hex(
        &serde_json::to_vec(&(
            binding,
            speaker,
            crate::runtime_inventory::version_key(),
            PINNED,
            "formal-review-v1",
        ))
        .map_err(|_| INVALID)?,
    ))
}
fn write_new(p: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(p)
        .map_err(|_| IO)?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .map_err(|_| IO.into())
}
fn saved(root: &Path, key: &str) -> Result<Option<(PathBuf, Record)>, String> {
    let d = root.join(key);
    if !d.exists() {
        return Ok(None);
    }
    if d.canonicalize().ok().as_ref() != Some(&d) {
        return Err(INVALID.into());
    }
    let p = d.join("record.dpapi");
    if p.canonicalize().ok().as_ref() != Some(&p) {
        return Err(INVALID.into());
    }
    let b = read_bounded(&p, 8 * MIB as u64)
        .and_then(|b| open(DOMAIN, &b))
        .ok_or(INVALID)?;
    let mut r: Record = serde_json::from_slice(&b).map_err(|_| INVALID)?;
    if r.key != key
        || r.policy != "formal-review-v1"
        || r.runtime != crate::runtime_inventory::version_key()
    {
        return Err(INVALID.into());
    }
    for s in &mut r.segments {
        if s.decision.is_some()
            || !s.id.starts_with("u")
            || !s.id[1..].bytes().all(|c| c.is_ascii_digit())
        {
            return Err(INVALID.into());
        }
        for (covered, name) in [(false, "decision"), (true, "decision-covered")] {
            let p = d.join(format!("{name}-{}.dpapi", s.id));
            if !p.exists() {
                continue;
            }
            if p.canonicalize().ok().as_ref() != Some(&p) {
                return Err(INVALID.into());
            }
            let b = read_bounded(&p, 64 * 1024)
                .and_then(|b| {
                    open(
                        if covered {
                            COVERED_DECISION_DOMAIN
                        } else {
                            DECISION_DOMAIN
                        },
                        &b,
                    )
                })
                .ok_or(INVALID)?;
            let x: Decision = serde_json::from_slice(&b).map_err(|_| INVALID)?;
            if x.key != key
                || x.segment != s.id
                || x.wav_sha != s.wav_sha
                || x.alignment_sha != s.alignment_sha
                || (!cfg!(feature = "s02-review-test") && x.reviewer.starts_with("TEST_ONLY"))
            {
                return Err(INVALID.into());
            }
            if covered || !x.accepted {
                if s.decision.is_some() {
                    return Err(INVALID.into());
                }
                s.decision = Some(x);
            }
        }
    }
    Ok(Some((d, r)))
}
fn write_audio(d: &Path, name: &str, wav: &[u8]) -> Result<(), String> {
    for (i, part) in wav.chunks(CHUNK).enumerate() {
        let bytes = seal(AUDIO_DOMAIN, part).ok_or(IO)?;
        write_new(&d.join(format!("{name}-{i:03}.dpapi")), &bytes)?;
    }
    Ok(())
}
fn read_audio(d: &Path, name: &str, n: usize, sha: &str) -> Result<Vec<u8>, String> {
    if !(44..=32 * MIB).contains(&n) {
        return Err(INVALID.into());
    }
    let mut b = Vec::with_capacity(n);
    for i in 0..n.div_ceil(CHUNK) {
        let p = d.join(format!("{name}-{i:03}.dpapi"));
        if p.canonicalize().ok().as_ref() != Some(&p) {
            return Err(INVALID.into());
        }
        let part = read_bounded(&p, (CHUNK + 8192) as u64)
            .and_then(|b| open(AUDIO_DOMAIN, &b))
            .ok_or(INVALID)?;
        if part.len() != CHUNK.min(n - b.len()) {
            return Err(INVALID.into());
        }
        b.extend(part);
    }
    if sha256_hex(&b) != sha || decode_pcm16(&b).is_err() {
        return Err(INVALID.into());
    }
    Ok(b)
}
fn check_seg(d: &Path, s: &Segment) -> Result<Vec<u8>, String> {
    if !s.id.starts_with("u")
        || !s.id[1..].bytes().all(|c| c.is_ascii_digit())
        || sha256_hex(&s.voice_receipt) != s.voice_sha
        || sha256_hex(&s.alignment_receipt) != s.alignment_sha
    {
        return Err(INVALID.into());
    }
    let voice: Value = serde_json::from_slice(&s.voice_receipt).map_err(|_| INVALID)?;
    if voice["sha256"] != s.wav_sha
        || voice["request"]["text"] != s.spoken
        || voice["model_hash"] != json!([T2S, VITS])
    {
        return Err(INVALID.into());
    }
    let sub: Value = serde_json::from_slice(&s.alignment_receipt).map_err(|_| INVALID)?;
    if sub["audio_sha256"] != s.wav_sha
        || sub["narration"] != s.source
        || sub["recognized"] != s.recognized
        || sub["signal_ok"] != true
        || sub["needs_speech_review"] != true
        || sha256_hex(s.srt.as_bytes()) != s.srt_sha
    {
        return Err(INVALID.into());
    }
    read_audio(d, &s.id, s.wav_bytes, &s.wav_sha)
}
pub(super) fn persist(
    data: &Path,
    b: &ReviewBinding,
    v: &crate::VerifiedSpeakerProfile,
    cache: &str,
    result: &VoiceOutput,
    segments: Vec<Captured>,
) -> Result<(), String> {
    let _l = mutex().lock().map_err(|_| IO)?;
    let k = key(b, v)?;
    let parent = root(data, true).ok_or(IO)?;
    if saved(&parent, &k)?.is_some() {
        return Err(PENDING.into());
    }
    let VoiceOutput::Course {
        wav,
        wav_sha256,
        cues,
        char_times_ms,
        duration_ms,
        ..
    } = result
    else {
        return Err(INVALID.into());
    };
    let d = Builder::new()
        .prefix("review-stage-")
        .tempdir_in(&parent)
        .map_err(|_| IO)?;
    write_audio(d.path(), "course", wav)?;
    for s in &segments {
        write_audio(d.path(), &s.seg.id, &s.wav)?;
    }
    let record = Record {
        key: k.clone(),
        binding: b.clone(),
        speaker: v.clone(),
        runtime: crate::runtime_inventory::version_key().into(),
        policy: "formal-review-v1".into(),
        ordinary_cache_key: cache.into(),
        course: VoiceReceipt {
            cleanup_binding: None, // Pending human review is not regenerable cache.
            key: cache.into(),
            wav_sha256: wav_sha256.clone(),
            cues: cues.clone(),
            char_times_ms: char_times_ms.clone(),
            duration_ms: *duration_ms,
        },
        course_bytes: wav.len(),
        segments: segments.into_iter().map(|s| s.seg).collect(),
    };
    let payload = serde_json::to_vec(&record).map_err(|_| IO)?;
    let sealed = seal(DOMAIN, &payload).ok_or(IO)?;
    write_new(&d.path().join("record.dpapi"), &sealed)?;
    fs::rename(d.path(), parent.join(&k)).map_err(|_| IO)?;
    Ok(())
}
pub(super) fn resume(
    data: &Path,
    b: &ReviewBinding,
    v: &crate::VerifiedSpeakerProfile,
    cache: &str,
    narration: &str,
) -> Result<Option<VoiceOutput>, String> {
    let _l = mutex().lock().map_err(|_| IO)?;
    let Some(parent) = root(data, false) else {
        if data.join("protected-speech-reviews").exists() {
            return Err(INVALID.into());
        }
        return Ok(None);
    };
    let k = key(b, v)?;
    let Some((d, r)) = saved(&parent, &k)? else {
        return Ok(None);
    };
    if r.binding != *b
        || r.ordinary_cache_key != cache
        || serde_json::to_vec(&r.speaker).ok() != serde_json::to_vec(v).ok()
        || r.segments.is_empty()
    {
        return Err(INVALID.into());
    }
    for s in &r.segments {
        check_seg(&d, s)?;
        match &s.decision {
            None => return Err(PENDING.into()),
            Some(x) if !x.accepted => return Err(REJECTED.into()),
            Some(x) if x.wav_sha != s.wav_sha => return Err(INVALID.into()),
            _ => (),
        }
    }
    let wav = read_audio(&d, "course", r.course_bytes, &r.course.wav_sha256)?;
    let mut output = parse_cached_voice(r.course, wav, cache, narration).ok_or(INVALID)?;
    if let VoiceOutput::Course { review_id, .. } = &mut output {
        *review_id = Some(k.clone());
    }
    #[cfg(feature = "s02-review-test")]
    eprintln!("TEST_ONLY formal review resume without model; review {}", k);
    Ok(Some(output))
}
fn item(r: &Record, s: &Segment) -> Result<ReviewItem, String> {
    let sub: Value = serde_json::from_slice(&s.alignment_receipt).map_err(|_| INVALID)?;
    Ok(ReviewItem {
        review_id: r.key.clone(),
        unit_id: r.binding.unit_id.clone(),
        page: r.binding.page,
        segment_id: s.id.clone(),
        source: s.source.clone(),
        spoken: s.spoken.clone(),
        recognized: s.recognized.clone(),
        wav_sha: s.wav_sha.clone(),
        seconds: sub["seconds"].as_f64().ok_or(INVALID)?,
        machine_reason: "同音页/夜转写存疑；原机器判定未通过".into(),
        decision: s
            .decision
            .as_ref()
            .map(|x| if x.accepted { "accepted" } else { "rejected" })
            .unwrap_or("pending")
            .into(),
        reviewer: s.decision.as_ref().map(|x| x.reviewer.clone()),
        srt_sha: s.srt_sha.clone(),
        machine_receipt_sha: s.alignment_sha.clone(),
        diagnostic_expires_ms: None,
    })
}
pub fn list(
    data: &Path,
    b: &ReviewBinding,
    v: &crate::VerifiedSpeakerProfile,
) -> Result<Vec<ReviewItem>, String> {
    let _l = mutex().lock().map_err(|_| IO)?;
    let dk = diagnostic_key(b, v)?;
    if let Some(d) = diagnostic_slot()?.as_ref().filter(|d| d.key == dk) {
        return Ok(vec![d.item.clone()]);
    }
    let Some(parent) = root(data, false) else {
        if data.join("protected-speech-reviews").exists() {
            return Err(INVALID.into());
        }
        return Ok(vec![]);
    };
    let k = key(b, v)?;
    let Some((d, r)) = saved(&parent, &k)? else {
        return Ok(vec![]);
    };
    r.segments
        .iter()
        .map(|s| {
            check_seg(&d, s)?;
            item(&r, s)
        })
        .collect()
}
pub fn playback(
    data: &Path,
    b: &ReviewBinding,
    v: &crate::VerifiedSpeakerProfile,
    segment: &str,
) -> Result<ReviewPlayback, String> {
    let _l = mutex().lock().map_err(|_| IO)?;
    let dk = diagnostic_key(b, v)?;
    if let Some(d) = diagnostic_slot()?
        .as_ref()
        .filter(|d| d.key == dk && d.item.segment_id == segment)
    {
        if sha256_hex(&d.segment.wav) != d.item.wav_sha {
            return Err(INVALID.into());
        }
        return Ok(ReviewPlayback {
            item: d.item.clone(),
            ticket: String::new(),
            wav: d.segment.wav.clone(),
        });
    }
    let parent = root(data, false).ok_or(INVALID)?;
    let k = key(b, v)?;
    let (d, r) = saved(&parent, &k)?.ok_or(INVALID)?;
    let s = r
        .segments
        .iter()
        .find(|s| s.id == segment && s.decision.is_none())
        .ok_or(INVALID)?;
    let wav = check_seg(&d, s)?;
    let mut t = tickets().lock().map_err(|_| IO)?;
    t.retain(|_, x| x.issued.elapsed().as_millis() < 10 * 60 * 1000);
    t.retain(|_, x| x.project != b.project_id);
    static NONCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let ticket = sha256_hex(
        &serde_json::to_vec(&(
            k.as_str(),
            segment,
            timestamp(),
            NONCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            std::process::id(),
            s.wav_sha.as_str(),
        ))
        .map_err(|_| IO)?,
    );
    let pcm = decode_pcm16(&wav).map_err(|_| INVALID)?;
    let mut item = item(&r, s)?;
    item.seconds = pcm.frames as f64 / f64::from(pcm.rate);
    let duration_ms = (item.seconds * 1000.0).round() as u64;
    t.insert(
        ticket.clone(),
        PlaybackTicket {
            project: b.project_id.clone(),
            binding_key: k,
            segment: segment.into(),
            issued: std::time::Instant::now(),
            duration_ms,
            wav_sha: s.wav_sha.clone(),
        },
    );
    Ok(ReviewPlayback { item, ticket, wav })
}
pub fn discard_diagnostic(
    b: &ReviewBinding,
    v: &crate::VerifiedSpeakerProfile,
    segment: &str,
    review_id: &str,
    sha: &str,
) -> Result<(), String> {
    let k = diagnostic_key(b, v)?;
    let mut slot = diagnostic_slot()?;
    if !slot.as_ref().is_some_and(|d| {
        d.key == k && review_id == k && d.item.segment_id == segment && d.item.wav_sha == sha
    }) {
        return Err(INVALID.into());
    }
    *slot = None;
    Ok(())
}
fn covers(spans: &[[u64; 2]], duration: u64) -> bool {
    if duration == 0 || spans.is_empty() || spans.len() > 128 {
        return false;
    }
    let mut through = 0;
    for &[start, end] in spans {
        if start > through || end <= start || end > duration {
            return false;
        }
        through = through.max(end);
    }
    through == duration
}
#[allow(clippy::too_many_arguments)]
pub fn decide(
    data: &Path,
    b: &ReviewBinding,
    v: &crate::VerifiedSpeakerProfile,
    segment: &str,
    ticket: &str,
    accepted: bool,
    confirmed: bool,
    wav_sha: &str,
    spans: &[[u64; 2]],
) -> Result<(), String> {
    decide_inner(
        data, b, v, segment, ticket, accepted, confirmed, wav_sha, spans, false,
    )
}
#[cfg(feature = "s02-review-test")]
pub fn decide_test(
    data: &Path,
    b: &ReviewBinding,
    v: &crate::VerifiedSpeakerProfile,
    segment: &str,
    ticket: &str,
    accepted: bool,
    heard: bool,
) -> Result<(), String> {
    let (duration, sha) = tickets()
        .lock()
        .map_err(|_| IO)?
        .get(ticket)
        .map(|t| (t.duration_ms, t.wav_sha.clone()))
        .ok_or(INVALID)?;
    decide_inner(
        data,
        b,
        v,
        segment,
        ticket,
        accepted,
        heard,
        &sha,
        &[[0, duration]],
        true,
    )
}
// Explicit review identity, consent, and test mode remain separate trust inputs.
#[allow(clippy::too_many_arguments)]
fn decide_inner(
    data: &Path,
    b: &ReviewBinding,
    v: &crate::VerifiedSpeakerProfile,
    segment: &str,
    ticket: &str,
    accepted: bool,
    confirmed: bool,
    wav_sha: &str,
    spans: &[[u64; 2]],
    test_only: bool,
) -> Result<(), String> {
    let _l = mutex().lock().map_err(|_| IO)?;
    if !confirmed {
        return Err("请先复听完整正式句。".into());
    }
    let parent = root(data, false).ok_or(INVALID)?;
    let k = key(b, v)?;
    let (d, mut r) = saved(&parent, &k)?.ok_or(INVALID)?;
    let token = tickets()
        .lock()
        .map_err(|_| IO)?
        .remove(ticket)
        .ok_or(INVALID)?;
    let elapsed = token.issued.elapsed().as_millis();
    if token.binding_key != k
        || token.wav_sha != wav_sha
        || !covers(spans, token.duration_ms)
        || token.segment != segment
        || elapsed > 10 * 60 * 1000
        || elapsed < u128::from(token.duration_ms.saturating_sub(100))
    {
        return Err(INVALID.into());
    }
    let s = r
        .segments
        .iter_mut()
        .find(|s| s.id == segment && s.decision.is_none())
        .ok_or(INVALID)?;
    if token.wav_sha != s.wav_sha {
        return Err(INVALID.into());
    }
    check_seg(&d, s)?;
    let decision = Decision {
        accepted,
        at_ms: timestamp(),
        reviewer: if test_only {
            "TEST_ONLY automated fixture, no human listening"
        } else {
            "当前 Windows 用户（DPAPI）"
        }
        .into(),
        basis: if test_only {
            "TEST_ONLY simulated decision, not user attestation"
        } else {
            "明确声明已听原始正式语段并作出人工判定；非机器通过"
        }
        .into(),
        wav_sha: s.wav_sha.clone(),
        alignment_sha: s.alignment_sha.clone(),
        key: k,
        segment: s.id.clone(),
    };
    let sealed = seal(
        COVERED_DECISION_DOMAIN,
        &serde_json::to_vec(&decision).map_err(|_| IO)?,
    )
    .ok_or(IO)?;
    // Each decision is independent and immutable; the original machine record
    // stays byte-for-byte unchanged. An incomplete write fails closed.
    write_new(&d.join(format!("decision-covered-{}.dpapi", s.id)), &sealed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn effective_coverage() {
        for r in [
            vec![],
            vec![[2700, 2900]],
            vec![[0, 1300], [1500, 2900]],
            vec![[0, 2890]],
            vec![[0, 0]],
        ] {
            assert!(!covers(&r, 2900));
        }
        assert!(covers(&[[0, 2900]], 2900));
        assert!(covers(&[[0, 1500], [1450, 2900]], 2900));
    }
    fn eligible(expected: &str, recognized: &str, flags: Value) -> bool {
        let mut u = plan_offline_units(expected, "", 1.0).unwrap().remove(0);
        u.tts_input = expected.into();
        reviewable(
            &u,
            &json!({"alignment_policy":super::ALIGN_POLICY,"needs_speech_review":true,"signal_ok":true,"raw_phoneme_ratio":1.0,"phoneme_ratio":1.0,"critical_flags":flags,"recognized":recognized}),
        )
    }
    #[test]
    fn only_unique_explicit_homophone_not_other_numeric_or_punctuation_changes() {
        let x = json!(["numeric_or_unit_mismatch"]);
        assert!(eligible(
            "第一页第二句：等待六分钟。",
            "第一夜第二句 等待六分鐘",
            x.clone()
        ));
        for (a, b) in [
            ("第一页第二句：等待六分钟。", "第二夜第二句 等待六分鐘"),
            ("第一页第二句：等待六分钟。", "第一夜第二句 等待八分鐘"),
            ("第一页第二句：等待六分钟。", "第一夜第二句 等待六秒"),
            ("第一页第二句：等待1:30。", "第一夜第二句 等待130"),
            ("第一页第二句：金额12,3元。", "第一夜第二句 金额123元"),
            ("第一页第二句：不得启动。", "第一夜第二句 得启动"),
            ("第一页第二句：编号A06。", "第一夜第二句 编号A6"),
            ("第一页第二句：金额6.5元。", "第一夜第二句 金额65元"),
            ("第一页第二句：6%。", "第一夜第二句 6"),
            ("第一页第二句：核对设备。", "第一夜第二句 核对装备"),
        ] {
            assert!(!eligible(a, b, x.clone()), "{a} -> {b}")
        }
        assert!(!eligible(
            "第一页第二句：等待六分钟。",
            "第一夜第二句 等待六分鐘",
            json!(["numeric_or_unit_mismatch", "第一页"])
        ));
    }
    #[test]
    fn source_numbers_cannot_be_replaced_by_custom_reading() {
        let mut u = plan_offline_units("第1页第二句：等待6分钟。", "", 1.0)
            .unwrap()
            .remove(0);
        u.tts_input = "第一页第二句：等待六分钟。".into();
        let sub = json!({"alignment_policy":super::ALIGN_POLICY,"needs_speech_review":true,"signal_ok":true,"raw_phoneme_ratio":1.0,"phoneme_ratio":1.0,"critical_flags":["numeric_or_unit_mismatch"],"recognized":"第一夜第二句 等待六分鐘"});
        assert!(reviewable(&u, &sub));
        u.narration = "第1页第二句：等待8分钟。".into();
        assert!(!reviewable(&u, &sub));
    }
    #[cfg(windows)]
    #[test]
    fn test_only_protected_record_rejects_replay_and_tampering() {
        let d = tempfile::tempdir().unwrap();
        let text = "第一页第二句：等待六分钟。";
        let u = plan_offline_units(text, "", 1.0).unwrap().remove(0);
        let samples: Vec<u8> = (0..32000)
            .flat_map(|i| {
                if (i / 40) % 2 == 0 {
                    3000i16.to_le_bytes()
                } else {
                    (-3000i16).to_le_bytes()
                }
            })
            .collect();
        let wav = mono_wave(32000, &samples).unwrap();
        let mut b = ReviewBinding {
            project_id: "test-project".into(),
            revision: 1,
            draft_seq: 1,
            source_sha: "a".repeat(64),
            snapshot_sha: "b".repeat(64),
            plan_sha: "c".repeat(64),
            unit_id: "unit".into(),
            page: 1,
            unit_sha: "d".repeat(64),
            consent_epoch: "e".repeat(64),
        };
        let v = crate::VerifiedSpeakerProfile {
            id: "test".into(),
            display_name: "TEST_ONLY".into(),
            speaker_rev: 1,
            operator_attested_by: "TEST_ONLY".into(),
            reference_text: "fixture".into(),
            reference_audio_sha256: "0".repeat(64),
            reference_duration_ms: 5000,
            revoked: false,
            grant_id: String::new(),
            grant: crate::speaker::VoiceGrant {
                scope: crate::speaker::LocalUse::Production,
                keep_playback: false,
                expires_unix: None,
            },
        };
        let ts: Vec<f64> = (0..=u.narration.chars().count())
            .map(|i| i as f64 / u.narration.chars().count() as f64)
            .collect();
        fs::create_dir(d.path().join("voice")).unwrap();
        fs::create_dir(d.path().join("subtitle")).unwrap();
        write_json(&d.path().join(format!("voice/{}.json",u.id)),&json!({"sha256":sha256_hex(&wav),"request":{"text":u.tts_input},"model_hash":[T2S,VITS]})).unwrap();
        let sub = json!({"alignment_policy":super::ALIGN_POLICY,"narration":u.narration,"recognized":"第一夜第二句 等待六分鐘","audio_sha256":sha256_hex(&wav),"signal_ok":true,"needs_speech_review":true,"raw_phoneme_ratio":1.0,"phoneme_ratio":1.0,"critical_flags":["numeric_or_unit_mismatch"],"seconds":1.0,"char_times":ts,"cues":[{"start":0.0,"end":1.0,"text":u.narration}]});
        write_json(&d.path().join(format!("subtitle/{}.json", u.id)), &sub).unwrap();
        let (cues, times) =
            aligned_cues(&sub, &u.narration, &decode_pcm16(&wav).unwrap(), 0).unwrap();
        let product = VoiceOutput::Course {
            wav: wav.clone(),
            wav_sha256: sha256_hex(&wav),
            cues,
            char_times_ms: times,
            duration_ms: 1000,
            review_id: None,
        };
        let sub = read_json(d.path(), &format!("subtitle/{}.json", u.id)).unwrap();
        let mut bad = sub.clone();
        bad["recognized"] = json!("哪像陰仙河队");
        bad["raw_phoneme_ratio"] = json!(0.833333);
        bad["phoneme_ratio"] = json!(0.833333);
        bad["critical_flags"] = json!([]);
        write_json(&d.path().join(format!("subtitle/{}.json", u.id)), &bad).unwrap();
        assert!(capture(d.path(), &u, &bad, &wav).is_err());
        capture_diagnostic(&b, &v, d.path(), &u, &bad, &wav).unwrap();
        assert_eq!(list(d.path(), &b, &v).unwrap()[0].decision, "diagnostic");
        let diagnostic = playback(d.path(), &b, &v, &u.id).unwrap();
        assert_eq!(diagnostic.wav, wav);
        assert!(diagnostic.ticket.is_empty());
        assert!(decide_inner(
            d.path(),
            &b,
            &v,
            &u.id,
            &diagnostic.ticket,
            true,
            true,
            &diagnostic.item.wav_sha,
            &[[0, 1000]],
            true
        )
        .is_err());
        assert!(resume(d.path(), &b, &v, "cache", &u.narration)
            .unwrap()
            .is_none());
        let mut revoked = v.clone();
        revoked.revoked = true;
        assert!(playback(d.path(), &b, &revoked, &u.id).is_err());
        let mut stale = b.clone();
        stale.draft_seq += 1;
        assert!(playback(d.path(), &stale, &v, &u.id).is_err());
        discard_diagnostic(
            &b,
            &v,
            &u.id,
            &diagnostic.item.review_id,
            &diagnostic.item.wav_sha,
        )
        .unwrap();
        assert!(list(d.path(), &b, &v).unwrap().is_empty());
        capture_diagnostic(&b, &v, d.path(), &u, &bad, &wav).unwrap();
        diagnostics().lock().unwrap().as_mut().unwrap().issued =
            std::time::Instant::now() - std::time::Duration::from_secs(601);
        assert!(list(d.path(), &b, &v).unwrap().is_empty());
        write_json(&d.path().join(format!("subtitle/{}.json", u.id)), &sub).unwrap();
        let captured = || capture(d.path(), &u, &sub, &wav).unwrap();
        persist(d.path(), &b, &v, "cache", &product, vec![captured()]).unwrap();
        assert!(resume(d.path(), &b, &v, "cache", &u.narration).is_err());
        let x = playback(d.path(), &b, &v, &u.id).unwrap();
        assert_eq!(x.wav, wav);
        assert!(decide_inner(
            d.path(),
            &b,
            &v,
            &u.id,
            &x.ticket,
            true,
            false,
            &x.item.wav_sha,
            &[],
            true
        )
        .is_err());
        std::thread::sleep(std::time::Duration::from_millis(1100));
        decide_inner(
            d.path(),
            &b,
            &v,
            &u.id,
            &x.ticket,
            true,
            true,
            &x.item.wav_sha,
            &[[0, 1000]],
            true,
        )
        .unwrap();
        if !cfg!(feature = "s02-review-test") {
            assert!(resume(d.path(), &b, &v, "cache", &u.narration).is_err());
            assert!(list(d.path(), &b, &v).is_err());
            return;
        }
        assert!(decide_inner(
            d.path(),
            &b,
            &v,
            &u.id,
            &x.ticket,
            false,
            true,
            &x.item.wav_sha,
            &[[0, 1000]],
            true
        )
        .is_err());
        let Some(VoiceOutput::Course {
            wav: actual,
            review_id: Some(_),
            ..
        }) = resume(d.path(), &b, &v, "cache", &u.narration).unwrap()
        else {
            panic!()
        };
        assert_eq!(actual, wav);
        let dir = root(d.path(), false).unwrap().join(key(&b, &v).unwrap());
        fs::write(dir.join("course-000.dpapi"), b"foreign").unwrap();
        assert!(resume(d.path(), &b, &v, "cache", &u.narration).is_err());
        b.consent_epoch = "f".repeat(64);
        assert!(resume(d.path(), &b, &v, "cache", &u.narration)
            .unwrap()
            .is_none());
        persist(d.path(), &b, &v, "cache", &product, vec![captured()]).unwrap();
        // A legitimate pre-coverage decision is immutable history. An old approval
        // needs fresh listening; an old refusal remains binding.
        let parent = root(d.path(), false).unwrap();
        let k = key(&b, &v).unwrap();
        let dir = parent.join(&k);
        let original = saved(&parent, &k).unwrap().unwrap().1.segments.remove(0);
        let legacy = Decision {
            accepted: true,
            at_ms: timestamp(),
            reviewer: "TEST_ONLY legacy".into(),
            basis: "old fixture".into(),
            wav_sha: original.wav_sha.clone(),
            alignment_sha: original.alignment_sha.clone(),
            key: k.clone(),
            segment: original.id.clone(),
        };
        let old_path = dir.join(format!("decision-{}.dpapi", original.id));
        let bytes = seal(DECISION_DOMAIN, &serde_json::to_vec(&legacy).unwrap()).unwrap();
        write_new(&old_path, &bytes).unwrap();
        assert_eq!(list(d.path(), &b, &v).unwrap()[0].decision, "pending");
        let y = playback(d.path(), &b, &v, &u.id).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1100));
        decide_inner(
            d.path(),
            &b,
            &v,
            &u.id,
            &y.ticket,
            false,
            true,
            &y.item.wav_sha,
            &[[0, 1000]],
            true,
        )
        .unwrap();
        assert!(playback(d.path(), &b, &v, &u.id).is_err());
        assert_eq!(fs::read(&old_path).unwrap(), bytes);
        assert_eq!(list(d.path(), &b, &v).unwrap()[0].decision, "rejected");
        b.consent_epoch = "d".repeat(64);
        persist(d.path(), &b, &v, "cache", &product, vec![captured()]).unwrap();
        let k = key(&b, &v).unwrap();
        let refusal = Decision {
            accepted: false,
            key: k.clone(),
            ..legacy
        };
        write_new(
            &parent
                .join(k)
                .join(format!("decision-{}.dpapi", original.id)),
            &seal(DECISION_DOMAIN, &serde_json::to_vec(&refusal).unwrap()).unwrap(),
        )
        .unwrap();
        assert_eq!(list(d.path(), &b, &v).unwrap()[0].decision, "rejected");
        assert!(resume(d.path(), &b, &v, "cache", &u.narration).is_err());
    }
}
