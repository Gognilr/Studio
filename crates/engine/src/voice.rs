//! Local-only speech entry point. The caller supplies text and an in-memory
//! authorization revision, never a command, profile file, output path or a receipt.
use crate::{
    registry::sha256_hex, run_managed_command, speaker::ActiveVoice, ManagedCommand, RunnerError,
    RunnerOptions, SpeakerRegistry,
};
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
};
use studio_media::{
    audio_export::{decode_pcm16, mono_wave, EngineAudioReport},
    speech::{plan_offline_units, OfflineUnit},
    verify_standalone_audio, AudioExportInput, AudioExportReceipt,
};
use tempfile::Builder;

#[path = "preview_worker.rs"]
mod preview_worker;

const CLI: &str = "app/cli.py";
const GUARD: &str = "skill/training-voice-producer/scripts/receipt_guard.py";
const PYTHON: &str = "runtime/python/python.exe";
const T2S: &str = "732f94e63b148066e24c7f9d2637f3374083e637635f07fbdb695dee20ddbe1f";
const VITS: &str = "924fdccaa3c574bf139c25c9759aa1ed3b3f99e19a7c529ee996c2bc17663695";
const MIB: usize = 1024 * 1024;
const BAD_RECEIPT: &str = "配音记录与本次输入不一致，未交付任何音频。";
const REVOKED: &str = "讲师未授权、已撤销或版本已变更，请重新选择本机授权录音。";
const IO: &str = "离线配音工作目录不可用，请检查本机磁盘、写入权限和可用空间。";

// Trust roots for this build, checked for drift against the repository manifests in tests.
// No need to ship 5 MiB of redundant JSON in the desktop application.
const PINNED: &[(&str, &str)] = &[
    (PYTHON,"10d845f50a2af64e3500bb2fcb348b5bc98a75d8ddada63e45ba1da6a1fc79d1"),
    ("runtime/python/python312.dll","c19758a4dfccc35b5f4da513945dfab85e70bed8cdbf4bc25587662fa7f457d2"),
    (CLI,"eeac367190bac2dbf440481e1d61fef7b9e7a6f00a6955757f1dbeba7db74972"),
    ("app/speech_engine.py","cad040c762db04c19ca051556e44d03bfacb7ad19dfde09594f05822ff0d2801"),
    (GUARD,"ddbddffcadcd3cdd37080aecfe24f598736c8b4fae5ac8486d90b594a9e16da2"),
    ("runtime/ffmpeg/bin/ffmpeg.exe","09948d4cdd0650da6ff5a87577469f2a218dc2615ae379f8f734d24c49de0f73"),
    ("runtime/ffmpeg/bin/ffprobe.exe","a6618e99bb58869ded3c6f37b53aa1a8d701c3591dbb7b5b317d47369c112be2"),
    ("runtime/GPT-SoVITS/GPT_SoVITS/TTS_infer_pack/TTS.py","cdc51d91d13649274f1d75b81566239e82660053140627a2d5454b5945d07161"),
    ("runtime/GPT-SoVITS/GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s1bert25hz-5kh-longer-epoch=12-step=369668.ckpt",T2S),
    ("runtime/GPT-SoVITS/GPT_SoVITS/pretrained_models/gsv-v2final-pretrained/s2G2333k.pth",VITS),
];

/// Use only the application's own resources, or the build checkout for debug.
/// The launch directory, PATH, project JSON and renderer paths are not consulted.
struct VerifiedPins {
    files: Vec<(&'static str, same_file::Handle)>,
}
impl VerifiedPins {
    fn check_paths(&self, root: &Path) -> Result<(), String> {
        for (rel, handle) in &self.files {
            let path = root.join(rel);
            // Windows leases deny writes and deletion. Identity also rejects a
            // remapped path; timestamps/length are deliberately not a trust root.
            if path.canonicalize().ok().as_ref() != Some(&path)
                || same_file::Handle::from_path(&path).ok().as_ref() != Some(handle)
            {
                return Err(format!("离线组件已变更：{rel}；已停止试听。"));
            }
            #[cfg(not(windows))]
            {
                // Other targets do not have mandatory Windows share locks.
                let mut file = fs::File::open(&path).map_err(|_| IO)?;
                let mut hash = Sha256::new();
                std::io::copy(&mut file, &mut hash).map_err(|_| IO)?;
                if !PINNED
                    .iter()
                    .any(|(r, h)| r == rel && *h == hex::encode(hash.clone().finalize()))
                {
                    return Err(format!("离线组件校验失败：{rel}。"));
                }
            }
        }
        Ok(())
    }
}
fn runtime_root(resources: &Path) -> Result<PathBuf, String> {
    pinned_runtime(resources).map(|(root, _)| root)
}
fn pinned_runtime(resources: &Path) -> Result<(PathBuf, VerifiedPins), String> {
    let mut roots = vec![resources.to_path_buf()];
    if cfg!(debug_assertions) {
        roots.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."));
    }
    for base in roots {
        let Ok(base) = base.canonicalize() else {
            continue;
        };
        let root = base.join("engines/TrainingVoiceOffline");
        if !root.exists() {
            continue;
        }
        if root.canonicalize().map_err(|_| IO)? != root {
            return Err("拒绝使用重定向的离线配音引擎目录。".into());
        }
        let mut files = Vec::with_capacity(PINNED.len());
        for &(rel, expected) in PINNED {
            let path = root.join(rel);
            let missing = || {
                format!("本机离线配音组件缺失或不可读：{rel}。请补齐 TrainingVoiceOffline 运行包。")
            };
            if path.canonicalize().map_err(|_| missing())? != path {
                return Err(format!("离线组件路径已被重定向：{rel}"));
            }
            let mut options = fs::OpenOptions::new();
            options.read(true);
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(1);
            }
            let mut file = options.open(&path).map_err(|_| missing())?;
            let mut digest = Sha256::new();
            std::io::copy(&mut file, &mut digest).map_err(|_| missing())?;
            if hex::encode(digest.finalize()) != expected {
                return Err(format!("离线组件校验不匹配：{rel}。已停止合成。"));
            }
            files.push((
                rel,
                same_file::Handle::from_file(file).map_err(|_| missing())?,
            ));
        }
        return Ok((root, VerifiedPins { files }));
    }
    Err("未安装 TrainingVoiceOffline 离线配音引擎。".into())
}

/// Strip Windows verbatim prefix (`\\?\`) before passing canonical paths to external tools
/// such as Python/ctranslate2, FFmpeg, or FreeType, while keeping canonical checks intact.
fn strip_windows_verbatim(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(s) = path.to_str() {
            if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
                return PathBuf::from(format!(r"\\{rest}"));
            }
            if let Some(rest) = s.strip_prefix(r"\\?\") {
                return PathBuf::from(rest);
            }
        }
    }
    path.to_path_buf()
}

/// Locate only integrity-pinned, bundled production media tools.
pub fn production_media_tools(resources: &Path) -> Result<(PathBuf, PathBuf), String> {
    let root = runtime_root(resources)?;
    Ok((
        strip_windows_verbatim(&root.join("runtime/ffmpeg/bin/ffmpeg.exe")),
        strip_windows_verbatim(&root.join("runtime/ffmpeg/bin/ffprobe.exe")),
    ))
}

/// Quiz pictures require the same pinned local Python and fixed Windows system
/// fonts; neither the course JSON nor renderer can name executables/fonts.
pub fn production_quiz_tools(resources: &Path) -> Result<(PathBuf, PathBuf, PathBuf), String> {
    #[cfg(not(target_os = "windows"))]
    {
        let _ = resources;
        Err("问答卡生产需要 Windows 本机微软雅黑字体".into())
    }
    #[cfg(target_os = "windows")]
    {
        let root = runtime_root(resources)?;
        let system =
            PathBuf::from(std::env::var_os("SystemRoot").ok_or("无法定位 Windows 系统字体")?)
                .canonicalize()
                .map_err(|_| "无法定位 Windows 系统字体")?;
        let fonts = system.join("Fonts");
        if fonts.canonicalize().map_err(|_| "系统字体目录缺失")? != fonts {
            return Err("系统字体目录重定向，未生成问答卡".into());
        }
        let file = |name: &str| -> Result<PathBuf, String> {
            let p = fonts.join(name);
            if !p.is_file() || p.canonicalize().map_err(|_| "微软雅黑字体缺失")? != p {
                return Err("缺少真实 Windows 微软雅黑字体或字体路径被重定向".into());
            }
            Ok(p)
        };
        Ok((
            strip_windows_verbatim(&root.join(PYTHON)),
            strip_windows_verbatim(&file("msyh.ttc")?),
            strip_windows_verbatim(&file("msyhbd.ttc")?),
        ))
    }
}

pub enum VoiceMode {
    Preview,
    Standalone,
}

pub struct VoiceRequest<'a> {
    pub speaker_id: &'a str,
    pub speaker_rev: u32,
    pub script: &'a str,
    pub glossary: &'a str,
    pub speed: f64,
    pub mode: VoiceMode,
}

#[derive(Debug, Serialize)]
pub struct PublishedAudio {
    #[serde(flatten)]
    pub receipt: AudioExportReceipt,
    pub speaker_id: String,
    pub speaker_rev: u32,
    pub output_dir: PathBuf,
    verified: bool,
}

/// Timing supplied only by the checked offline ASR receipt, relative to the
/// exact reassembled course WAV. Never accepted from an IPC caller.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct AlignedCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

pub enum VoiceOutput {
    Course {
        wav: Vec<u8>,
        wav_sha256: String,
        cues: Vec<AlignedCue>,
        char_times_ms: Vec<u64>,
        duration_ms: u64,
    },
    Preview {
        wav: Vec<u8>,
        duration_ms: u64,
        needs_review: bool,
    },
    Standalone(PublishedAudio),
}

fn write_json(path: &Path, value: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|_| BAD_RECEIPT)?;
    fs::write(path, bytes).map_err(|_| IO.into())
}

fn read_output(dir: &Path, name: &str, limit: usize) -> Result<Vec<u8>, String> {
    let path = dir.join(name);
    let wanted = dir.canonicalize().map_err(|_| BAD_RECEIPT)?.join(name);
    let missing = || format!("离线引擎缺少有效输出：{name}");
    if path.canonicalize().map_err(|_| missing())? != wanted {
        return Err(BAD_RECEIPT.into());
    }
    let file = fs::File::open(path).map_err(|_| missing())?;
    let meta = file.metadata().map_err(|_| missing())?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > limit as u64 {
        return Err(missing());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| missing())?;
    if bytes.len() as u64 != meta.len() {
        return Err(missing());
    }
    Ok(bytes)
}

fn read_json(dir: &Path, name: &str) -> Result<Value, String> {
    serde_json::from_slice(&read_output(dir, name, 4 * MIB)?).map_err(|_| BAD_RECEIPT.into())
}

struct Session<'a> {
    root: &'a Path,
    work: &'a Path,
    voice: &'a ActiveVoice,
}

impl Session<'_> {
    async fn run(&self, stage: ManagedCommand) -> Result<String, String> {
        use ManagedCommand::*;
        let speaker = self.work.join("speaker/speaker.json");
        let script = self.work.join("script.json");
        let out = self.work.join("session");
        let cli = self.root.join(CLI);
        let guard = self.root.join(GUARD);
        let recordings = self.work.join("recordings.json");
        let path = |p: &Path| strip_windows_verbatim(p).to_string_lossy().into_owned();
        let mut args = vec!["-I".into(), "-B".into(), "-X".into(), "utf8".into()];
        let (name, timeout, receipt) = match stage {
            AudioSelftest => {
                args.extend([path(&cli), "selftest".into()]);
                ("组件自检", 180, None)
            }
            VoiceEnrol => {
                args.extend([
                    path(&cli),
                    "enrol".into(),
                    "--recordings".into(),
                    path(&recordings),
                    "--speaker-id".into(),
                    self.voice.profile.id.clone(),
                    "--out".into(),
                    path(&self.work.join("speaker")),
                    "--consented".into(),
                ]);
                ("核对参考录音", 300, Some(speaker))
            }
            VoiceGenerate | VoiceReceiptGuard => {
                if stage == VoiceGenerate {
                    args.extend([path(&cli), "generate".into()]);
                } else {
                    args.push(path(&guard));
                }
                args.extend([
                    "--speaker".into(),
                    path(&speaker),
                    "--script".into(),
                    path(&script),
                    "--out".into(),
                    path(&out),
                ]);
                if stage == VoiceGenerate {
                    ("生成与转写", 14400, Some(out.join("course.json")))
                } else {
                    ("回执校验", 600, None)
                }
            }
            VoiceExport => {
                args.extend([path(&cli), "export".into(), "--out".into(), path(&out)]);
                ("导出与解码", 1800, Some(out.join("report/audio_qc.json")))
            }
            _ => return Err("未知配音步骤。".into()),
        };
        if *self.voice.cancellation.borrow() {
            return Err(REVOKED.into());
        }
        let result = run_managed_command(
            RunnerOptions {
                command: stage,
                executable: strip_windows_verbatim(&self.root.join(PYTHON)),
                args,
                cwd: strip_windows_verbatim(self.root),
                timeout_ms: timeout * 1000,
                max_log_bytes: 64 * 1024,
                expected_receipt: receipt,
            },
            Some(self.voice.cancellation.clone()),
        )
        .await
        .map_err(|e| match e {
            RunnerError::Cancelled => REVOKED.to_string(),
            RunnerError::Timeout(_) => format!("离线配音「{name}」超时，请缩短讲稿后重试。"),
            // Engine tracebacks can contain the recording text, transcript or private paths.
            _ => format!("离线配音「{name}」失败，请核对本机 CPU 模型、运行依赖与目录权限。"),
        })?;
        if *self.voice.cancellation.borrow() {
            return Err(REVOKED.into());
        }
        Ok(result.stdout)
    }
}

fn check_selftest(stdout: &str, root: &Path) -> Result<(), String> {
    // A stale selftest_result.json from another invocation is not proof.
    let report: Value = stdout
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str(line).ok())
        .ok_or("没有收到本次本机自检的结果。")?;
    let matches_path = |key: &str, expected: &Path| {
        report[key]
            .as_str()
            .and_then(|p| Path::new(p).canonicalize().ok())
            .is_some_and(|p| p == expected)
    };
    if report["status"] != "PASSED"
        || report["device"] != "cpu"
        || report["models_local"] != true
        || report["modules_from_bundle"] != true
        || report["network_socket_connections"] != "blocked"
        || report["downloads"] != 0
        || !matches_path("root", root)
        || !matches_path("base_prefix", &root.join("runtime/python"))
    {
        return Err("本机离线自检未通过，不能使用外部运行时或在线模型。".into());
    }
    Ok(())
}

fn check_enrolment(work: &Path, voice: &ActiveVoice) -> Result<(), String> {
    let sp = read_json(work, "speaker/speaker.json")?;
    let reference = read_output(work, "speaker/references/neutral.wav", 8 * MIB)?;
    validate_enrolment(&sp, &reference, voice)
}

fn validate_enrolment(sp: &Value, reference: &[u8], voice: &ActiveVoice) -> Result<(), String> {
    let r = &sp["references"]["neutral"];
    let decoded = decode_pcm16(reference).map_err(|e| e.to_string())?;
    if sp["status"] != "READY"
        || sp["voice_consent"] != true
        || sp["speaker_id"] != voice.profile.id
        || sp["references"].as_object().map(|refs| refs.len()) != Some(1)
        || r["file"] != "references/neutral.wav"
        || r["text_reviewed"] != true
        || r["prompt_text"] != voice.profile.reference_text
        || r["source_sha256"] != voice.profile.reference_audio_sha256
        || r["sha256"] != sha256_hex(reference)
        || decoded.rate != 32000
        || decoded.channels != 1
        || !(96000..=320000).contains(&decoded.frames)
    {
        return Err("引擎处理后的参考录音与授权时的录音或文字不一致。".into());
    }
    Ok(())
}

struct CheckedUnits {
    samples: Vec<u8>,
    rate: u32,
    needs_review: bool,
    export_frames: u64,
    cues: Vec<AlignedCue>,
    char_times_ms: Vec<u64>,
}

/// Validate ASR timing against the original PCM samples (not a reported
/// duration). Python's aligned cue text may insert line wraps only; exact
/// source characters, boundaries and ordered timestamps must survive.
fn aligned_cues(
    subtitle: &Value,
    narration: &str,
    pcm: &studio_media::audio_export::Pcm16<'_>,
    offset_frames: u64,
) -> Result<(Vec<AlignedCue>, Vec<u64>), String> {
    let duration = pcm.frames as f64 / f64::from(pcm.rate);
    let claimed = subtitle["seconds"].as_f64().ok_or(BAD_RECEIPT)?;
    if (claimed - duration).abs() > 0.001 || !claimed.is_finite() {
        return Err(BAD_RECEIPT.into());
    }
    let checked_time = |v: &Value| -> Result<f64, String> {
        let t = v.as_f64().ok_or(BAD_RECEIPT)?;
        if !t.is_finite() || t < 0.0 || t > duration + 0.000_001 {
            return Err(BAD_RECEIPT.into());
        }
        Ok(t.min(duration))
    };
    let char_times = subtitle["char_times"].as_array().ok_or(BAD_RECEIPT)?;
    if char_times.len() != narration.chars().count() + 1 || checked_time(&char_times[0])? > 0.001 {
        return Err(BAD_RECEIPT.into());
    }
    let mut last = 0.0;
    for t in char_times {
        let t = checked_time(t)?;
        if t < last {
            return Err(BAD_RECEIPT.into());
        }
        last = t;
    }
    if last < duration - 0.001 {
        return Err(BAD_RECEIPT.into());
    }
    let mut result = Vec::new();
    let mut combined = String::new();
    let to_ms = |t: f64| ((offset_frames as f64 / f64::from(pcm.rate) + t) * 1000.0).floor() as u64;
    let mut previous = 0.0;
    let mut position = 0usize;
    for raw in subtitle["cues"].as_array().ok_or(BAD_RECEIPT)? {
        let start = checked_time(&raw["start"])?;
        let end = checked_time(&raw["end"])?;
        let text = raw["text"].as_str().ok_or(BAD_RECEIPT)?;
        let source = text.replace('\n', "");
        let next = position + source.chars().count();
        if next >= char_times.len()
            || source.trim().is_empty()
            || text.contains('\r')
            || text.contains("-->")
            || text.lines().count() > 2
            || text
                .lines()
                .any(|l| l.trim().is_empty() || l.chars().count() > 28)
            || start < previous
            || end <= start
            || (checked_time(&char_times[position])? - start).abs() > 0.001
            || (checked_time(&char_times[next])? - end).abs() > 0.001
            || to_ms(end) <= to_ms(start)
        {
            return Err(BAD_RECEIPT.into());
        }
        position = next;
        previous = end;
        combined.push_str(&source);
        result.push(AlignedCue {
            start_ms: to_ms(start),
            end_ms: to_ms(end),
            text: text.to_owned(),
        });
    }
    if result.is_empty() || combined != narration || previous < duration - 0.001 {
        return Err(BAD_RECEIPT.into());
    }
    let times = char_times
        .iter()
        .map(|v| checked_time(v).map(to_ms))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((result, times))
}

fn check_units(
    out: &Path,
    units: &[OfflineUnit],
    speaker_id: &str,
    preview: bool,
    precise: bool,
) -> Result<CheckedUnits, String> {
    let mut checked = CheckedUnits {
        samples: Vec::new(),
        rate: 0,
        needs_review: false,
        export_frames: 0,
        cues: Vec::new(),
        char_times_ms: Vec::new(),
    };
    for u in units {
        let id = &u.id;
        let audio = read_output(out, &format!("voice/{id}.wav"), 32 * MIB)?;
        let voice = read_json(out, &format!("voice/{id}.json"))?;
        let subtitle = read_json(out, &format!("subtitle/{id}.json"))?;
        let pcm = decode_pcm16(&audio).map_err(|e| e.to_string())?;
        let sha = sha256_hex(&audio);
        if voice["speaker_id"] != speaker_id
            || voice["sha256"] != sha
            || voice["rate"] != pcm.rate
            || voice["reference"] != "neutral"
            || voice["model_hash"] != json!([T2S, VITS])
            || voice["request"]["text"] != u.tts_input
            || voice["request"]["speed_factor"].as_f64() != Some(u.speed)
            || subtitle["audio_sha256"] != sha
            || subtitle["narration"] != u.narration
            || subtitle["signal_ok"] != true
            || pcm.channels != 1
            || (checked.rate != 0 && checked.rate != pcm.rate)
        {
            return Err(format!("第 {id} 段音频、来源或对齐检查未通过。"));
        }
        let needs_review = subtitle["needs_speech_review"]
            .as_bool()
            .ok_or(BAD_RECEIPT)?;
        if needs_review && (!preview || precise) {
            return Err(format!(
                "第 {id} 段转写与读音不一致，需核对讲稿或词表后重新生成，未导出。"
            ));
        }
        checked.needs_review |= needs_review;
        checked.rate = pcm.rate;
        // scipy.signal.resample_poly produces ceil(in_frames * up / down) frames.
        checked.export_frames += (pcm.frames * 48_000).div_ceil(u64::from(pcm.rate))
            + (u.pause_after * 48_000.0).round() as u64;
        if precise {
            let offset_frames = checked.samples.len() as u64 / 2;
            let (cues, times) = aligned_cues(&subtitle, &u.narration, &pcm, offset_frames)
                .map_err(|_| format!("第 {id} 段 ASR 字幕文本或时间与真实 PCM 不一致"))?;
            checked.cues.extend(cues);
            // The boundary at the next block's first character belongs to
            // that block, including the exact inserted PCM silence offset.
            if !checked.char_times_ms.is_empty() {
                checked.char_times_ms.pop();
            }
            checked.char_times_ms.extend(times);
        }
        if preview {
            let gap = (u.pause_after * f64::from(pcm.rate)).round() as usize * 2;
            if checked.samples.len() + pcm.data.len() + gap > 32 * MIB {
                return Err("本段试听过长，请先拆分讲稿。".into());
            }
            checked.samples.extend_from_slice(pcm.data);
            checked.samples.resize(checked.samples.len() + gap, 0);
        }
    }
    Ok(checked)
}

fn stage_export(
    out: &Path,
    exports: &Path,
    req: &VoiceRequest<'_>,
    units: &[OfflineUnit],
    frames: u64,
) -> Result<(tempfile::TempDir, PublishedAudio), String> {
    let report: EngineAudioReport =
        serde_json::from_value(read_json(out, "report/audio_qc.json")?).map_err(|_| BAD_RECEIPT)?;
    let wav = read_output(out, "output/完整配音.wav", 768 * MIB)?;
    let mp3 = read_output(out, "output/完整配音.mp3", 192 * MIB)?;
    let transcript = read_output(out, "output/讲稿.txt", 2 * MIB)?;
    let expected = units
        .iter()
        .map(|u| u.narration.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    // The bundled CLI writes a text-mode stream, so Windows expands LF to CRLF.
    if (transcript != expected.as_bytes()
        && transcript != expected.replace('\n', "\r\n").as_bytes())
        || decode_pcm16(&wav).map_err(|e| e.to_string())?.frames != frames
    {
        return Err(BAD_RECEIPT.into());
    }
    let receipt = verify_standalone_audio(&AudioExportInput {
        report: &report,
        wav: &wav,
        mp3: &mp3,
        speaker_id: req.speaker_id,
        full_script: req.script,
        unit_count: units.len(),
    })
    .map_err(|e| e.to_string())?;
    fs::create_dir_all(exports).map_err(|_| IO)?;
    let dir = Builder::new()
        .prefix("Studio-Audio-")
        .tempdir_in(exports)
        .map_err(|_| IO)?;
    let published = PublishedAudio {
        receipt,
        speaker_id: req.speaker_id.to_owned(),
        speaker_rev: req.speaker_rev,
        output_dir: dir.path().to_path_buf(),
        verified: false,
    };
    for (name, bytes) in [
        ("完整配音.wav", wav.as_slice()),
        ("完整配音.mp3", mp3.as_slice()),
        ("讲稿.txt", req.script.as_bytes()),
    ] {
        fs::write(dir.path().join(name), bytes).map_err(|_| IO)?;
        let mut file = fs::File::open(dir.path().join(name)).map_err(|_| IO)?;
        let mut digest = Sha256::new();
        std::io::copy(&mut file, &mut digest).map_err(|_| IO)?;
        if hex::encode(digest.finalize()) != sha256_hex(bytes) {
            return Err(BAD_RECEIPT.into());
        }
    }
    Ok((dir, published))
}

#[cfg(test)]
static TEST_SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

static VOICE_BUSY: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

pub async fn synthesize(
    resources: &Path,
    data: &Path,
    registry: &Mutex<SpeakerRegistry>,
    request: VoiceRequest<'_>,
) -> Result<VoiceOutput, String> {
    synthesize_controlled(resources, data, registry, request, None).await
}

pub struct CourseVoiceControls<'a> {
    pub cache_scope: &'a str,
    pub subtitle_text: &'a str,
    pub temperature: f64,
    pub seed: u32,
    pub critical_phrases: &'a [String],
    pub protected_terms: &'a [String],
}

/// Course units use the same pinned offline engine and receipt verification as
/// existing standalone/preview workflows. Production accepts the returned WAV
/// only when the receipt has no speech review flags.
pub async fn synthesize_course_unit(
    resources: &Path,
    data: &Path,
    registry: &Mutex<SpeakerRegistry>,
    request: VoiceRequest<'_>,
    controls: CourseVoiceControls<'_>,
) -> Result<VoiceOutput, String> {
    if !matches!(request.mode, VoiceMode::Preview)
        || !controls.temperature.is_finite()
        || !(0.05..=1.5).contains(&controls.temperature)
    {
        return Err("课程语音参数无效".into());
    }
    synthesize_controlled(resources, data, registry, request, Some(controls)).await
}

const COURSE_SEAL_DOMAIN: &[u8] = b"Studio-current-course-voice-v1";
#[derive(serde::Serialize, serde::Deserialize)]
struct VoiceReceipt {
    key: String,
    wav_sha256: String,
    cues: Vec<AlignedCue>,
    char_times_ms: Vec<u64>,
    duration_ms: u64,
}
fn course_cache_key(
    controls: &CourseVoiceControls<'_>,
    request: &VoiceRequest<'_>,
    voice: &ActiveVoice,
) -> Result<String, String> {
    if controls.cache_scope.len() != 64
        || !controls.cache_scope.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("语音缓存范围不合法".into());
    }
    Ok(sha256_hex(
        &serde_json::to_vec(&(
            "studio-course-voice-v1",
            PINNED,
            controls.cache_scope,
            controls.subtitle_text,
            request.script,
            request.glossary,
            request.speed,
            controls.temperature,
            controls.seed,
            controls.critical_phrases,
            controls.protected_terms,
            &voice.profile.reference_audio_sha256,
            &voice.profile.reference_text,
        ))
        .map_err(|_| BAD_RECEIPT)?,
    ))
}
fn voice_cache_root(data: &Path, create: bool) -> Option<PathBuf> {
    let data = data.canonicalize().ok()?;
    let root = data.join("protected-course-voice");
    if create {
        match fs::create_dir(&root) {
            Ok(()) => (),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(_) => return None,
        }
    }
    (root.is_dir() && root.canonicalize().ok().as_ref() == Some(&root)).then_some(root)
}
fn parse_cached_voice(
    r: VoiceReceipt,
    wav: Vec<u8>,
    key: &str,
    narration: &str,
) -> Option<VoiceOutput> {
    let pcm = decode_pcm16(&wav).ok()?;
    let duration = (pcm.frames * 1000).div_ceil(u64::from(pcm.rate));
    if r.key != key
        || sha256_hex(&wav) != r.wav_sha256
        || pcm.channels != 1
        || duration != r.duration_ms
        || r.cues.is_empty()
        || r.cues
            .iter()
            .map(|c| c.text.replace('\n', ""))
            .collect::<String>()
            != narration
        || r.cues
            .iter()
            .any(|c| c.end_ms <= c.start_ms || c.end_ms > duration)
        || r.cues.windows(2).any(|w| w[0].end_ms > w[1].start_ms)
        || r.char_times_ms.len() != narration.chars().count() + 1
        || r.char_times_ms.windows(2).any(|w| w[0] > w[1])
        || r.char_times_ms.last().is_none_or(|&t| t > duration)
    {
        return None;
    }
    Some(VoiceOutput::Course {
        wav,
        wav_sha256: r.wav_sha256,
        cues: r.cues,
        char_times_ms: r.char_times_ms,
        duration_ms: r.duration_ms,
    })
}
fn load_course_voice(data: &Path, key: &str, narration: &str) -> Option<VoiceOutput> {
    let root = voice_cache_root(data, false)?;
    for entry in fs::read_dir(&root).ok()?.flatten().take(10000) {
        let path = entry.path();
        if !entry.file_name().to_string_lossy().starts_with(key)
            || !path.is_dir()
            || path.canonicalize().ok().as_ref() != Some(&path)
        {
            continue;
        }
        let Some(b) = studio_media::protected_cache::read_bounded(
            &path.join("voice.protected"),
            8 * MIB as u64,
        )
        .and_then(|b| studio_media::protected_cache::open(COURSE_SEAL_DOMAIN, &b)) else {
            continue;
        };
        let Ok(r) = serde_json::from_slice::<VoiceReceipt>(&b) else {
            continue;
        };
        let Ok(wav) = read_output(&path, "voice.wav", 32 * MIB) else {
            continue;
        };
        if let Some(v) = parse_cached_voice(r, wav, key, narration) {
            return Some(v);
        }
    }
    None
}
fn save_course_voice(data: &Path, key: &str, result: &VoiceOutput) {
    let VoiceOutput::Course {
        wav,
        wav_sha256,
        cues,
        char_times_ms,
        duration_ms,
    } = result
    else {
        return;
    };
    let receipt = VoiceReceipt {
        key: key.into(),
        wav_sha256: wav_sha256.clone(),
        cues: cues.clone(),
        char_times_ms: char_times_ms.clone(),
        duration_ms: *duration_ms,
    };
    let Ok(b) = serde_json::to_vec(&receipt) else {
        return;
    };
    let Some(protected) = studio_media::protected_cache::seal(COURSE_SEAL_DOMAIN, &b) else {
        return;
    };
    let Some(root) = voice_cache_root(data, true) else {
        return;
    };
    let Ok(dir) = Builder::new().prefix(key).tempdir_in(root) else {
        return;
    };
    let write = |name: &str, content: &[u8]| -> std::io::Result<()> {
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(dir.path().join(name))?;
        file.write_all(content)?;
        file.sync_all()
    };
    if write("voice.wav", wav).is_ok() && write("voice.protected", &protected).is_ok() {
        let _ = dir.keep();
    }
}

async fn synthesize_controlled(
    resources: &Path,
    data: &Path,
    registry: &Mutex<SpeakerRegistry>,
    request: VoiceRequest<'_>,
    controls: Option<CourseVoiceControls<'_>>,
) -> Result<VoiceOutput, String> {
    let _guard = VOICE_BUSY
        .try_lock()
        .map_err(|_| "本机已有配音任务运行，请稍后重试。")?;
    let mut units = plan_offline_units(request.script, request.glossary, request.speed)?;
    let precise = controls.is_some();
    if let Some(controls) = controls.as_ref() {
        if controls.subtitle_text.trim().is_empty()
            || controls.subtitle_text.contains(['\n', '\r', '\0'])
        {
            return Err("原稿字幕包含空文本或换行，请拆成独立课程语段".into());
        }
        if controls.subtitle_text != request.script {
            // One spoken block can safely retain the one authored subtitle
            // string. Multiple custom-reading blocks need an explicit mapping,
            // not guessed proportional splitting.
            if units.len() != 1 || controls.subtitle_text.chars().count() > 120 {
                return Err("自定义读音与原稿不同且超过单块限制，请拆分语段后重试".into());
            }
            units[0].narration = controls.subtitle_text.to_owned();
        }
    }
    let preview = matches!(request.mode, VoiceMode::Preview);
    if preview && request.script.chars().count() > 1800 {
        return Err("本段试听超过 1800 字，请先拆分。".into());
    }
    let voice = registry
        .lock()
        .map_err(|_| REVOKED)?
        .snapshot(request.speaker_id, request.speaker_rev)
        .map_err(|_| REVOKED)?;
    // The course internally also uses VoiceMode::Preview to request a WAV.
    // Only the explicit audition lane may omit ASR; final paths retain their guard.
    if preview && !precise {
        let output = preview_worker::render(resources, data, voice, units).await?;
        registry
            .lock()
            .map_err(|_| REVOKED)?
            .verify_active_for_job(request.speaker_id, request.speaker_rev)
            .map_err(|_| REVOKED)?;
        return Ok(output);
    }
    let resources = resources.to_path_buf();
    let root = tokio::task::spawn_blocking(move || runtime_root(&resources))
        .await
        .map_err(|_| IO)??;
    let cache_key = controls
        .as_ref()
        .map(|c| course_cache_key(c, &request, &voice))
        .transpose()?;
    if let (Some(key), Some(c)) = (&cache_key, controls.as_ref()) {
        if let Some(result) = load_course_voice(data, key, c.subtitle_text) {
            registry
                .lock()
                .map_err(|_| REVOKED)?
                .verify_active_for_job(request.speaker_id, request.speaker_rev)
                .map_err(|_| REVOKED)?;
            return Ok(result);
        }
    }
    // A failed runtime check or encrypted final-cache hit needs no second model.
    preview_worker::release_for_final().await?;
    fs::create_dir_all(data).map_err(|_| IO)?;
    let scratch = Builder::new()
        .prefix(".speech-")
        .tempdir_in(data)
        .map_err(|_| IO)?;
    let work = scratch.path();
    let session = Session {
        root: &root,
        work,
        voice: &voice,
    };
    let stdout = session.run(ManagedCommand::AudioSelftest).await?;
    check_selftest(&stdout, &root)?;
    // The private reference, enrolment, model paths and intermediate WAVs never
    // leave this per-run temporary directory, even for successful standalone jobs.
    let reference = work.join("reference.wav");
    fs::write(&reference, &voice.bytes).map_err(|_| IO)?;
    write_json(
        &work.join("recordings.json"),
        &json!({"recordings":[{
            "id":"neutral","file":reference,"text":voice.profile.reference_text,"text_confirmed":true
        }]}),
    )?;
    session.run(ManagedCommand::VoiceEnrol).await?;
    check_enrolment(work, &voice)?;
    let mut plan = json!({"title":"独立配音","units":units});
    if let Some(controls) = controls {
        for u in plan["units"].as_array_mut().ok_or(BAD_RECEIPT)? {
            u["temperature"] = json!(controls.temperature);
            u["seed"] = json!(controls.seed);
        }
        plan["critical_phrases"] = json!(controls.critical_phrases);
        plan["protected_terms"] = json!(controls.protected_terms);
    }
    write_json(&work.join("script.json"), &plan)?;
    session.run(ManagedCommand::VoiceGenerate).await?;
    let stdout = session.run(ManagedCommand::VoiceReceiptGuard).await?;
    let marker = format!("AUDIO_INPUTS_CURRENT {}", units.len());
    if !stdout.lines().any(|l| l.trim() == marker) || read_json(work, "script.json")? != plan {
        return Err(BAD_RECEIPT.into());
    }
    check_enrolment(work, &voice)?;
    let out = work.join("session");
    let checked = check_units(&out, &units, request.speaker_id, preview, precise)?;
    let result = if preview {
        let wav = mono_wave(checked.rate, &checked.samples).map_err(|e| e.to_string())?;
        let pcm = decode_pcm16(&wav).map_err(|e| e.to_string())?;
        let duration_ms = pcm.duration_ms();
        if precise {
            if checked.needs_review || checked.cues.last().is_none_or(|c| c.end_ms > duration_ms) {
                return Err(BAD_RECEIPT.into());
            }
            let duration_ms = (pcm.frames * 1000).div_ceil(u64::from(pcm.rate));
            VoiceOutput::Course {
                wav_sha256: sha256_hex(&wav),
                wav,
                cues: checked.cues,
                char_times_ms: checked.char_times_ms,
                duration_ms,
            }
        } else {
            VoiceOutput::Preview {
                wav,
                duration_ms,
                needs_review: checked.needs_review,
            }
        }
    } else {
        if checked.export_frames > 384 * MIB as u64 {
            return Err("输出过长，请分次生成。".into());
        }
        session.run(ManagedCommand::VoiceExport).await?;
        let (dir, mut receipt) = stage_export(
            &out,
            &data.join("audio-exports"),
            &request,
            &units,
            checked.export_frames,
        )?;
        let reg = registry.lock().map_err(|_| REVOKED)?;
        reg.verify_active_for_job(request.speaker_id, request.speaker_rev)
            .map_err(|_| REVOKED)?;
        receipt.verified = true;
        write_json(&dir.path().join("配音回执.json"), &receipt)?;
        let _ = dir.keep();
        return Ok(VoiceOutput::Standalone(receipt));
    };
    registry
        .lock()
        .map_err(|_| REVOKED)?
        .verify_active_for_job(request.speaker_id, request.speaker_rev)
        .map_err(|_| REVOKED)?;
    if let Some(key) = cache_key.as_ref() {
        save_course_voice(data, key, &result);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LegacySpeakerInput;
    use std::collections::BTreeMap;
    use tempfile::tempdir;

    fn synthetic_wav(rate: u32, seconds: u32) -> Vec<u8> {
        // Pure, non-voice square wave generated for parsing and receipt tests only.
        let samples = (0..rate * seconds)
            .flat_map(|i| if i % 40 < 20 { 2000_i16 } else { -2000_i16 }.to_le_bytes())
            .collect::<Vec<_>>();
        mono_wave(rate, &samples).unwrap()
    }

    fn recording() -> LegacySpeakerInput {
        LegacySpeakerInput {
            id: "test".into(),
            display_name: "fixture".into(),
            external_authorized_flag: false,
            reference_text: "合成音源，仅用于接口测试。".into(),
            reference_audio_bytes: synthetic_wav(8000, 4),
        }
    }

    fn request() -> VoiceRequest<'static> {
        VoiceRequest {
            speaker_id: "test",
            speaker_rev: 1,
            script: " 第一段。\r\n\r\nMCP　第二段。🍃\n",
            glossary: "MCP => M-C-P",
            speed: 1.0,
            mode: VoiceMode::Standalone,
        }
    }

    #[test]
    fn pins_match_shipped_manifests_and_checked_in_scripts() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = BTreeMap::new();
        for name in ["windows-cpu", "skills"] {
            let manifest: Value = serde_json::from_slice(
                &fs::read(root.join(format!("resources/runtime-manifest/{name}.json"))).unwrap(),
            )
            .unwrap();
            for row in manifest["files"].as_array().unwrap() {
                files.insert(
                    row["file"].as_str().unwrap().to_string(),
                    row["sha256"].as_str().unwrap().to_string(),
                );
            }
        }
        for &(name, hash) in PINNED {
            assert_eq!(files[name], hash, "incorrect pin: {name}");
            if !name.starts_with("runtime/") {
                assert_eq!(
                    sha256_hex(
                        &fs::read(root.join("engines/TrainingVoiceOffline").join(name)).unwrap()
                    ),
                    hash
                );
            }
        }
    }

    #[tokio::test]
    async fn ipc_engine_rejects_unregistered_revoked_missing_and_replaced_runtime_without_spawning()
    {
        let _serial = TEST_SERIAL.lock().await;
        let base = tempdir().unwrap();
        let assets = base.path().join("resources");
        let data = base.path().join("app-data");
        let runtime = assets.join("engines/TrainingVoiceOffline");
        fs::create_dir_all(&runtime).unwrap();
        let registry = Mutex::new(SpeakerRegistry::default());
        let run = || synthesize(&assets, &data, &registry, request());
        assert!(matches!(run().await,Err(ref e) if e==REVOKED));
        registry
            .lock()
            .unwrap()
            .import_with_attestation(recording(), true, "tester")
            .unwrap();
        assert!(matches!(run().await,Err(ref e) if e.contains("python.exe")));
        fs::create_dir_all(runtime.join("runtime/python")).unwrap();
        fs::write(runtime.join(PYTHON), b"not an interpreter").unwrap();
        assert!(matches!(run().await,Err(ref e) if e.contains("校验不匹配")));
        let started = registry.lock().unwrap().snapshot("test", 1).unwrap();
        registry.lock().unwrap().revoke("test").unwrap();
        assert!(*started.cancellation.borrow());
        assert!(matches!(run().await,Err(ref e) if e==REVOKED));
        assert!(!data.exists());
    }

    #[test]
    fn a_stale_selftest_receipt_is_never_used_as_the_current_process_result() {
        let base = tempdir().unwrap();
        let root = base.path().canonicalize().unwrap();
        let python = root.join("runtime/python");
        fs::create_dir_all(&python).unwrap();
        let report = json!({"status":"PASSED","device":"cpu","models_local":true,
            "modules_from_bundle":true,"network_socket_connections":"blocked","downloads":0,
            "root": root, "base_prefix": python});
        write_json(&root.join("selftest_result.json"), &report).unwrap();
        assert!(check_selftest("", &root).is_err());
        assert!(check_selftest(&report.to_string(), &root).is_ok());
        let mut changed = report;
        changed["downloads"] = json!(1);
        assert!(check_selftest(&changed.to_string(), &root).is_err());
    }

    #[test]
    fn recovered_voice_rejects_changed_content_scope_or_unsigned_receipt() {
        let folder = tempdir().unwrap();
        let wav = synthetic_wav(32000, 1);
        let receipt = || VoiceReceipt {
            key: "expected".into(),
            wav_sha256: sha256_hex(&wav),
            cues: vec![AlignedCue {
                start_ms: 0,
                end_ms: 1000,
                text: "原稿".into(),
            }],
            char_times_ms: vec![0, 500, 1000],
            duration_ms: 1000,
        };
        assert!(parse_cached_voice(receipt(), wav.clone(), "expected", "原稿").is_some());
        assert!(parse_cached_voice(receipt(), wav.clone(), "other", "原稿").is_none());
        assert!(parse_cached_voice(receipt(), wav.clone(), "expected", "改稿").is_none());
        let mut changed = wav.clone();
        *changed.last_mut().unwrap() ^= 1;
        assert!(parse_cached_voice(receipt(), changed, "expected", "原稿").is_none());
        let root = voice_cache_root(folder.path(), true).unwrap();
        let candidate = root.join("expected-forgery");
        fs::create_dir(&candidate).unwrap();
        fs::write(candidate.join("voice.wav"), &wav).unwrap();
        fs::write(
            candidate.join("voice.protected"),
            serde_json::to_vec(&receipt()).unwrap(),
        )
        .unwrap();
        assert!(load_course_voice(folder.path(), "expected", "原稿").is_none());
        let value = parse_cached_voice(receipt(), wav, "expected", "原稿").unwrap();
        save_course_voice(folder.path(), "expected", &value);
        assert_eq!(
            load_course_voice(folder.path(), "expected", "原稿").is_some(),
            cfg!(windows)
        );
    }

    #[test]
    fn course_asr_cues_bind_exact_text_and_sample_duration() {
        let wav = synthetic_wav(32000, 1);
        let pcm = decode_pcm16(&wav).unwrap();
        let mut receipt = json!({
            "seconds":1.0, "char_times":[0.0,0.25,0.5,0.75,1.0],
            "cues":[{"start":0.0,"end":0.5,"text":"甲乙"}, {"start":0.5,"end":1.0,"text":"丙丁"}]
        });
        let (cues, times) = aligned_cues(&receipt, "甲乙丙丁", &pcm, 32000).unwrap();
        assert_eq!(times, vec![1000, 1250, 1500, 1750, 2000]);
        assert_eq!(
            (cues[0].start_ms, cues[0].end_ms, cues[1].end_ms),
            (1000, 1500, 2000)
        );
        receipt["cues"][1]["text"] = json!("错误");
        assert!(aligned_cues(&receipt, "甲乙丙丁", &pcm, 0).is_err());
        receipt["cues"][1]["text"] = json!("丙丁");
        receipt["cues"][1]["start"] = json!(0.4);
        assert!(aligned_cues(&receipt, "甲乙丙丁", &pcm, 0).is_err());
        receipt["cues"][1]["start"] = json!(0.5);
        receipt["char_times"][4] = json!(1.01);
        assert!(aligned_cues(&receipt, "甲乙丙丁", &pcm, 0).is_err());
    }

    #[test]
    fn synthetic_units_are_limited_to_the_requested_voice_text_and_review_status() {
        let base = tempdir().unwrap();
        let dir = base.path();
        let units = plan_offline_units("第一段。", "", 1.0).unwrap();
        let u = &units[0];
        let wav = synthetic_wav(32000, 1);
        let sha = sha256_hex(&wav);
        fs::create_dir(dir.join("voice")).unwrap();
        fs::create_dir(dir.join("subtitle")).unwrap();
        fs::write(dir.join("voice/u0001.wav"), &wav).unwrap();
        let meta = json!({"speaker_id":"test","sha256":sha,"rate":32000,"reference":"neutral","model_hash":[T2S,VITS],
            "request":{"text":u.tts_input,"speed_factor":1.0}});
        write_json(&dir.join("voice/u0001.json"), &meta).unwrap();
        let mut subtitle = json!({"audio_sha256":sha,"narration":u.narration,"signal_ok":true,"needs_speech_review":true});
        let sub_path = dir.join("subtitle/u0001.json");
        write_json(&sub_path, &subtitle).unwrap();
        assert!(check_units(dir, &units, "test", false, false).is_err());
        assert!(check_units(dir, &units, "different", true, false).is_err());
        let preview = check_units(dir, &units, "test", true, false).unwrap();
        assert!(preview.needs_review);
        assert_eq!(preview.export_frames, 48000);
        assert_eq!(mono_wave(preview.rate, &preview.samples).unwrap(), wav);
        subtitle["signal_ok"] = json!(false);
        write_json(&sub_path, &subtitle).unwrap();
        assert!(check_units(dir, &units, "test", true, false).is_err());
        fs::write(dir.join("voice/u0001.wav"), b"RIFF$\0\0\0").unwrap();
        assert!(check_units(dir, &units, "test", true, false).is_err());
    }

    #[test]
    fn staged_output_preserves_exact_original_and_rejects_substitution() {
        let base = tempdir().unwrap();
        let out = base.path();
        let req = request();
        let units = plan_offline_units(req.script, req.glossary, req.speed).unwrap();
        fs::create_dir(out.join("report")).unwrap();
        fs::create_dir(out.join("output")).unwrap();
        let wav = synthetic_wav(48000, 1);
        // Frame envelope only. This cannot produce a verified receipt, since no
        // real FFmpeg decode or authorized production pipeline was run.
        let mut frame = [0u8; 576];
        frame[..4].copy_from_slice(&[0xff, 0xfb, 0xb4, 0xc0]);
        let bytes = frame.repeat(44);
        let mp3 = bytes.as_slice();
        let report = json!({"status":"AUDIO_QC_PASSED","speaker_id":"test","units":units.len(),
            "wav_sha256":sha256_hex(&wav),"mp3_sha256":sha256_hex(mp3),"seconds":1.0,
            "network_socket_connections":"blocked","downloads":0,"human_naturalness_acceptance_claimed":false});
        write_json(&out.join("report/audio_qc.json"), &report).unwrap();
        fs::write(out.join("output/完整配音.wav"), &wav).unwrap();
        fs::write(out.join("output/完整配音.mp3"), mp3).unwrap();
        fs::write(
            out.join("output/讲稿.txt"),
            req.script.replace('\n', "\r\n"),
        )
        .unwrap();
        let exports = out.join("exports");
        let run = || stage_export(out, &exports, &req, &units, 48000);
        let (dir, receipt) = run().unwrap();
        assert_eq!(receipt.receipt.duration_ms, 1000);
        assert_eq!(
            fs::read_to_string(dir.path().join("讲稿.txt")).unwrap(),
            req.script
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 3);
        assert!(!receipt.verified);
        drop(dir);
        fs::write(out.join("output/完整配音.mp3"), b"tampered").unwrap();
        assert!(run().is_err());
        fs::write(out.join("output/完整配音.mp3"), mp3).unwrap();
        fs::write(out.join("output/讲稿.txt"), "truncated").unwrap();
        assert!(run().is_err());
        assert_eq!(fs::read_dir(exports).unwrap().count(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn strips_windows_verbatim_prefix_for_child_processes() {
        assert_eq!(
            strip_windows_verbatim(Path::new(
                r"\\?\E:\GitHub\培训PPT\Studio\engines\TrainingVoiceOffline"
            )),
            PathBuf::from(r"E:\GitHub\培训PPT\Studio\engines\TrainingVoiceOffline")
        );
        assert_eq!(
            strip_windows_verbatim(Path::new(r"\\?\UNC\server\share\file.wav")),
            PathBuf::from(r"\\server\share\file.wav")
        );
        assert_eq!(
            strip_windows_verbatim(Path::new(r"E:\normal\path")),
            PathBuf::from(r"E:\normal\path")
        );
    }
}
