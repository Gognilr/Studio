//! Native static-scene rendering. Only already-rendered PNGs and validated
//! narration WAVs belong here. Dynamic pen/board/presenter plans must be rejected
//! upstream rather than silently flattened. Subtitles are unit-level, not ASR alignment.
use crate::{build_srt, SrtCue};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Debug, Clone)]
pub struct RenderScene {
    pub id: String,
    pub chapter: u32,
    pub image: PathBuf,
    pub wav: PathBuf,
    pub narration: String,
    pub pause_ms: u32,
    pub thinking_ms: u32,
}
#[derive(Debug)]
pub struct RenderedCourse {
    pub files: Vec<(String, PathBuf)>,
    pub present_wav_unit_ids: Vec<String>,
    pub srt_content: String,
}
const CACHE_VERSION: &str = "native-static-1080p25-pcm48-v2";
static NONCE: AtomicU64 = AtomicU64::new(0);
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
    let o = command
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(err)?;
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
    if ms < 1.0 || ms > 3_600_000.0 {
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
}
fn cue_text(text: &str) -> Result<String, String> {
    if text.trim().is_empty() || text.contains("-->") || text.contains('\0') {
        return Err("invalid narration for subtitles".into());
    }
    // Unit-level subtitle; do not fabricate intra-unit timing. Wrap text only.
    let normalized = text.split_whitespace().collect::<Vec<_>>().join(" ");
    Ok(normalized
        .chars()
        .collect::<Vec<_>>()
        .chunks(28)
        .map(|cs| cs.iter().collect::<String>())
        .collect::<Vec<_>>()
        .join("\n"))
}
fn track(units: &[Unit]) -> Result<String, String> {
    let mut cursor = 0;
    let mut cues = vec![];
    for u in units {
        cues.push(SrtCue {
            index: cues.len() + 1,
            start_ms: cursor,
            end_ms: cursor + u.speech,
            text: cue_text(&u.scene.narration)?,
        });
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
        .arg(&concat);
    if let Some(m) = metadata {
        cmd.args(["-f", "ffmetadata", "-i"]).arg(m).args([
            "-map_metadata",
            "1",
            "-map_chapters",
            "1",
        ]);
    } else {
        cmd.args(["-map_metadata", "-1", "-map_chapters", "-1"]);
    }
    go(cmd
        .args([
            "-map",
            "0:v:0",
            "-map",
            "0:a:0",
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
    mut on_boundary: impl FnMut(usize) -> Result<(), String>,
) -> Result<RenderedCourse, String> {
    if scenes.is_empty() {
        return Err("empty render plan".into());
    }
    let work = makedir(work_dir)?;
    let ffmpeg = regular(ffmpeg, false)?;
    let ffprobe = regular(ffprobe, false)?;
    let identity = format!("{}:{}", sha(&ffmpeg)?, sha(&ffprobe)?);
    let cache = makedir(&work.join("native-unit-cache"))?;
    let dir = fresh_dir(&work)?;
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
        cue_text(&s.narration)?;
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
        let total = (speech + s.pause_ms as u64 + s.thinking_ms as u64).div_ceil(40) * 40;
        let key = hex::encode(Sha256::digest(
            serde_json::to_vec(&json!([
                CACHE_VERSION,
                identity,
                s.id,
                s.chapter,
                ih,
                wh,
                s.narration,
                s.pause_ms,
                s.thinking_ms,
                speech,
                total
            ]))
            .map_err(err)?,
        ));
        let entry = cache.join(format!("{key}.mkv"));
        let receipt = cache.join(format!("{key}.sha256"));
        let clip = dir.join(format!("unit-{i:06}.mkv"));
        let reuse = regular(&entry, false).is_ok()
            && regular(&receipt, false).is_ok()
            && fs::read_to_string(&receipt)
                .ok()
                .zip(sha(&entry).ok())
                .is_some_and(|(a, b)| a == b);
        if reuse {
            fs::copy(&entry, &clip).map_err(err)?;
            verify(&ffmpeg, &ffprobe, &clip, total, 0)?;
        } else {
            let dur = format!("{:.3}", total as f64 / 1000.0);
            let mut vf = "scale=1728:972:force_original_aspect_ratio=decrease:force_divisible_by=2,pad=1920:1080:(ow-iw)/2:0:color=0x101c32,setsar=1".to_string();
            if s.thinking_ms > 0 {
                vf.push_str(&format!(
                    ",drawbox=x=120:y=870:w=1680:h=8:color=0x138668:t=fill:enable='gte(t,{:.3})'",
                    (speech + s.pause_ms as u64) as f64 / 1000.0
                ));
            }
            go(Command::new(&ffmpeg)
                .args([
                    "-nostdin",
                    "-v",
                    "error",
                    "-xerror",
                    "-loop",
                    "1",
                    "-framerate",
                    "25",
                    "-i",
                ])
                .arg(&image)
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
            if sha(&image)? != ih || sha(&wav)? != wh {
                return Err("render inputs changed while working".into());
            }
            // Populate cache without replacing an existing file (including invalid entries).
            if !entry.exists() && !receipt.exists() {
                let mut f = fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&entry)
                    .map_err(err)?;
                std::io::copy(&mut fs::File::open(&clip).map_err(err)?, &mut f).map_err(err)?;
                f.sync_all().map_err(err)?;
                write_new(&receipt, sha(&entry)?.as_bytes())?;
            }
        }
        if sha(&image)? != ih || sha(&wav)? != wh {
            return Err("render inputs changed while working".into());
        }
        units.push(Unit {
            scene: s.clone(),
            clip,
            speech,
            total,
            image_hash: ih,
            wav_hash: wh,
        });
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
        metadata.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1000\nSTART={cursor}\nEND={}\ntitle=Chapter {ch}\n",
            cursor + total
        ));
        list.push(json!({"chapter":ch,"start_ms":cursor,"duration_ms":total,"file":format!("{name}.mp4")}));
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
        if sha(&u.scene.image)? != u.image_hash || sha(&u.scene.wav)? != u.wav_hash {
            return Err("render inputs changed before completion".into());
        }
    }
    Ok(RenderedCourse {
        files,
        present_wav_unit_ids: scenes.iter().map(|s| s.id.clone()).collect(),
        srt_content,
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
            id: name.to_owned(),
            chapter: 1,
            image,
            wav,
            narration: "测试课程。".into(),
            pause_ms: 200,
            thinking_ms: 400,
        }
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
        assert_eq!(out.present_wav_unit_ids, ["a", "b"]);
        assert!(out.srt_content.contains("00:00:01,000 --> 00:00:01,400"));
        let full = &out.files.iter().find(|f| f.0 == "course.mp4").unwrap().1;
        let info = probe(&p, full).unwrap();
        assert_eq!(info["chapters"].as_array().unwrap().len(), 2);
        let cache = root.join("work/native-unit-cache");
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 4);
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
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 4);
        a.narration = "新讲稿。".into();
        let _ = render_course(&root.join("work"), &f, &p, &[a, b], |_| Ok(())).unwrap();
        assert_eq!(fs::read_dir(&cache).unwrap().count(), 6);
        fs::remove_dir_all(root).unwrap();
    }
}
