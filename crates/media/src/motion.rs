//! Execute only the product's embedded course/pen implementation against native,
//! source-bound images and ASR times. Never import Python from a course directory.
use serde::Serialize;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::Command,
};
include!(concat!(env!("OUT_DIR"), "/stroke_index.rs"));
const COURSE: &[u8] = include_bytes!(
    "../../../engines/TrainingVoiceOffline/skill/training-video-producer/scripts/course.py"
);
const PEN: &[u8] = include_bytes!(
    "../../../engines/TrainingVoiceOffline/skill/training-video-producer/scripts/pen.py"
);
const RECEIPT: &[u8] = include_bytes!(
    "../../../engines/TrainingVoiceOffline/skill/training-video-producer/scripts/receipt_guard.py"
);
const ADAPTER: &[u8] = include_bytes!("motion_adapter.py");

#[derive(Debug, Clone, Serialize)]
pub struct MotionScene {
    pub unit_id: String,
    pub narration: String,
    pub char_times_ms: Vec<u64>,
    pub speech_ms: u64,
    pub pause_ms: u32,
    pub thinking_ms: u32,
    pub duration_ms: u64,
    pub marks: Vec<MotionMark>,
    pub board: Option<MotionBoard>,
}
#[derive(Debug, Clone, Serialize)]
pub struct MotionMark {
    pub kind: String,
    pub color: String,
    pub box_norm: [f64; 4],
    pub anchor: Option<String>,
    pub start_ms: Option<u32>,
    pub draw_ms: u32,
    pub end_ms: Option<u32>,
}
#[derive(Debug, Clone, Serialize)]
pub struct MotionBoard {
    pub title: String,
    pub flow: bool,
    pub items: Vec<MotionBoardItem>,
}
#[derive(Debug, Clone, Serialize)]
pub struct MotionBoardItem {
    pub text: String,
    pub anchor: Option<String>,
    pub start_ms: Option<u32>,
    pub draw_ms: Option<u32>,
    pub end_ms: Option<u32>,
}
fn sufficient_text(s: &str, max: usize) -> bool {
    !s.trim().is_empty()
        && s.chars().count() <= max
        && !s.contains(['\0', '{', '}', '\\', '\r', '\n'])
}
fn when(start: Option<u32>, anchor: &Option<String>, scene: &MotionScene) -> Result<u64, String> {
    if let Some(t) = start {
        if u64::from(t) < scene.speech_ms {
            return Ok(t.into());
        }
        return Err("动效起点必须在本段语音时长内".into());
    }
    let a = anchor
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .ok_or("动效缺少唯一触发词或明确起点")?;
    let matches: Vec<_> = scene.narration.match_indices(a).collect();
    if matches.len() != 1 {
        return Err("触发词未出现或出现多次，请指定精确起点".into());
    }
    Ok(scene.char_times_ms[scene.narration[..matches[0].0].chars().count()])
}
fn validate(s: &MotionScene) -> Result<(), String> {
    if !sufficient_text(&s.unit_id, 128)
        || s.narration.is_empty()
        || s.narration.chars().count() > 1800
        || s.char_times_ms.len() != s.narration.chars().count() + 1
        || s.char_times_ms.windows(2).any(|v| v[1] < v[0])
        || s.char_times_ms.last().is_none_or(|t| *t > s.speech_ms + 2)
        || s.speech_ms == 0
        || s.speech_ms > 3600000
        || s.duration_ms
            .abs_diff(s.speech_ms + u64::from(s.pause_ms) + u64::from(s.thinking_ms))
            > 40
        || s.marks.len() > 16
        || (s.marks.is_empty() && s.board.is_none())
    {
        return Err("动效输入、语段时长或字符对齐不完整".into());
    }
    for m in &s.marks {
        let [x, y, w, h] = m.box_norm;
        if !m
            .box_norm
            .iter()
            .all(|n| n.is_finite() && (0.0..=1.0).contains(n))
            || w <= 0.0
            || h <= 0.0
            || x + w > 1.000001
            || y + h > 1.000001
            || !matches!(
                m.kind.as_str(),
                "underline" | "circle" | "bracket" | "check" | "highlight" | "arrow"
            )
            || m.color.len() != 6
            || !m.color.bytes().all(|b| b.is_ascii_hexdigit())
            || !(40..=20000).contains(&m.draw_ms)
            || when(m.start_ms, &m.anchor, s)? + u64::from(m.draw_ms)
                >= m.end_ms.map(u64::from).unwrap_or(s.duration_ms)
        {
            return Err("标注超出页面、语音时间或支持范围".into());
        }
    }
    if let Some(b) = &s.board {
        if !sufficient_text(&b.title, 32) || b.items.is_empty() || b.items.len() > 4 {
            return Err("板书需要标题及1至4条短语".into());
        }
        for i in &b.items {
            if !sufficient_text(&i.text, 18)
                || i.draw_ms.is_some_and(|d| !(40..=15000).contains(&d))
            {
                return Err("板书短语或书写时长无效".into());
            }
            when(i.start_ms, &i.anchor, s)?;
            for ch in i.text.chars() {
                if !"≠＋？".contains(ch) && strokes(ch).is_none() {
                    return Err(format!(
                        "当前笔画库缺少「{ch}」，请修改板书或补充获授权的笔画资产"
                    ));
                }
            }
        }
    }
    Ok(())
}
/// Use the same ASR boundary and board scheduler as the actual scene, not a guessed video time.
pub fn review_points(s: &MotionScene) -> Result<Vec<crate::native_render::ReviewPoint>, String> {
    validate(s)?;
    let mut out = vec![];
    if let Some(m) = s.marks.first() {
        out.push(crate::native_render::ReviewPoint {
            label: "标注落笔".into(),
            time_ms: when(m.start_ms, &m.anchor, s)? + m.draw_ms as u64,
        });
    }
    if let Some(b) = s.board.as_ref() {
        let mut cursor = 0u64;
        for it in &b.items {
            let start = when(it.start_ms, &it.anchor, s)?.max(cursor + 420);
            let draw = it
                .draw_ms
                .map(u64::from)
                .unwrap_or_else(|| (it.text.chars().count() as u64 * 450).clamp(1000, 5000));
            cursor = start + draw;
        }
        out.push(crate::native_render::ReviewPoint {
            label: "板书写完".into(),
            time_ms: cursor,
        });
    }
    Ok(out)
}
fn file(p: &Path) -> Result<PathBuf, String> {
    if !p.is_absolute()
        || !p.is_file()
        || fs::symlink_metadata(p)
            .map_err(|_| "动效组件不可读")?
            .is_symlink()
    {
        return Err("动效组件或源文件不是可信本机文件".into());
    }
    p.canonicalize().map_err(|_| "动效组件不可读".into())
}
pub fn render_motion(
    python: &Path,
    font: &Path,
    bold_font: &Path,
    ffmpeg: &Path,
    source_png: &Path,
    output_mp4: &Path,
    s: &MotionScene,
) -> Result<(), String> {
    validate(s)?;
    let (python, font, bold, ffmpeg, source) = (
        file(python)?,
        file(font)?,
        file(bold_font)?,
        file(ffmpeg)?,
        file(source_png)?,
    );
    let out_dir = output_mp4
        .parent()
        .ok_or("动效输出目录缺失")?
        .canonicalize()
        .map_err(|_| "动效输出目录不可用")?;
    if !output_mp4.is_absolute() || output_mp4.exists() {
        return Err("不覆盖已有动效".into());
    }
    let tmp = tempfile::Builder::new()
        .prefix("motion-")
        .tempdir_in(&out_dir)
        .map_err(|_| "动效临时目录不可用")?;
    let root = tmp.path();
    let scripts = root.join("scripts");
    let strokes_dir = root.join("assets/handwriting");
    for p in [
        &scripts,
        &strokes_dir,
        &root.join("slides"),
        &root.join("render"),
        &root.join("subtitle"),
    ] {
        fs::create_dir_all(p).map_err(|_| "动效临时目录不可用")?;
    }
    for (n, b) in [
        ("course.py", COURSE),
        ("pen.py", PEN),
        ("receipt_guard.py", RECEIPT),
        ("adapter.py", ADAPTER),
    ] {
        fs::write(scripts.join(n), b).map_err(|_| "无法准备固定动效组件")?;
    }
    if let Some(b) = &s.board {
        for ch in b.items.iter().flat_map(|x| x.text.chars()) {
            if let Some(bytes) = strokes(ch) {
                fs::write(strokes_dir.join(format!("{ch}.json")), bytes)
                    .map_err(|_| "笔画缓存不可用")?;
            }
        }
    }
    fs::write(
        root.join("motion.json"),
        serde_json::to_vec(s).map_err(|_| "动效参数无效")?,
    )
    .map_err(|_| "无法准备动效")?;
    let mut cmd = Command::new(python);
    crate::hide_window(&mut cmd);
    cmd.env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .env("OMP_NUM_THREADS", "1")
        .args(["-I", "-B"])
        .arg(scripts.join("adapter.py"))
        .arg(&source)
        .arg(font)
        .arg(bold)
        .arg(ffmpeg)
        .current_dir(root);
    let o = crate::bounded_tool::output(&mut cmd, std::time::Duration::from_secs(30 * 60))
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::TimedOut => "MEDIA_TOOL_TIMEOUT",
            std::io::ErrorKind::Interrupted => "CANCELLED",
            _ => "无法启动已验证的离线动效组件",
        })?;
    if !o.status.success() {
        let msg = String::from_utf8_lossy(&o.stderr);
        return Err(if msg.contains("Two pens overlap") {
            "两个动作的时间重叠，请调整标注或板书起点".into()
        } else if msg.contains("Board writing exceeds speech") {
            "板书写完时间超过本段配音，请缩短板书或调整触发词".into()
        } else {
            "本地动效构建失败，请检查中文字体、标注时序、笔画和离线运行组件".into()
        });
    }
    let src = root.join("render/unit.mp4");
    let mut f = fs::File::open(src).map_err(|_| "未生成动效视频")?;
    if f.metadata().map_err(|_| "动效输出不可读")?.len() < 128 {
        return Err("动效输出不完整".into());
    }
    let mut dst = tempfile::NamedTempFile::new_in(out_dir).map_err(|_| "无法写入动效")?;
    std::io::copy(&mut f, &mut dst).map_err(|_| "无法写入动效")?;
    dst.flush().map_err(|_| "动效写入未完成")?;
    dst.persist_noclobber(output_mp4)
        .map_err(|_| "动效保存失败或已有同名文件")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn scene() -> MotionScene {
        MotionScene {
            unit_id: "u1".into(),
            narration: "先看人员".into(),
            char_times_ms: vec![0, 300, 600, 900, 2000],
            speech_ms: 2000,
            pause_ms: 200,
            thinking_ms: 0,
            duration_ms: 2200,
            marks: vec![MotionMark {
                kind: "highlight".into(),
                color: "d97706".into(),
                box_norm: [0.1, 0.1, 0.3, 0.2],
                anchor: Some("人员".into()),
                start_ms: None,
                draw_ms: 240,
                end_ms: None,
            }],
            board: None,
        }
    }
    #[test]
    fn never_guess_missing_marks_or_board_strokes() {
        let mut s = scene();
        assert!(validate(&s).is_ok());
        s.marks[0].anchor = Some("没有".into());
        assert!(validate(&s).is_err());
        s = scene();
        s.narration = "人员人员".into();
        assert!(validate(&s).is_err());
        s = scene();
        s.marks[0].box_norm[0] = 0.99;
        assert!(validate(&s).is_err());
        s = scene();
        s.board = Some(MotionBoard {
            title: "要点".into(),
            flow: false,
            items: vec![MotionBoardItem {
                text: "🦓".into(),
                anchor: None,
                start_ms: Some(800),
                draw_ms: Some(800),
                end_ms: None,
            }],
        });
        assert!(validate(&s).is_err())
    }
    #[test]
    #[ignore = "requires offline Python Pillow/NumPy, CJK fonts, libass, FFmpeg and FFprobe"]
    fn source_timed_mark_and_board_change_actual_frames() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let tool = |name: &str| {
            PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("set {name}")))
                .canonicalize()
                .unwrap()
        };
        let ffmpeg = tool("STUDIO_TEST_FFMPEG");
        let ffprobe = tool("STUDIO_TEST_FFPROBE");
        let regular = tool("STUDIO_TEST_FONT");
        let heavy = tool("STUDIO_TEST_BOLD_FONT");
        let (exe, probe) = (ffmpeg.as_path(), ffprobe.as_path());
        let (font, bold) = (regular.as_path(), heavy.as_path());
        let py = tool("STUDIO_TEST_PYTHON");
        let src = dir.join("source.png");
        let wav = dir.join("voice.wav");
        let status = Command::new(exe)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=white:s=800x600",
                "-threads",
                "1",
                "-frames:v",
                "1",
            ])
            .arg(&src)
            .status()
            .unwrap();
        assert!(status.success());
        let status = Command::new(exe)
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=400:sample_rate=48000:duration=2",
                "-ac",
                "1",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&wav)
            .status()
            .unwrap();
        assert!(status.success());
        let frame = |p: &Path, t: &str| {
            let o = Command::new(exe)
                .args(["-v", "error", "-ss", t, "-i"])
                .arg(p)
                .args([
                    "-frames:v",
                    "1",
                    "-an",
                    "-vf",
                    "scale=480:270",
                    "-pix_fmt",
                    "rgb24",
                    "-f",
                    "rawvideo",
                    "-",
                ])
                .output()
                .unwrap();
            assert!(o.status.success());
            assert_eq!(o.stdout.len(), 480 * 270 * 3);
            o.stdout
        };
        for kind in ["mark", "board"] {
            let mut s = scene();
            if kind == "board" {
                s.marks.clear();
                s.board = Some(MotionBoard {
                    title: "现场要点".into(),
                    flow: false,
                    items: vec![MotionBoardItem {
                        text: "人员".into(),
                        anchor: Some("人员".into()),
                        start_ms: None,
                        draw_ms: Some(500),
                        end_ms: None,
                    }],
                });
            }
            let out = dir.join(format!("{kind}.mp4"));
            render_motion(&py, font, bold, exe, &src, &out, &s).unwrap();
            let before = frame(&out, "0.08");
            let middle = frame(&out, "0.72");
            let after = frame(&out, "1.52");
            if let Some(dir) = std::env::var_os("STUDIO_S02_EVIDENCE") {
                let dir = std::path::PathBuf::from(dir).join(kind);
                std::fs::create_dir(&dir).unwrap();
                std::fs::copy(&out, dir.join("motion.mp4")).unwrap();
                for (name, rgb) in [("early", &before), ("middle", &middle), ("late", &after)] {
                    let mut ppm = b"P6\n480 270\n255\n".to_vec();
                    ppm.extend_from_slice(rgb);
                    std::fs::write(dir.join(format!("{name}.ppm")), ppm).unwrap();
                }
            }
            let changed = |a: &[u8], b: &[u8]| {
                a.iter()
                    .zip(b)
                    .filter(|(x, y)| x.abs_diff(**y) > 15)
                    .count()
            };
            assert!(
                changed(&before, &after) > 250,
                "{kind} shows no visible final stroke"
            );
            assert!(
                changed(&before, &middle) > 10 && changed(&middle, &after) > 10,
                "{kind} must show an actual intermediate frame"
            );
            if kind == "mark" {
                use crate::native_render::{render_course, RelativeCue, RenderScene};
                let track = RenderScene {
                    id: "m1".into(),
                    chapter: 1,
                    image: src.clone(),
                    wav: wav.clone(),
                    motion_video: Some(out.clone()),
                    review_points: review_points(&s).unwrap(),
                    narration: s.narration.clone(),
                    cues: vec![RelativeCue {
                        start_ms: 0,
                        end_ms: 1990,
                        text: s.narration,
                    }],
                    pause_ms: 200,
                    thinking_ms: 0,
                };
                let result =
                    render_course(&dir.join("render"), exe, probe, &[track], |_| Ok(())).unwrap();
                let course = &result
                    .files
                    .iter()
                    .find(|(n, _)| n == "course.mp4")
                    .unwrap()
                    .1;
                let delta = frame(course, "0.08")
                    .iter()
                    .zip(frame(course, "1.52"))
                    .filter(|(a, b)| (*a).abs_diff(*b) > 15)
                    .count();
                assert!(
                    delta > 250,
                    "dynamic track was flattened when muxing final MP4"
                );
            }
        }
    }
}
