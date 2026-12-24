//! Static classroom interaction cards. Layout follows the project's original
//! TrainingVoiceOffline course.py card_image() typography and coordinates.
//! The trusted offline runtime and fonts must be selected by the caller, never
//! by project JSON. Only a compiled-in, fixed Python program is executed.
use serde::Serialize;
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum QuizStage {
    Question,
    Answer,
}
#[derive(Debug, Clone, Serialize)]
pub struct QuizCard {
    pub stage: QuizStage,
    pub question_id: String,
    pub question: String,
    pub options: Vec<String>,
    pub answer: Option<String>,
    pub takeaway: Option<String>,
}

// Fixed executable source, not user-controlled or loaded from a work directory.
// stdin is only JSON data; stdout is only the bounded generated PNG. No file
// from the project is opened by the helper, and no network API is used.
const RENDERER: &str = r#"
import io, json, sys, unicodedata
from PIL import Image, ImageDraw, ImageFont
card=json.load(sys.stdin)
normal=ImageFont.truetype(sys.argv[1],36)
bold=ImageFont.truetype(sys.argv[2],44)
im=Image.new('RGB',(1920,1080),'#f1f4f9')
d=ImageDraw.Draw(im)
def validate(text,font):
    missing=font.getmask('\U0010ffff',mode='L')
    notdef=(missing.size,bytes(missing))
    for ch in set(text):
        if ch in ('\n',' ') or ch.isspace() and unicodedata.category(ch)=='Zs':
            continue
        if unicodedata.category(ch).startswith('C'):
            raise ValueError('unsupported control or format character')
        mask=font.getmask(ch, mode='L')
        if (mask.size,bytes(mask))==notdef or not mask.getbbox():
            raise ValueError('required font lacks a printable glyph U+%04X'%ord(ch))
def fit(text,font,width):
    validate(text,font)
    lines=[];line=''
    for ch in text:
        if ch=='\n':
            lines.append(line);line='';continue
        if d.textlength(line+ch,font=font)>width and line:
            lines.append(line);line=ch
        else: line+=ch
    if line: lines.append(line)
    return lines
def paint(x,y,text,font,color,max_width,max_y):
    validate(text,font)
    b=d.textbbox((x,y),text,font=font)
    if d.textlength(text,font=font)>max_width or b[0]<0 or b[1]<0 or b[2]>1920 or b[3]>max_y:
        raise ValueError('Quiz card too dense; edit visible text rather than clipping')
    d.text((x,y),text,font=font,fill=color)
paint(120,60,'课堂互动 · '+card['question_id'],normal,'#138668',1660,130)
y=135
for line in fit(card['question'],bold,1660):
    paint(120,y,line,bold,'#102d5b',1660,850);y+=62
y+=35
for text in card['options']:
    for line in fit(text,normal,1630):
        paint(140,y,line,normal,'#334c6d',1630,850);y+=50
    y+=12
if card['stage']=='answer':
    y+=15
    for text,col in [('正确判断：'+card['answer'],'#138668'),(card.get('takeaway') or '','#334c6d')]:
        for line in fit(text,normal,1660):
            paint(120,y,line,normal,col,1660,850);y+=52
if y>850: raise ValueError('Quiz card too dense; shorten visible text')
buf=io.BytesIO();im.save(buf,format='PNG');sys.stdout.buffer.write(buf.getvalue())
"#;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn safe_existing(path: &Path, dir: bool) -> Result<PathBuf, String> {
    if !path.is_absolute()
        || path
            .components()
            .any(|p| matches!(p, std::path::Component::ParentDir))
    {
        return Err("quiz renderer requires absolute resource paths".into());
    }
    for part in path.ancestors() {
        let meta = match fs::symlink_metadata(part) {
            Ok(m) => m,
            Err(e) if part != path && e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(err(e)),
        };
        if meta.is_symlink() {
            return Err("quiz resource path is redirected".into());
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("quiz resource path is a reparse point".into());
            }
        }
    }
    let meta = fs::metadata(path).map_err(err)?;
    if if dir { !meta.is_dir() } else { !meta.is_file() } {
        return Err("invalid quiz resource path type".into());
    }
    fs::canonicalize(path).map_err(err)
}
fn content_ok(text: &str, max: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= max
        && !text.chars().any(|c| c.is_control() && c != '\n')
}
fn validate_card(card: &QuizCard) -> Result<(), String> {
    if !content_ok(&card.question_id, 128)
        || card.question_id.contains('\n')
        || !content_ok(&card.question, 1000)
        || !(2..=12).contains(&card.options.len())
        || card.options.iter().any(|o| !content_ok(o, 1000))
    {
        return Err("invalid quiz card question/options".into());
    }
    match card.stage {
        QuizStage::Question if card.answer.is_some() || card.takeaway.is_some() => {
            Err("question card must not reveal answer or takeaway".into())
        }
        QuizStage::Answer
            if !card.answer.as_deref().is_some_and(|s| content_ok(s, 1000))
                || card
                    .takeaway
                    .as_deref()
                    .is_some_and(|s| !content_ok(s, 1000)) =>
        {
            Err("invalid answer/takeaway".into())
        }
        _ => Ok(()),
    }
}
/// Generate a real, bounded 1920x1080 PNG with trusted offline Pillow. The
/// `Question` stage never permits answer text; `Answer` requires one. Fonts
/// are caller-verified application/system assets. Output must not already exist.
pub fn render_quiz_card(
    python: &Path,
    font: &Path,
    bold_font: &Path,
    output: &Path,
    card: &QuizCard,
) -> Result<(), String> {
    validate_card(card)?;
    let python = safe_existing(python, false)?;
    let font = safe_existing(font, false)?;
    let bold = safe_existing(bold_font, false)?;
    if output.extension().and_then(|s| s.to_str()) != Some("png") || output.file_name().is_none() {
        return Err("quiz output must be a PNG path".into());
    }
    let parent = safe_existing(
        output.parent().ok_or("missing quiz output directory")?,
        true,
    )?;
    let destination = parent.join(output.file_name().ok_or("invalid quiz output basename")?);
    if fs::symlink_metadata(&destination).is_ok() {
        return Err("quiz output already exists".into());
    }
    let mut cmd = Command::new(&python);
    crate::hide_window(&mut cmd);
    let mut child = cmd
        .args(["-I", "-B", "-c", RENDERER])
        .arg(font)
        .arg(bold)
        .current_dir(python.parent().ok_or("missing runtime directory")?)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(err)?;
    let bytes = serde_json::to_vec(card).map_err(err)?;
    if let Err(e) = child
        .stdin
        .take()
        .ok_or("missing quiz renderer input")?
        .write_all(&bytes)
    {
        let _ = child.kill();
        let _ = child.wait();
        return Err(err(e));
    }
    let result = child.wait_with_output().map_err(err)?;
    if !result.status.success() {
        return Err(format!(
            "offline quiz renderer failed: {}",
            String::from_utf8_lossy(&result.stderr)
                .chars()
                .rev()
                .take(500)
                .collect::<String>()
                .chars()
                .rev()
                .collect::<String>()
        ));
    }
    let data = result.stdout;
    if !(33..=16 * 1024 * 1024).contains(&data.len())
        || !data.starts_with(b"\x89PNG\r\n\x1a\n")
        || &data[12..16] != b"IHDR"
        || u32::from_be_bytes(data[16..20].try_into().map_err(err)?) != 1920
        || u32::from_be_bytes(data[20..24].try_into().map_err(err)?) != 1080
    {
        return Err("quiz renderer did not return valid 1920x1080 PNG".into());
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&destination)
        .map_err(err)?;
    if let Err(e) = file.write_all(&data).and_then(|_| file.sync_all()) {
        drop(file);
        let _ = fs::remove_file(&destination);
        return Err(err(e));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn card() -> QuizCard {
        QuizCard {
            stage: QuizStage::Question,
            question_id: "Q1".into(),
            question: "设备运行前应该做什么？".into(),
            options: vec!["A. 确认安全条件".into(), "B. 直接启动".into()],
            answer: None,
            takeaway: None,
        }
    }
    #[test]
    fn question_never_accepts_answers() {
        let mut q = card();
        assert!(validate_card(&q).is_ok());
        q.answer = Some("A".into());
        assert!(validate_card(&q).is_err());
        q.stage = QuizStage::Answer;
        assert!(validate_card(&q).is_ok());
        q.answer = None;
        assert!(validate_card(&q).is_err());
    }
    #[test]
    #[ignore = "requires trusted native Python/Pillow and CJK fonts; run explicitly"]
    fn real_chinese_question_and_answer_card() {
        let p = fs::canonicalize(
            std::env::var_os("STUDIO_TEST_PYTHON").expect("set STUDIO_TEST_PYTHON"),
        )
        .unwrap();
        let f =
            fs::canonicalize(std::env::var_os("STUDIO_TEST_FONT").expect("set STUDIO_TEST_FONT"))
                .unwrap();
        let b = fs::canonicalize(
            std::env::var_os("STUDIO_TEST_BOLD_FONT").expect("set STUDIO_TEST_BOLD_FONT"),
        )
        .unwrap();
        let dir = std::env::temp_dir().join(format!(
            "studio-quiz-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let q = dir.join("question.png");
        let a = dir.join("answer.png");
        let mut data = card();
        render_quiz_card(&p, &f, &b, &q, &data).unwrap();
        data.stage = QuizStage::Answer;
        data.answer = Some("A. 确认安全条件".into());
        data.takeaway = Some("按规定检查后再操作。".into());
        render_quiz_card(&p, &f, &b, &a, &data).unwrap();
        assert_ne!(fs::read(&q).unwrap(), fs::read(&a).unwrap());
        let check=Command::new(&p).args(["-I","-c","from PIL import Image, ImageChops; import sys; q=Image.open(sys.argv[1]); a=Image.open(sys.argv[2]); assert q.size==a.size==(1920,1080); d=ImageChops.difference(q,a); box=d.getbbox(); assert box and box[1]>300 and box[3]<850"]).arg(&q).arg(&a).status().unwrap();
        assert!(check.success());
        let too_dense = dir.join("too-dense.png");
        data.options = vec!["安全".repeat(400), "B".into()];
        assert!(render_quiz_card(&p, &f, &b, &too_dense, &data).is_err());
        assert!(!too_dense.exists());
        let missing = dir.join("missing.png");
        assert!(render_quiz_card(&p, &dir.join("bad.ttf"), &b, &missing, &data).is_err());
        assert!(!missing.exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
