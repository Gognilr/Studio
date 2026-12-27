//! Native rendering from source-bound PNGs, optional validated native motion, and
//! validated narration WAVs. Unsupported visual plans must never be silently flattened. Subtitles require upstream source-bound ASR cues.
use crate::{build_srt, SrtCue};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex, OnceLock,
    },
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone, serde::Serialize)]
pub struct RelativeCue {
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct RenderScene {
    pub id: String,
    pub chapter: u32,
    pub image: PathBuf,
    pub wav: PathBuf,
    pub motion_video: Option<PathBuf>,
    /// Native rendering plan only: positions are relative to this verified unit.
    pub review_points: Vec<ReviewPoint>,
    pub narration: String,
    pub cues: Vec<RelativeCue>,
    pub pause_ms: u32,
    pub thinking_ms: u32,
}
#[derive(Debug)]
pub struct RenderedCourse {
    pub review_points: BTreeMap<String, Vec<ReviewPoint>>,
    pub files: Vec<(String, PathBuf)>,
    pub present_wav_unit_ids: Vec<String>,
    pub srt_content: String,
    pub duration_ms: u64,
}
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct ReviewPoint {
    pub label: String,
    pub time_ms: u64,
}
/// Read actual pixels without accepting a renderer, path, timestamp or image from the WebView.
pub fn actual_review_jpeg(ffmpeg: &Path, course: &Path, t: u64) -> Result<Vec<u8>, String> {
    let o = go(Command::new(regular(ffmpeg, false)?)
        .args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-ss",
            &format!("{:.3}", t as f64 / 1000.0),
            "-i",
        ])
        .arg(regular(course, false)?)
        .args([
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-an",
            "-vf",
            "scale=480:270",
            "-threads",
            "1",
            "-c:v",
            "mjpeg",
            "-q:v",
            "3",
            "-f",
            "image2pipe",
            "-",
        ]))?;
    if !o.stdout.starts_with(&[0xff, 0xd8])
        || !o.stdout.ends_with(&[0xff, 0xd9])
        || o.stdout.len() > 262144
    {
        return Err("unable to decode actual review frame".into());
    }
    Ok(o.stdout)
}
const CACHE_VERSION: &str = "native-motion-1080p25-pcm48-v4";
static NONCE: AtomicU64 = AtomicU64::new(0);
// The on-disk files are editable. Only digests registered by successful rendering
// in this process authorize reuse. On restart old files never become authority.
type CacheIndex = BTreeMap<(PathBuf, String), (PathBuf, String)>;
static TRUSTED_CACHE: OnceLock<Mutex<CacheIndex>> = OnceLock::new();
fn cache_index() -> &'static Mutex<CacheIndex> {
    TRUSTED_CACHE.get_or_init(|| Mutex::new(BTreeMap::new()))
}
pub(crate) const CLIP_SEAL_DOMAIN: &[u8] = b"Studio-native-clip-v1";
#[derive(serde::Serialize, serde::Deserialize)]
pub(crate) struct ProtectedClip {
    pub(crate) key: String,
    pub(crate) filename: String,
    pub(crate) digest: String,
}
fn restored_clip(cache: &Path, key: &str) -> Option<(PathBuf, String)> {
    for entry in fs::read_dir(cache).ok()?.flatten().take(10_000) {
        let path = entry.path();
        let name = path.file_name()?.to_str()?;
        if !name.starts_with(key) || !name.ends_with(".protected") {
            continue;
        }
        let Some(data) = crate::protected_cache::read_bounded(&path, 1024 * 1024)
            .and_then(|b| crate::protected_cache::open(CLIP_SEAL_DOMAIN, &b))
        else {
            continue;
        };
        let Ok(r) = serde_json::from_slice::<ProtectedClip>(&data) else {
            continue;
        };
        if r.key != key
            || r.filename != name.trim_end_matches(".protected").to_owned() + ".mkv"
            || r.digest.len() != 64
        {
            continue;
        }
        let p = cache.join(&r.filename);
        if p.canonicalize().ok().as_ref() == Some(&p) && sha(&p).ok().as_ref() == Some(&r.digest) {
            return Some((p, r.digest));
        }
    }
    None
}
struct RunDir {
    path: PathBuf,
    committed: bool,
}
impl Drop for RunDir {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn regular(path: &Path, directory: bool) -> Result<PathBuf, String> {
    let absolute = if path.is_absolute() {
        path.to_owned()
    } else {
        std::env::current_dir().map_err(err)?.join(path)
    };
    if absolute
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("parent traversal in render path".into());
    }
    for a in absolute.ancestors() {
        let meta = match fs::symlink_metadata(a) {
            Ok(m) => m,
            Err(e) if a != absolute && e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(err(e)),
        };
        if meta.file_type().is_symlink() {
            return Err("symbolic link in render path".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("reparse point in render path".into());
            }
        }
    }
    let meta = fs::metadata(&absolute).map_err(err)?;
    if if directory {
        !meta.is_dir()
    } else {
        !meta.is_file()
    } {
        return Err("invalid render path type".into());
    }
    fs::canonicalize(absolute).map_err(err)
}
fn makedir(p: &Path) -> Result<PathBuf, String> {
    if fs::symlink_metadata(p).is_ok() {
        return regular(p, true);
    }
    let parent = p.parent().ok_or("missing render directory parent")?;
    if !parent.as_os_str().is_empty() {
        makedir(parent)?;
    }
    fs::create_dir(p).map_err(err)?;
    regular(p, true)
}
fn sha(path: &Path) -> Result<String, String> {
    let mut h = Sha256::new();
    let mut f = fs::File::open(regular(path, false)?).map_err(err)?;
    let mut b = [0u8; 65536];
    loop {
        let n = f.read(&mut b).map_err(err)?;
        if n == 0 {
            break;
        }
        h.update(&b[..n]);
    }
    Ok(hex::encode(h.finalize()))
}
fn go(command: &mut Command) -> Result<Output, String> {
    let o =
        crate::bounded_tool::output(command, std::time::Duration::from_secs(1800)).map_err(err)?;
    if !o.status.success() {
        return Err(format!(
            "media subprocess failed ({}): {}",
            o.status,
            String::from_utf8_lossy(&o.stderr)
                .chars()
                .rev()
                .take(2000)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        ));
    }
    Ok(o)
}
fn probe(ffprobe: &Path, file: &Path) -> Result<Value, String> {
    let o = go(Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-show_streams",
            "-show_format",
            "-show_chapters",
            "-of",
            "json",
        ])
        .arg(file))?;
    serde_json::from_slice(&o.stdout).map_err(err)
}
fn number(v: &Value) -> Option<f64> {
    v.as_f64()
        .or_else(|| v.as_str()?.parse().ok())
        .filter(|v| v.is_finite())
}
fn duration(v: &Value) -> Result<f64, String> {
    number(&v["format"]["duration"])
        .filter(|x| *x > 0.0)
        .ok_or_else(|| "missing valid media duration".into())
}
fn stream<'a>(v: &'a Value, kind: &str) -> Result<&'a Value, String> {
    v["streams"]
        .as_array()
        .and_then(|ss| ss.iter().find(|s| s["codec_type"] == kind))
        .ok_or_else(|| format!("missing {kind} stream"))
}
fn wav_duration(ffmpeg: &Path, ffprobe: &Path, wav: &Path) -> Result<u64, String> {
    let p = probe(ffprobe, wav)?;
    if p["format"]["format_name"] != "wav"
        || !stream(&p, "audio")?["codec_name"]
            .as_str()
            .unwrap_or("")
            .starts_with("pcm_")
        || p["streams"].as_array().map(Vec::len) != Some(1)
    {
        return Err("expected standalone PCM WAV".into());
    }
    if measure_volume(ffmpeg, wav, None)? < -80.0 {
        return Err("narration WAV is effectively silent".into());
    }
    let ms = (duration(&p)? * 1000.0).ceil();
    if !(1.0..=3_600_000.0).contains(&ms) {
        return Err("unsupported narration duration".into());
    }
    Ok(ms as u64)
}
fn measure_volume(ffmpeg: &Path, path: &Path, range: Option<(u64, u64)>) -> Result<f64, String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-v", "info", "-xerror"]);
    let filter = if let Some((start, length)) = range {
        cmd.args(["-ss", &format!("{:.3}", start as f64 / 1000.0)]);
        format!(
            "atrim=duration={:.3},asetpts=PTS-STARTPTS,volumedetect",
            length as f64 / 1000.0
        )
    } else {
        "volumedetect".into()
    };
    cmd.arg("-i").arg(path);
    if let Some((_, length)) = range {
        cmd.args(["-t", &format!("{:.3}", length as f64 / 1000.0)]);
    }
    let o = go(cmd.args(["-map", "0:a:0", "-vn", "-af", &filter, "-f", "null", "-"]))?;
    let log = String::from_utf8_lossy(&o.stderr);
    let samples = log
        .lines()
        .filter_map(|line| {
            line.split_once("n_samples:")
                .and_then(|(_, v)| v.trim().parse::<u64>().ok())
        })
        .max()
        .unwrap_or(0);
    if samples == 0 {
        return Err("no decoded PCM samples to measure".into());
    }
    log.lines()
        .find_map(|line| {
            line.split_once("mean_volume:")
                .and_then(|(_, v)| v.split_whitespace().next()?.parse::<f64>().ok())
        })
        .filter(|v| v.is_finite())
        .ok_or_else(|| "failed to measure decoded audio".into())
}
fn verify(
    ffmpeg: &Path,
    ffprobe: &Path,
    path: &Path,
    expected: u64,
    chapters: usize,
) -> Result<(), String> {
    let p = probe(ffprobe, path)?;
    let v = stream(&p, "video")?;
    let a = stream(&p, "audio")?;
    if v["width"] != 1920
        || v["height"] != 1080
        || v["r_frame_rate"] != "25/1"
        || a["sample_rate"] != "48000"
        || a["channels"] != 1
        || (duration(&p)? - expected as f64 / 1000.0).abs() > 0.08
        || p["chapters"].as_array().map(Vec::len) != Some(chapters)
    {
        return Err("rendered media specification/duration/chapters mismatch".into());
    }
    let o = go(Command::new(ffmpeg)
        .args(["-hide_banner", "-v", "info", "-xerror", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "0:a:0",
            "-vf",
            "blackdetect=d=0:pix_th=0.02:pic_th=0.98",
            "-f",
            "null",
            "-",
        ]))?;
    if String::from_utf8_lossy(&o.stderr).contains("black_start:") {
        return Err("unexpected black frame detected".into());
    }
    Ok(())
}
#[cfg(windows)]
fn check_windows_work_dir(dir: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    // CreateProcessW may reject an extended-length child working directory.
    // Conservatively include the verbatim prefix, leaving room for the NUL.
    if dir.as_os_str().encode_wide().count() >= 260 {
        return Err("Windows 媒体工作目录过长；请将项目放入较短的本机目录后重试。".into());
    }
    Ok(())
}

fn fresh_dir(root: &Path) -> Result<PathBuf, String> {
    let ns = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(err)?
        .as_nanos();
    let p = root.join(format!(
        "render-{}-{}-{}",
        std::process::id(),
        ns,
        NONCE.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&p).map_err(err)?;
    regular(&p, true)
}
fn write_new(path: &Path, content: &[u8]) -> Result<(), String> {
    let mut f = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(err)?;
    f.write_all(content).map_err(err)?;
    f.sync_all().map_err(err)
}
struct Unit {
    scene: RenderScene,
    clip: PathBuf,
    speech: u64,
    total: u64,
    image_hash: String,
    wav_hash: String,
    motion_hash: Option<String>,
}
fn validate_cues(scene: &RenderScene, speech: Option<u64>) -> Result<(), String> {
    if scene.narration.trim().is_empty() || scene.cues.is_empty() {
        return Err("render requires verified ASR subtitle cues".into());
    }
    let mut last = 0;
    let mut joined = String::new();
    for cue in &scene.cues {
        let lines = cue.text.lines().collect::<Vec<_>>();
        if cue.start_ms < last
            || cue.end_ms <= cue.start_ms
            || speech.is_some_and(|n| cue.end_ms > n)
            || lines.is_empty()
            || lines.len() > 2
            || cue.text.trim() != cue.text
            || lines.iter().any(|l| {
                l.trim().is_empty()
                    || l.chars().count() > 28
                    || l.contains("-->")
                    || l.contains('\0')
            })
        {
            return Err("invalid ASR cue timing/text/line bounds".into());
        }
        joined.push_str(&cue.text.replace(['\r', '\n'], ""));
        last = cue.end_ms;
    }
    if joined != scene.narration.replace(['\r', '\n'], "") {
        return Err("ASR subtitle text differs from source narration".into());
    }
    Ok(())
}
fn track(units: &[Unit]) -> Result<String, String> {
    let mut cursor = 0;
    let mut cues = vec![];
    for u in units {
        for cue in &u.scene.cues {
            cues.push(SrtCue {
                index: cues.len() + 1,
                start_ms: cursor + cue.start_ms,
                end_ms: cursor + cue.end_ms,
                text: cue.text.clone(),
            });
        }
        if u.scene.thinking_ms > 0 {
            cues.push(SrtCue {
                index: cues.len() + 1,
                start_ms: cursor + u.speech + u.scene.pause_ms as u64,
                end_ms: cursor + u.total,
                text: "思考时间 · 需要讨论可暂停视频".into(),
            });
        }
        cursor += u.total;
    }
    Ok(build_srt(&cues))
}
fn mux(
    ffmpeg: &Path,
    ffprobe: &Path,
    dir: &Path,
    units: &[Unit],
    name: &str,
    metadata: Option<&Path>,
    chapters: usize,
) -> Result<(String, PathBuf), String> {
    // Generated relative filenames exclusively; no arbitrary concat protocol/path syntax.
    let concat = dir.join(format!("{name}.concat"));
    let mut lines = String::new();
    for u in units {
        let file = u
            .clip
            .file_name()
            .and_then(|x| x.to_str())
            .ok_or("invalid generated clip alias")?;
        let index = file
            .strip_prefix("unit-")
            .and_then(|f| f.strip_suffix(".mkv"));
        if u.clip.parent() != Some(dir)
            || !index.is_some_and(|s| s.len() == 6 && s.bytes().all(|c| c.is_ascii_digit()))
        {
            return Err("unexpected generated clip alias".into());
        }
        lines.push_str(&format!(
            "file '{file}'\nduration {:.3}\n",
            u.total as f64 / 1000.0
        ));
    }
    write_new(&concat, lines.as_bytes())?;
    let dst = dir.join(format!("{name}.mp4"));
    let mut cmd = Command::new(ffmpeg);
    cmd.current_dir(dir)
        .args([
            "-nostdin", "-v", "error", "-xerror", "-f", "concat", "-safe", "1", "-i",
        ])
        // Resolve segment names against the private working directory, not
        // against a Windows verbatim path interpreted as an FFmpeg URL.
        .arg(concat.file_name().ok_or("missing generated concat name")?);
    if let Some(m) = metadata {
        cmd.args(["-f", "ffmetadata", "-i"]).arg(m);
    }
    let captions = dir.join(format!("{name}-captions.srt"));
    write_new(&captions, track(units)?.as_bytes())?;
    cmd.args(["-sub_charenc", "UTF-8", "-f", "srt", "-i"])
        .arg(&captions);
    if metadata.is_some() {
        cmd.args(["-map_metadata", "1", "-map_chapters", "1"]);
    } else {
        cmd.args(["-map_metadata", "-1", "-map_chapters", "-1"]);
    }
    let caption_stream = if metadata.is_some() { "2:s:0" } else { "1:s:0" };
    go(cmd
        .args([
            "-map",
            "0:v:0",
            "-map",
            "0:a:0",
            "-map",
            caption_stream,
            "-c:s",
            "mov_text",
            "-metadata:s:s:0",
            "language=zho",
            "-disposition:s:0",
            "default",
            "-c:v",
            "copy",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-ar",
            "48000",
            "-ac",
            "1",
            "-movflags",
            "+faststart",
            "-n",
        ])
        .arg(&dst))?;
    verify(
        ffmpeg,
        ffprobe,
        &dst,
        units.iter().map(|u| u.total).sum(),
        chapters,
    )?;
    if stream(&probe(ffprobe, &dst)?, "subtitle")?["codec_name"] != "mov_text" {
        return Err("missing embedded source-bound subtitle stream".into());
    }
    // Measure actual encoded thinking audio away from AAC boundary transients.
    let mut cursor = 0u64;
    for u in units {
        if u.scene.thinking_ms > 160 {
            let start = cursor + u.speech + u.scene.pause_ms as u64 + 80;
            let length = u.scene.thinking_ms as u64 - 160;
            if measure_volume(ffmpeg, &dst, Some((start, length)))? > -55.0 {
                return Err("thinking interval contains unexpected audio".into());
            }
        }
        cursor += u.total;
    }
    Ok((format!("{name}.mp4"), dst))
}
/// The boundary callback is called before each unit and once before final assembly.
/// An error stops work immediately at that boundary; only verified unit cache is reusable.
pub fn render_course(
    work_dir: &Path,
    ffmpeg: &Path,
    ffprobe: &Path,
    scenes: &[RenderScene],
    on_boundary: impl FnMut(usize) -> Result<(), String>,
) -> Result<RenderedCourse, String> {
    render_cached(
        work_dir,
        None,
        None,
        RenderTools { ffmpeg, ffprobe },
        scenes,
        on_boundary,
        |_, _| Ok(()),
    )
}
/// Only the native worker supplies the per-project private cache directory. Outputs,
/// signed plans and human review remain revision/sequence specific, never cached together.
pub fn render_course_with_project_cache(
    work_dir: &Path,
    project_cache: &Path,
    ffmpeg: &Path,
    ffprobe: &Path,
    scenes: &[RenderScene],
    on_boundary: impl FnMut(usize) -> Result<(), String>,
) -> Result<RenderedCourse, String> {
    render_project_course(
        work_dir,
        project_cache,
        None,
        RenderTools { ffmpeg, ffprobe },
        scenes,
        on_boundary,
        |_, _| Ok(()),
    )
}
/// Chapter IDs remain the only filesystem names. Only frozen draft titles are used for metadata.
pub fn render_named_project_course(
    work_dir: &Path,
    project_cache: &Path,
    titles: &BTreeMap<u32, String>,
    ffmpeg: &Path,
    ffprobe: &Path,
    scenes: &[RenderScene],
    on_boundary: impl FnMut(usize) -> Result<(), String>,
) -> Result<RenderedCourse, String> {
    render_named_project_course_with_progress(
        work_dir,
        project_cache,
        titles,
        RenderTools { ffmpeg, ffprobe },
        scenes,
        on_boundary,
        |_, _| Ok(()),
    )
}
#[derive(Clone, Copy)]
pub struct RenderTools<'a> {
    pub ffmpeg: &'a Path,
    pub ffprobe: &'a Path,
}
pub fn render_named_project_course_with_progress(
    work_dir: &Path,
    project_cache: &Path,
    titles: &BTreeMap<u32, String>,
    tools: RenderTools<'_>,
    scenes: &[RenderScene],
    on_boundary: impl FnMut(usize) -> Result<(), String>,
    on_done: impl FnMut(usize, bool) -> Result<(), String>,
) -> Result<RenderedCourse, String> {
    let ids: BTreeSet<_> = scenes.iter().map(|s| s.chapter).collect();
    if ids != titles.keys().copied().collect()
        || titles
            .values()
            .any(|v| v.trim().is_empty() || v.chars().any(char::is_control))
    {
        return Err("invalid chapter titles for frozen render plan".into());
    }
    render_project_course(
        work_dir,
        project_cache,
        Some(titles),
        tools,
        scenes,
        on_boundary,
        on_done,
    )
}
fn render_project_course(
    work_dir: &Path,
    project_cache: &Path,
    titles: Option<&BTreeMap<u32, String>>,
    tools: RenderTools<'_>,
    scenes: &[RenderScene],
    on_boundary: impl FnMut(usize) -> Result<(), String>,
    on_done: impl FnMut(usize, bool) -> Result<(), String>,
) -> Result<RenderedCourse, String> {
    let work = makedir(work_dir)?;
    let shared = makedir(project_cache)?;
    if work.parent() != shared.parent()
        || work == shared
        || shared.file_name() != Some(std::ffi::OsStr::new("shared-unit-assets"))
    {
        return Err("invalid project cache scope".into());
    }
    render_cached(
        &work,
        Some(&shared),
        titles,
        tools,
        scenes,
        on_boundary,
        on_done,
    )
}
fn render_cached(
    work_dir: &Path,
    shared: Option<&Path>,
    titles: Option<&BTreeMap<u32, String>>,
    tools: RenderTools<'_>,
    scenes: &[RenderScene],
    mut on_boundary: impl FnMut(usize) -> Result<(), String>,
    mut on_done: impl FnMut(usize, bool) -> Result<(), String>,
) -> Result<RenderedCourse, String> {
    let RenderTools { ffmpeg, ffprobe } = tools;
    if scenes.is_empty() {
        return Err("empty render plan".into());
    }
    let work = makedir(work_dir)?;
    let ffmpeg = regular(ffmpeg, false)?;
    let ffprobe = regular(ffprobe, false)?;
    let identity = format!("{}:{}", sha(&ffmpeg)?, sha(&ffprobe)?);
    let cache = makedir(&shared.unwrap_or(&work).join("native-unit-cache"))?;
    let dir = fresh_dir(&work)?;
    let mut run = RunDir {
        path: dir.clone(),
        committed: false,
    };
    #[cfg(windows)]
    check_windows_work_dir(&dir)?;
    let mut seen = BTreeSet::new();
    let mut chapter_seen = BTreeSet::new();
    let mut chapter = 0;
    let mut units = Vec::new();
    for s in scenes {
        if s.id.trim().is_empty()
            || s.id.trim() != s.id
            || !seen.insert(s.id.clone())
            || s.chapter == 0
            || s.pause_ms > 60000
            || s.thinking_ms > 600000
        {
            return Err("invalid render scene inventory".into());
        }
        if s.chapter != chapter {
            if !chapter_seen.insert(s.chapter) {
                return Err("chapters must be contiguous".into());
            }
            chapter = s.chapter;
        }
        validate_cues(s, None)?;
    }
    for (i, s) in scenes.iter().enumerate() {
        on_boundary(i)?;
        let image = regular(&s.image, false)?;
        let wav = regular(&s.wav, false)?;
        let pi = probe(&ffprobe, &image)?;
        let vi = stream(&pi, "video")?;
        let width = vi["width"].as_u64().unwrap_or(0);
        let height = vi["height"].as_u64().unwrap_or(0);
        if vi["codec_name"] != "png"
            || !(16..=8192).contains(&width)
            || !(16..=8192).contains(&height)
            || width * height > 33_554_432
        {
            return Err("static renderer requires valid bounded PNG dimensions".into());
        }
        let image_decode = go(Command::new(&ffmpeg)
            .args(["-hide_banner", "-v", "info", "-xerror", "-i"])
            .arg(&image)
            .args([
                "-vf",
                "blackframe=amount=98:threshold=16",
                "-frames:v",
                "1",
                "-f",
                "null",
                "-",
            ]))?;
        if String::from_utf8_lossy(&image_decode.stderr).contains("pblack:") {
            return Err("unexpected black source image".into());
        }
        let ih = sha(&image)?;
        let wh = sha(&wav)?;
        let speech = wav_duration(&ffmpeg, &ffprobe, &wav)?;
        validate_cues(s, Some(speech))?;
        let total = (speech + s.pause_ms as u64 + s.thinking_ms as u64).div_ceil(40) * 40;
        let motion = s
            .motion_video
            .as_deref()
            .map(|p| regular(p, false))
            .transpose()?;
        let motion_hash = motion.as_deref().map(sha).transpose()?;
        if let Some(p) = motion.as_ref() {
            let info = probe(&ffprobe, p)?;
            let st = stream(&info, "video")?;
            if info["streams"].as_array().map(Vec::len) != Some(1)
                || st["codec_name"] != "h264"
                || st["width"] != 1920
                || st["height"] != 1080
                || st["r_frame_rate"] != "25/1"
                || ((duration(&info)? * 1000.0).round() as u64).abs_diff(total) > 40
            {
                return Err("invalid source-bound motion track".into());
            }
            go(Command::new(&ffmpeg)
                .args(["-nostdin", "-v", "error", "-xerror", "-i"])
                .arg(p)
                .args(["-f", "null", "-"]))?;
        }
        let key = hex::encode(Sha256::digest(
            serde_json::to_vec(&json!([
                CACHE_VERSION,
                // A sealed cache entry cannot be transplanted into another project.
                cache
                    .parent()
                    .and_then(|p| p.parent())
                    .and_then(|p| p.file_name())
                    .and_then(|s| s.to_str()),
                identity,
                s.id,
                s.chapter,
                ih,
                wh,
                motion_hash,
                s.narration,
                s.cues,
                s.pause_ms,
                s.thinking_ms,
                speech,
                total
            ]))
            .map_err(err)?,
        ));
        let clip = dir.join(format!("unit-{i:06}.mkv"));
        let cache_id = (cache.clone(), key.clone());
        let remembered = cache_index()
            .lock()
            .map_err(err)?
            .get(&cache_id)
            .cloned()
            .or_else(|| restored_clip(&cache, &key));
        let reuse = if let Some((entry, digest)) = remembered {
            if sha(&entry).ok().as_ref() == Some(&digest) {
                fs::copy(&entry, &clip).map_err(err)?;
                if sha(&clip)? != digest {
                    return Err("cached clip changed during copy".into());
                }
                verify(&ffmpeg, &ffprobe, &clip, total, 0)?;
                true
            } else {
                false
            }
        } else {
            false
        };
        if !reuse {
            let dur = format!("{:.3}", total as f64 / 1000.0);
            let mut vf = "scale=1728:972:force_original_aspect_ratio=decrease:force_divisible_by=2,pad=1920:1080:(ow-iw)/2:0:color=0x101c32,setsar=1".to_string();
            if motion.is_none() && s.thinking_ms > 0 {
                vf.push_str(&format!(
                    ",drawbox=x=120:y=870:w=1680:h=8:color=0x138668:t=fill:enable='gte(t,{:.3})'",
                    (speech + s.pause_ms as u64) as f64 / 1000.0
                ));
            }
            let mut cmd = Command::new(&ffmpeg);
            cmd.args(["-nostdin", "-v", "error", "-xerror", "-filter_threads", "1"]);
            if let Some(track) = motion.as_ref() {
                vf = "setsar=1,tpad=stop_mode=clone:stop_duration=0.04".to_string();
                cmd.arg("-i").arg(track);
            } else {
                cmd.args(["-loop", "1", "-framerate", "25", "-i"])
                    .arg(&image);
            }
            go(cmd
                .arg("-i")
                .arg(&wav)
                .args([
                    "-map",
                    "0:v:0",
                    "-map",
                    "1:a:0",
                    "-vf",
                    &vf,
                    "-af",
                    "aresample=48000,apad",
                    "-t",
                    &dur,
                    "-c:v",
                    "libx264",
                    "-threads",
                    "2",
                    "-crf",
                    "20",
                    "-preset",
                    "veryfast",
                    "-pix_fmt",
                    "yuv420p",
                    "-c:a",
                    "pcm_s16le",
                    "-ar",
                    "48000",
                    "-ac",
                    "1",
                    "-n",
                ])
                .arg(&clip))?;
            verify(&ffmpeg, &ffprobe, &clip, total, 0)?;
            if sha(&image)? != ih
                || sha(&wav)? != wh
                || motion.as_deref().map(sha).transpose()? != motion_hash
            {
                return Err("render inputs changed while working".into());
            }
            // New cache filenames are generated exclusively; do not replace another process's files.
            // Register authority only after full copy+hash+receipt verification.
            let cache_name = format!(
                "{key}-{}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_err(err)?
                    .as_nanos(),
                NONCE.fetch_add(1, Ordering::Relaxed)
            );
            let entry = cache.join(format!("{cache_name}.mkv"));
            let receipt = cache.join(format!("{cache_name}.sha256"));
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&entry)
                .map_err(err)?;
            std::io::copy(&mut fs::File::open(&clip).map_err(err)?, &mut f).map_err(err)?;
            f.sync_all().map_err(err)?;
            let digest = sha(&entry)?;
            if digest != sha(&clip)? {
                return Err("cache write verification failed".into());
            }
            write_new(&receipt, digest.as_bytes())?;
            // Legacy SHA sidecar remains diagnostic only, never grants authority.
            let record = ProtectedClip {
                key: key.clone(),
                filename: format!("{cache_name}.mkv"),
                digest: digest.clone(),
            };
            if let Some(sealed) = crate::protected_cache::seal(
                CLIP_SEAL_DOMAIN,
                &serde_json::to_vec(&record).map_err(err)?,
            ) {
                let _ = write_new(&cache.join(format!("{cache_name}.protected")), &sealed);
            }
            cache_index()
                .lock()
                .map_err(err)?
                .insert(cache_id, (entry, digest));
        }
        if sha(&image)? != ih
            || sha(&wav)? != wh
            || motion.as_deref().map(sha).transpose()? != motion_hash
        {
            return Err("render inputs changed while working".into());
        }
        units.push(Unit {
            scene: s.clone(),
            clip,
            speech,
            total,
            image_hash: ih,
            wav_hash: wh,
            motion_hash,
        });
        on_done(i, reuse)?;
    }
    on_boundary(scenes.len())?;
    let mut files = vec![];
    let mut metadata = ";FFMETADATA1\n".to_string();
    let mut cursor = 0;
    let mut at = 0;
    let mut list = vec![];
    while at < units.len() {
        let ch = units[at].scene.chapter;
        let end = at
            + units[at..]
                .iter()
                .take_while(|u| u.scene.chapter == ch)
                .count();
        let seq = &units[at..end];
        let name = format!("chapter-{ch}");
        let total = seq.iter().map(|u| u.total).sum::<u64>();
        let title = titles
            .and_then(|m| m.get(&ch))
            .cloned()
            .unwrap_or_else(|| format!("Chapter {ch}"));
        let escaped: String = title
            .chars()
            .flat_map(|c| {
                if ['\\', '=', ';', '#'].contains(&c) {
                    vec!['\\', c]
                } else {
                    vec![c]
                }
            })
            .collect();
        metadata.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={cursor}\nEND={}\ntitle={escaped}\n",
            cursor + total
        ));
        list.push(json!({"chapter":ch,"title":title,"start_ms":cursor,"duration_ms":total,"file":format!("{name}.mp4")}));
        files.push(mux(&ffmpeg, &ffprobe, &dir, seq, &name, None, 0)?);
        let sn = format!("{name}.srt");
        let path = dir.join(&sn);
        write_new(&path, track(seq)?.as_bytes())?;
        files.push((sn, path));
        cursor += total;
        at = end;
    }
    let meta = dir.join("chapters.ffmeta");
    write_new(&meta, metadata.as_bytes())?;
    write_new(
        &dir.join("chapters.json"),
        &serde_json::to_vec_pretty(&list).map_err(err)?,
    )?;
    files.push(mux(
        &ffmpeg,
        &ffprobe,
        &dir,
        &units,
        "course",
        Some(&meta),
        list.len(),
    )?);
    let srt_content = track(&units)?;
    let path = dir.join("course.srt");
    write_new(&path, srt_content.as_bytes())?;
    files.push(("course.srt".into(), path));
    for u in &units {
        if sha(&u.scene.image)? != u.image_hash
            || sha(&u.scene.wav)? != u.wav_hash
            || u.scene.motion_video.as_deref().map(sha).transpose()? != u.motion_hash
        {
            return Err("render inputs changed before completion".into());
        }
    }
    let full = files
        .iter()
        .find(|(name, _)| name == "course.mp4")
        .ok_or("missing full video")?;
    let duration_ms = (duration(&probe(&ffprobe, &full.1)?)? * 1000.0).round() as u64;
    if let Some(titles) = titles {
        let actual = probe(&ffprobe, &full.1)?;
        let chapters = actual["chapters"]
            .as_array()
            .ok_or("missing chapter metadata")?;
        for (row, ch) in list.iter().zip(chapters) {
            let id = row["chapter"].as_u64().ok_or("missing chapter id")? as u32;
            if ch["tags"]["title"].as_str() != titles.get(&id).map(String::as_str) {
                return Err("published chapter title differs from frozen draft".into());
            }
        }
    }
    let mut review_points = BTreeMap::new();
    let mut cursor = 0u64;
    for u in &units {
        let mut pts = vec![ReviewPoint {
            label: "语段开头".into(),
            time_ms: cursor,
        }];
        let max = u.total.saturating_sub(40);
        for p in &u.scene.review_points {
            if p.time_ms > u.total {
                return Err("review marker outside unit".into());
            }
            if pts.len() < 3 {
                pts.push(ReviewPoint {
                    label: p.label.clone(),
                    time_ms: cursor + p.time_ms.min(max),
                });
            }
        }
        if u.scene.thinking_ms > 0 {
            pts.push(ReviewPoint {
                label: "思考停顿".into(),
                time_ms: cursor
                    + (u.speech + u.scene.pause_ms as u64 + u.scene.thinking_ms as u64 / 2)
                        .min(max),
            });
        }
        if pts.len() < 4 {
            pts.push(ReviewPoint {
                label: "语段结尾".into(),
                time_ms: cursor + max,
            });
        }
        review_points.insert(u.scene.id.clone(), pts);
        cursor += u.total;
    }
    run.committed = true;
    Ok(RenderedCourse {
        review_points,
        files,
        present_wav_unit_ids: scenes.iter().map(|s| s.id.clone()).collect(),
        srt_content,
        duration_ms,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(ffmpeg: &Path, dir: &Path, name: &str, color: &str, hz: u32) -> RenderScene {
        let image = dir.join(format!("{name}.png"));
        let wav = dir.join(format!("{name}.wav"));
        go(Command::new(ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color={color}:s=800x600"),
                "-frames:v",
                "1",
                "-threads",
                "1",
                "-n",
            ])
            .arg(&image))
        .unwrap();
        go(Command::new(ffmpeg)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("sine=frequency={hz}:duration=0.4:sample_rate=48000"),
                "-c:a",
                "pcm_s16le",
                "-n",
            ])
            .arg(&wav))
        .unwrap();
        RenderScene {
            motion_video: None,
            review_points: vec![],
            id: name.to_owned(),
            chapter: 1,
            image,
            wav,
            narration: "测试课程。".into(),
            cues: vec![RelativeCue {
                start_ms: 0,
                end_ms: 400,
                text: "测试课程。".into(),
            }],
            pause_ms: 200,
            thinking_ms: 400,
        }
    }
    #[test]
    #[ignore = "needs real offline FFmpeg/ffprobe"]
    fn s07_named_chapters_survive_mux_and_have_local_and_full_subtitles() {
        let f = PathBuf::from(
            std::env::var_os("STUDIO_TEST_FFMPEG").unwrap_or_else(|| "/usr/bin/ffmpeg".into()),
        );
        let p = PathBuf::from(
            std::env::var_os("STUDIO_TEST_FFPROBE").unwrap_or_else(|| "/usr/bin/ffprobe".into()),
        );
        let tmp = tempfile::tempdir().unwrap();
        let r = tmp.path();
        let mut a = fixture(&f, r, "a", "red", 440);
        let mut b = fixture(&f, r, "b", "blue", 660);
        a.thinking_ms = 6000;
        b.chapter = 2;
        let titles = BTreeMap::from([(1, "核对：第一章".into()), (2, "记录;#=\\案例".into())]);
        let mut completion = Vec::new();
        let out = render_named_project_course_with_progress(
            &r.join("render"),
            &r.join("shared-unit-assets"),
            &titles,
            RenderTools {
                ffmpeg: &f,
                ffprobe: &p,
            },
            &[a, b],
            |_| Ok(()),
            |idx, reused| {
                completion.push((idx, reused));
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(completion, vec![(0, false), (1, false)]);
        let file = |n: &str| out.files.iter().find(|x| x.0 == n).unwrap().1.clone();
        let info = probe(&p, &file("course.mp4")).unwrap();
        assert_eq!(info["chapters"][0]["tags"]["title"], titles[&1]);
        assert_eq!(info["chapters"][1]["tags"]["title"], titles[&2]);
        assert_eq!(
            info["chapters"][1]["start_time"]
                .as_str()
                .unwrap()
                .parse::<f64>()
                .unwrap(),
            6.6
        );
        assert!(fs::read_to_string(file("chapter-2.srt"))
            .unwrap()
            .contains("00:00:00,000"));
        assert!(out.srt_content.contains("00:00:06,600"));
    }
    #[cfg(windows)]
    #[test]
    fn long_windows_work_dir_is_refused_before_media_process() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        assert!(check_windows_work_dir(&root).is_ok());
        let long = root
            .join("深".repeat(95))
            .join("层".repeat(95))
            .join("长".repeat(95));
        fs::create_dir_all(&long).unwrap();
        let actual = long.canonicalize().unwrap();
        assert!(check_windows_work_dir(&actual)
            .unwrap_err()
            .contains("较短"));
    }
    #[test]
    fn rejects_invalid_asr_cues() {
        let mut s = RenderScene {
            motion_video: None,
            review_points: vec![],
            id: "u".into(),
            chapter: 1,
            image: PathBuf::new(),
            wav: PathBuf::new(),
            narration: "完整字幕。".into(),
            cues: vec![RelativeCue {
                start_ms: 30,
                end_ms: 500,
                text: "完整字幕。".into(),
            }],
            pause_ms: 0,
            thinking_ms: 0,
        };
        assert!(validate_cues(&s, Some(500)).is_ok());
        assert!(validate_cues(&s, Some(499)).is_err());
        s.cues[0].text = "伪字幕".into();
        assert!(validate_cues(&s, None).is_err());
        s.cues.clear();
        assert!(validate_cues(&s, None).is_err());
    }
    #[test]
    fn cross_process_lookup_requires_os_protection_and_exact_content() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().canonicalize().unwrap();
        let name = "test-count";
        let path = cache.join(format!("{name}.mkv"));
        fs::write(&path, b"synthetic artifact").unwrap();
        let record = ProtectedClip {
            key: "test".into(),
            filename: format!("{name}.mkv"),
            digest: sha(&path).unwrap(),
        };
        let payload = serde_json::to_vec(&record).unwrap();
        let tag = cache.join(format!("{name}.protected"));
        fs::write(&tag, &payload).unwrap();
        assert!(restored_clip(&cache, "test").is_none());
        if let Some(sealed) = crate::protected_cache::seal(CLIP_SEAL_DOMAIN, &payload) {
            fs::write(&tag, sealed).unwrap();
            assert_eq!(restored_clip(&cache, "test").unwrap().0, path);
            assert!(restored_clip(&cache, "other").is_none());
            fs::write(&path, b"modified valid file").unwrap();
            fs::write(path.with_extension("sha256"), sha(&path).unwrap()).unwrap();
            assert!(restored_clip(&cache, "test").is_none());
        }
    }
    #[test]
    #[ignore = "requires actual FFmpeg and FFprobe"]
    fn forked_revision_reuses_only_unchanged_scene_and_keeps_previous_export() {
        let root = fresh_dir(&std::env::temp_dir()).unwrap();
        let f = PathBuf::from(
            std::env::var_os("STUDIO_TEST_FFMPEG").unwrap_or_else(|| "/usr/bin/ffmpeg".into()),
        );
        let p = PathBuf::from(
            std::env::var_os("STUDIO_TEST_FFPROBE").unwrap_or_else(|| "/usr/bin/ffprobe".into()),
        );
        let a = fixture(&f, &root, "first", "red", 440);
        let mut b = fixture(&f, &root, "second", "blue", 880);
        b.chapter = 2;
        let cache = root.join("shared-unit-assets");
        let first = render_course_with_project_cache(
            &root.join("render-v0001"),
            &cache,
            &f,
            &p,
            &[a.clone(), b.clone()],
            |_| Ok(()),
        )
        .unwrap();
        let original = &first.files.iter().find(|x| x.0 == "course.mp4").unwrap().1;
        let old = sha(original).unwrap();
        let n = || {
            fs::read_dir(cache.join("native-unit-cache"))
                .unwrap()
                .flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "mkv"))
                .count()
        };
        assert_eq!(n(), 2);
        b.narration = "修改第二段".into();
        b.cues[0].text = b.narration.clone();
        let second = render_course_with_project_cache(
            &root.join("render-v0002"),
            &cache,
            &f,
            &p,
            &[a, b],
            |_| Ok(()),
        )
        .unwrap();
        assert!(second.srt_content.contains("修改第二段"));
        assert!(!first.srt_content.contains("修改第二段"));
        assert_eq!(n(), 3);
        assert_eq!(sha(original).unwrap(), old);
        fs::remove_dir_all(root).unwrap();
    }
    // Run with installed native binaries (no mock). Linux default is used by cloud CI;
    // Windows can supply absolute pinned paths through STUDIO_TEST_FFMPEG/FFPROBE.
    #[test]
    #[ignore = "requires actual FFmpeg/FFprobe executables; run explicitly"]
    fn two_chapters_real_media_cache_and_cancel() {
        let f = PathBuf::from(
            std::env::var_os("STUDIO_TEST_FFMPEG").unwrap_or_else(|| "/usr/bin/ffmpeg".into()),
        );
        let p = PathBuf::from(
            std::env::var_os("STUDIO_TEST_FFPROBE").unwrap_or_else(|| "/usr/bin/ffprobe".into()),
        );
        let root = fresh_dir(&std::env::temp_dir()).unwrap();
        let mut a = fixture(&f, &root, "a", "red", 440);
        a.thinking_ms = 6000;
        let mut b = fixture(&f, &root, "b", "blue", 880);
        b.chapter = 2;
        let mut boundaries = vec![];
        let out = render_course(&root.join("work"), &f, &p, &[a.clone(), b.clone()], |i| {
            boundaries.push(i);
            Ok(())
        })
        .unwrap();
        assert_eq!(boundaries, [0, 1, 2]);
        assert_eq!(out.files.len(), 6);
        assert_eq!(out.duration_ms, 7600);
        assert!(out.srt_content.contains("00:00:00,600 --> 00:00:06,600"));
        assert_eq!(out.present_wav_unit_ids, ["a", "b"]);
        assert!(out.srt_content.contains("00:00:06,600 --> 00:00:07,000"));
        let full = &out.files.iter().find(|f| f.0 == "course.mp4").unwrap().1;
        let info = probe(&p, full).unwrap();
        assert_eq!(info["chapters"].as_array().unwrap().len(), 2);
        if let Some(dir) = std::env::var_os("STUDIO_S02_EVIDENCE") {
            let dir = PathBuf::from(dir).join("two-chapters");
            fs::create_dir(&dir).unwrap();
            for (name, path) in &out.files {
                fs::copy(path, dir.join(Path::new(name).file_name().unwrap())).unwrap();
            }
            fs::write(dir.join("probe.json"), info.to_string()).unwrap();
        }
        let cache = root.join("work/native-unit-cache");
        let files_per_clip = if crate::protected_cache::seal(CLIP_SEAL_DOMAIN, b"test").is_some() {
            3
        } else {
            2
        };
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 2 * files_per_clip);
        // Cancel before second scene; verified first clip cache remains unchanged.
        let e = render_course(&root.join("work"), &f, &p, &[a.clone(), b.clone()], |i| {
            if i == 1 {
                Err("cancelled".into())
            } else {
                Ok(())
            }
        })
        .unwrap_err();
        assert_eq!(e, "cancelled");
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 2 * files_per_clip);
        assert_eq!(fs::read_dir(root.join("work")).unwrap().count(), 2); // cache + successful run; cancelled dir removed
                                                                         // Fabricating a sidecar hash cannot authorize a locally modified clip.
        let forged = cache_index()
            .lock()
            .unwrap()
            .iter()
            .find(|((dir, _), _)| dir == &cache)
            .unwrap()
            .1
             .0
            .clone();
        fs::OpenOptions::new()
            .append(true)
            .open(&forged)
            .unwrap()
            .write_all(b"tampered")
            .unwrap();
        fs::write(forged.with_extension("sha256"), sha(&forged).unwrap()).unwrap();
        let _ = render_course(&root.join("work"), &f, &p, &[a.clone(), b.clone()], |_| {
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 3 * files_per_clip);
        a.narration = "新讲稿。".into();
        a.cues[0].text = "新讲稿。".into();
        let _ = render_course(&root.join("work"), &f, &p, &[a, b], |_| Ok(())).unwrap();
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 4 * files_per_clip);
        fs::remove_dir_all(root).unwrap();
    }
}
