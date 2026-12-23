//! Read-only, fixed-name legacy scan. Never follows a manifest's path, runs a
//! profile, copies a reference voice, or promotes any historical review.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};
use studio_domain::{sha256_hex, validate_draft, DraftCourse};

const JSON_MAX: u64 = 16 * 1024 * 1024;
const SOURCE_MAX: u64 = 200 * 1024 * 1024;
const MAX_UNITS: usize = 10_000;
const MAX_PAGES: u32 = 10_000;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyImportStatus {
    ReadyForReadOnlyCopy,
    ReadOnlyLossyWarning,
    Unrecognized,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyProjectInspection {
    pub format: String,
    pub title: String,
    pub status: LegacyImportStatus,
    pub review_bound: bool,
    pub explanation: String,
    pub source_sha256: Option<String>,
    pub pptx_sha256: Option<String>,
    pub unit_count: usize,
    pub page_count: u32,
    pub can_fork: bool,
    pub receipt_state: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyUnit {
    pub id: String,
    pub page: u32,
    pub chapter: u32,
    pub title: Option<String>,
    pub narration: String,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacySnapshot {
    pub inspection: LegacyProjectInspection,
    pub units: Vec<LegacyUnit>,
    pub warnings: Vec<String>,
    pub draft: Option<DraftCourse>,
}

fn error(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn redirected(meta: &fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    false
}
fn root(dir: &Path) -> Result<PathBuf, String> {
    if !dir.is_absolute()
        || dir
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("旧课程目录必须是绝对安全路径".into());
    }
    #[cfg(windows)]
    if !matches!(dir.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)|std::path::Prefix::VerbatimDisk(_)))
    {
        return Err("旧课只允许本机普通磁盘目录".into());
    }
    for p in dir.ancestors() {
        let m = fs::symlink_metadata(p).map_err(error)?;
        if redirected(&m) || !m.is_dir() {
            return Err("旧课程目录含重定向或不是普通目录".into());
        }
    }
    dir.canonicalize().map_err(error)
}
fn file(root: &Path, name: &str, max: u64) -> Result<Option<(PathBuf, File)>, String> {
    let mut p = root.to_owned();
    let mut it = Path::new(name).components().peekable();
    while let Some(c) = it.next() {
        let std::path::Component::Normal(c) = c else {
            return Err("旧课固定文件路径不合法".into());
        };
        p.push(c);
        let m = match fs::symlink_metadata(&p) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(error(e)),
        };
        if redirected(&m)
            || if it.peek().is_some() {
                !m.is_dir()
            } else {
                !m.is_file()
            }
        {
            return Err(format!("旧课文件 {name} 含重定向或不是常规文件"));
        }
    }
    if p.canonicalize().map_err(error)? != p {
        return Err(format!("旧课文件 {name} 路径已重定向"));
    }
    let f = File::open(&p).map_err(error)?;
    let m = f.metadata().map_err(error)?;
    if !m.is_file() || m.len() > max {
        return Err(format!("旧课文件 {name} 非常规或超出大小限制"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if m.nlink() != 1 {
            return Err(format!("旧课文件 {name} 是硬链接"));
        }
    }
    if p.canonicalize().map_err(error)? != p {
        return Err("读取时文件位置发生变化".into());
    }
    Ok(Some((p, f)))
}
fn read(root: &Path, name: &str, max: u64) -> Result<Option<Vec<u8>>, String> {
    let Some((p, f)) = file(root, name, max)? else {
        return Ok(None);
    };
    let mut b = Vec::new();
    f.take(max + 1).read_to_end(&mut b).map_err(error)?;
    if b.len() as u64 > max || p.canonicalize().map_err(error)? != p {
        return Err("读取旧课文件过程中检测到变化或超量".into());
    }
    Ok(Some(b))
}
fn stream_hash(root: &Path, name: &str, max: u64) -> Result<Option<String>, String> {
    let Some((p, f)) = file(root, name, max)? else {
        return Ok(None);
    };
    let mut h = Sha256::new();
    let length = io::copy(&mut f.take(max + 1), &mut h).map_err(error)?;
    if length > max || p.canonicalize().map_err(error)? != p {
        return Err("读取旧课文件过程中检测到变化或超量".into());
    }
    Ok(Some(
        h.finalize().iter().map(|b| format!("{b:02x}")).collect(),
    ))
}
fn parse(bytes: &[u8]) -> Result<Value, String> {
    // BOM is accepted (legacy PowerShell writes UTF-8 BOM).
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    // Duplicate keys must not conceal fields or semantic content.
    struct Unique(Value);
    impl<'de> Deserialize<'de> for Unique {
        fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
            struct V;
            impl<'de> serde::de::Visitor<'de> for V {
                type Value = Unique;
                fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                    write!(f, "unique JSON value")
                }
                fn visit_bool<E: serde::de::Error>(self, v: bool) -> Result<Unique, E> {
                    Ok(Unique(v.into()))
                }
                fn visit_i64<E: serde::de::Error>(self, v: i64) -> Result<Unique, E> {
                    Ok(Unique(v.into()))
                }
                fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Unique, E> {
                    Ok(Unique(v.into()))
                }
                fn visit_f64<E: serde::de::Error>(self, v: f64) -> Result<Unique, E> {
                    serde_json::Number::from_f64(v)
                        .map(|n| Unique(Value::Number(n)))
                        .ok_or_else(|| E::custom("nonfinite number"))
                }
                fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Unique, E> {
                    Ok(Unique(v.into()))
                }
                fn visit_string<E: serde::de::Error>(self, v: String) -> Result<Unique, E> {
                    Ok(Unique(v.into()))
                }
                fn visit_unit<E: serde::de::Error>(self) -> Result<Unique, E> {
                    Ok(Unique(Value::Null))
                }
                fn visit_none<E: serde::de::Error>(self) -> Result<Unique, E> {
                    Ok(Unique(Value::Null))
                }
                fn visit_seq<A: serde::de::SeqAccess<'de>>(
                    self,
                    mut a: A,
                ) -> Result<Unique, A::Error> {
                    let mut v = Vec::new();
                    while let Some(Unique(x)) = a.next_element()? {
                        v.push(x);
                    }
                    Ok(Unique(Value::Array(v)))
                }
                fn visit_map<A: serde::de::MapAccess<'de>>(
                    self,
                    mut a: A,
                ) -> Result<Unique, A::Error> {
                    let mut m = Map::new();
                    while let Some((k, Unique(v))) = a.next_entry::<String, Unique>()? {
                        if m.insert(k, v).is_some() {
                            return Err(serde::de::Error::custom("duplicate JSON key"));
                        }
                    }
                    Ok(Unique(Value::Object(m)))
                }
            }
            d.deserialize_any(V)
        }
    }
    serde_json::from_slice::<Unique>(bytes)
        .map(|u| u.0)
        .map_err(|_| "旧课 JSON 格式无效或字段重复".into())
}
fn as_hash(v: Option<&Value>) -> Option<String> {
    v?.as_str()
        .filter(|h| {
            h.len() == 64
                && h.bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        })
        .map(str::to_owned)
}
fn u32_value(v: Option<&Value>) -> Option<u32> {
    u32::try_from(v?.as_u64()?).ok().filter(|n| *n > 0)
}
fn keys(o: &Value, allowed: &[&str]) -> Result<(), String> {
    let m = o.as_object().ok_or("未识别对象结构")?;
    if m.keys().any(|k| !allowed.contains(&k.as_str())) {
        return Err("存在专用字段、宏、肖像或未支持的旧格式，禁止无损转换".into());
    }
    Ok(())
}
fn millis(obj: &mut Map<String, Value>, from: &str, to: &str) -> Result<(), String> {
    if let Some(v) = obj.remove(from) {
        let sec = v.as_f64().ok_or("旧课时间字段无效")?;
        let ms = sec * 1000.0;
        if !ms.is_finite() || ms < 0.0 || ms > u32::MAX as f64 || (ms - ms.round()).abs() > 0.00001
        {
            return Err("旧课时间不能无损转为整数毫秒".into());
        }
        obj.insert(to.into(), Value::from(ms.round() as u32));
    }
    Ok(())
}
fn convert(manifest: &Value, pages: u32, ppt: &str, is_v3: bool) -> Result<DraftCourse, String> {
    keys(
        manifest,
        &[
            "title",
            "audience",
            "source_sha256",
            "profile",
            "chapters",
            "core_items",
            "units",
            "critical_phrases",
            "protected_terms",
            "page_count",
            "schema_version",
            "version",
        ],
    )?;
    for v in ["schema_version", "version"] {
        if let Some(version) = manifest.get(v) {
            if version.as_u64() != Some(if is_v3 { 3 } else { 1 }) {
                return Err("旧课版本未支持".into());
            }
        }
    }
    let mut v = manifest.clone();
    let o = v.as_object_mut().ok_or("旧课结构无效")?;
    o.remove("profile");
    o.remove("version");
    o.insert("schema_version".into(), 1.into());
    o.insert("page_count".into(), pages.into());
    o.insert("source_sha256".into(), ppt.into());
    for unit in o
        .get_mut("units")
        .and_then(Value::as_array_mut)
        .ok_or("旧课没有正规语段")?
    {
        keys(
            unit,
            &[
                "id",
                "page",
                "chapter",
                "narration",
                "tts_input",
                "core_ids",
                "reference",
                "speed",
                "temperature",
                "pause_after",
                "thinking_seconds",
                "seed",
                "kind",
                "question_id",
                "card",
                "visual",
            ],
        )?;
        let u = unit.as_object_mut().unwrap();
        millis(u, "pause_after", "pause_after_ms")?;
        millis(u, "thinking_seconds", "thinking_ms")?;
        u.entry("kind").or_insert("lecture".into());
        if let Some(vis) = u.get_mut("visual") {
            keys(vis, &["image", "marks", "board"])?;
            if vis.get("image").is_some_and(|x| !x.is_null()) {
                return Err("含旧生成图，无法无损迁移至本机授权源，请保留只读".into());
            }
            if let Some(marks) = vis.get_mut("marks") {
                for mark in marks.as_array_mut().ok_or("旧标注结构无效")? {
                    keys(
                        mark,
                        &[
                            "target",
                            "box",
                            "kind",
                            "color",
                            "anchor",
                            "start",
                            "draw_seconds",
                            "end",
                        ],
                    )?;
                    let m = mark.as_object_mut().unwrap();
                    millis(m, "start", "start_ms")?;
                    millis(m, "draw_seconds", "draw_ms")?;
                    millis(m, "end", "end_ms")?;
                }
            }
            if let Some(board) = vis.get_mut("board").filter(|v| !v.is_null()) {
                keys(board, &["title", "flow", "items"])?;
                for item in board
                    .get_mut("items")
                    .and_then(Value::as_array_mut)
                    .ok_or("旧板书结构无效")?
                {
                    keys(item, &["text", "anchor", "start", "draw_seconds", "end"])?;
                    let item = item.as_object_mut().unwrap();
                    millis(item, "start", "start_ms")?;
                    millis(item, "draw_seconds", "draw_ms")?;
                    millis(item, "end", "end_ms")?;
                }
            }
        }
    }
    let draft: DraftCourse =
        serde_json::from_value(v).map_err(|_| "旧稿字段无法无损转换为当前结构")?;
    validate_draft(&draft).map_err(|_| "旧稿结构或覆盖不符合当前规范，请保留只读并重新核对")?;
    Ok(draft)
}
fn units(v: &Value) -> Result<Vec<LegacyUnit>, String> {
    let Some(list) = v.get("units").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    if list.len() > MAX_UNITS {
        return Err("旧课语段超过数量限制".into());
    }
    list.iter()
        .map(|u| {
            let text = u
                .get("narration")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty() && s.len() <= 65536)
                .ok_or("旧课含无效讲稿")?;
            let id = u
                .get("id")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty() && s.len() <= 128)
                .ok_or("旧课含无效语段标识")?;
            let page = u32_value(u.get("page"))
                .filter(|n| *n <= MAX_PAGES)
                .ok_or("旧课含无效页码")?;
            let chapter = u32_value(u.get("chapter")).ok_or("旧课含无效章节标识")?;
            Ok(LegacyUnit {
                id: id.into(),
                page,
                chapter,
                title: u.get("title").and_then(Value::as_str).map(str::to_owned),
                narration: text.into(),
            })
        })
        .collect()
}
fn historical_state(
    reports: &BTreeMap<&str, Value>,
    plan: &str,
    ppt: Option<&str>,
    pages: u32,
    units: &[LegacyUnit],
    manifest: &Value,
    index: bool,
) -> String {
    let Some(content) = reports.get("report/content_review.json") else {
        return "unverified".into();
    };
    if content.get("status").and_then(Value::as_str) != Some("PASSED") {
        return "invalid".into();
    }
    let Some(bound) = as_hash(content.get("course_plan_sha256")) else {
        return "unbound".into();
    };
    if bound != plan || as_hash(content.get("source_sha256")).as_deref() != ppt || ppt.is_none() {
        return "invalid".into();
    }
    let review_pages = content
        .get("reviewed_pages")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|v| v.as_u64()).collect::<BTreeSet<_>>());
    let review_core = content
        .get("core_ids_reviewed")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<BTreeSet<_>>());
    let core = manifest
        .get("core_items")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|c| c.get("id").and_then(Value::as_str))
                .collect::<BTreeSet<_>>()
        });
    if review_pages != Some((1..=u64::from(pages)).collect())
        || core.is_none()
        || review_core != core
        || content
            .get("basis")
            .and_then(Value::as_str)
            .is_none_or(|s| s.trim().is_empty())
    {
        return "invalid".into();
    }
    let Some(q) = reports.get("report/media_qc.json") else {
        return "unverified".into();
    };
    let Some(d) = reports.get("director.json") else {
        return "invalid".into();
    };
    let full = as_hash(d.get("full_sha256"));
    if as_hash(d.get("course_plan_sha256")).as_deref() != Some(plan)
        || full.is_none()
        || full != as_hash(q.get("full_video_sha256"))
        || as_hash(q.get("source_sha256")).as_deref() != ppt
        || q.get("status").and_then(Value::as_str)
            != Some("MACHINE_QC_PASSED_PENDING_PRIMARY_REVIEW")
        || q.get("errors")
            .and_then(Value::as_array)
            .is_none_or(|a| !a.is_empty())
    {
        return "invalid".into();
    }
    let Some(primary) = reports.get("report/primary_review.json") else {
        return "machine_pass_claim_waiting_review".into();
    };
    let reviewed = primary
        .get("reviewed_scene_ids")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).collect::<BTreeSet<_>>());
    if primary.get("status").and_then(Value::as_str) != Some("PASSED")
        || as_hash(primary.get("full_video_sha256")) != full
        || reviewed != Some(units.iter().map(|u| u.id.as_str()).collect())
        || primary
            .get("basis")
            .and_then(Value::as_str)
            .is_none_or(|s| s.trim().is_empty())
    {
        return "invalid".into();
    }
    if index && d.get("status").and_then(Value::as_str) == Some("DELIVERED_WITH_QC") {
        "historical_delivery".into()
    } else {
        "unverified".into()
    }
}
fn unknown(explanation: String) -> LegacySnapshot {
    LegacySnapshot {
        inspection: LegacyProjectInspection {
            format: "unknown".into(),
            title: "无法识别目录".into(),
            status: LegacyImportStatus::Unrecognized,
            review_bound: false,
            explanation,
            source_sha256: None,
            pptx_sha256: None,
            unit_count: 0,
            page_count: 0,
            can_fork: false,
            receipt_state: "unverified".into(),
        },
        units: vec![],
        warnings: vec![],
        draft: None,
    }
}
pub fn scan_legacy_project(dir: &Path) -> Result<LegacySnapshot, String> {
    let root = root(dir)?;
    let mut hashes = BTreeMap::new();
    let mut values = BTreeMap::new();
    let mut warnings = Vec::new();
    for name in [
        "course.json",
        "v3_course_plan.json",
        "inventory.json",
        "director.json",
        "report/content_review.json",
        "report/media_qc.json",
        "report/primary_review.json",
    ] {
        let raw = read(&root, name, JSON_MAX)?;
        hashes.insert(name, raw.as_ref().map(|b| sha256_hex(b)));
        if let Some(raw) = raw {
            match parse(&raw) {
                Ok(v) => {
                    values.insert(name, v);
                }
                Err(e) if matches!(name, "course.json" | "v3_course_plan.json") => return Err(e),
                Err(_) => warnings.push(format!("旧 {name} 无法解析，历史回执未核验")),
            }
        }
    }
    let is_v3 = values.contains_key("v3_course_plan.json");
    let chosen = if is_v3 {
        "v3_course_plan.json"
    } else {
        "course.json"
    };
    let Some(manifest) = values.get(chosen) else {
        return Ok(unknown(
            "未找到受支持的 course.json 或 v3_course_plan.json".into(),
        ));
    };
    let both = values.contains_key("v3_course_plan.json") && values.contains_key("course.json");
    // Voice review body may contain private reviewer notes. It influences
    // the scan fingerprint only; never parse/display these notes.
    hashes.insert(
        "report/voice_review.json",
        stream_hash(&root, "report/voice_review.json", JSON_MAX)?,
    );
    let original = stream_hash(&root, "source/training.pptx", SOURCE_MAX)?;
    hashes.insert("source/training.pptx", original.clone());
    let index = stream_hash(&root, "output/交付索引.md", JSON_MAX)?;
    hashes.insert("output/交付索引.md", index.clone());
    let source_sha256 = sha256_hex(&serde_json::to_vec(&hashes).map_err(error)?);
    let raw_count = manifest
        .get("units")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    if raw_count > MAX_UNITS {
        return Err("旧课语段超过数量限制".into());
    }
    let (units, unit_error) = match units(manifest) {
        Ok(v) => (v, None),
        Err(e) => (vec![], Some(e)),
    };
    let title = manifest
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty() && s.len() <= 4096)
        .unwrap_or("未命名旧课程")
        .to_owned();
    let inv = values.get("inventory.json");
    let declared = as_hash(manifest.get("source_sha256"));
    let inv_sha = inv.and_then(|i| as_hash(i.get("source_sha256")));
    let mp = u32_value(manifest.get("page_count"));
    let ip = inv.and_then(|i| u32_value(i.get("page_count")));
    let inferred = units.iter().map(|u| u.page).max().unwrap_or(0);
    let pages = mp.or(ip).unwrap_or(inferred);
    if pages > MAX_PAGES {
        return Err("旧课页码数量超过限制".into());
    }
    let mut reason = unit_error;
    if both {
        reason = Some("同时存在 V3 与通用清单，已优先展示 V3；结构歧义，不能无损转换".to_owned());
    } else if declared.is_none()
        || inv.is_some() && inv_sha != declared
        || original.is_some() && original != declared
        || mp.is_some() && ip.is_some() && mp != ip
    {
        reason = Some("旧课原件指纹或页数声明不一致/缺失，需先核对原件".into());
    } else if mp.is_none() && ip.is_none() {
        reason = Some("旧课无独立总页数声明，仅展示语段页序；无法证明原课件页覆盖完整".into());
    } else if warnings.iter().any(|w| w.contains("inventory.json")) {
        reason = Some("旧库存清单损坏，不能无损转换".into());
    }
    if original.is_none() {
        warnings.push("原始PPT未实物核验；未来制作必须重选原件并核对所声明的 SHA-256".into());
    } else {
        warnings.push(
            "旧PPT仅流式核对文件 SHA-256，未解析内容或宏；重选原件时须通过当前安全导入检查。"
                .into(),
        );
    }
    warnings.push("旧版 profile、旧程序、声音授权及媒体/人工签收未继承；所有历史状态仅为声明，不授予当前交付资格".into());
    let mut draft = None;
    if reason.is_none() {
        match convert(manifest, pages, declared.as_deref().unwrap_or(""), is_v3) {
            Ok(d) => draft = Some(d),
            Err(e) => reason = Some(e),
        }
    }
    if let Some(e) = &reason {
        warnings.push(e.clone());
    }
    let can_fork = draft.is_some();
    let state = if warnings.iter().any(|w| w.contains("无法解析"))
        || original.is_some() && original != declared
        || inv.is_some() && inv_sha != declared
    {
        "invalid".into()
    } else {
        historical_state(
            &values,
            hashes[chosen].as_deref().unwrap(),
            declared.as_deref(),
            pages,
            &units,
            manifest,
            index.is_some(),
        )
    };
    let explanation = reason.unwrap_or_else(|| {
        "允许建立只读稿件副本；仍需重新绑定原件、讲师、审稿与生产。未修改旧目录。".into()
    });
    Ok(LegacySnapshot {
        inspection: LegacyProjectInspection {
            format: if is_v3 { "legacy_v3" } else { "legacy_course" }.into(),
            title,
            status: if can_fork {
                LegacyImportStatus::ReadyForReadOnlyCopy
            } else {
                LegacyImportStatus::ReadOnlyLossyWarning
            },
            review_bound: false,
            explanation,
            source_sha256: Some(source_sha256),
            pptx_sha256: original.or(declared),
            unit_count: raw_count,
            page_count: pages,
            can_fork,
            receipt_state: state,
        },
        units,
        warnings,
        draft,
    })
}
/// Compatibility only: inspecting does not mean importing or writing a file.
pub fn inspect_legacy_project(dir: &Path) -> LegacyProjectInspection {
    scan_legacy_project(dir)
        .unwrap_or_else(|e| unknown(e))
        .inspection
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn fixture(v3: bool) -> Value {
        let mut v = json!({
            "title":"合成旧课","audience":"测试","source_sha256":"a".repeat(64),"profile":"..\\私人路径\\profile.py",
            "chapters":[{"id":1,"title":"入门"}],"core_items":[{"id":"k","page":1,"text":"原稿要点"}],
            "units":[{"id":"u","page":1,"chapter":1,"narration":"原稿要点","tts_input":"原稿要点","core_ids":["k"],
                "kind":"lecture","reference":"neutral","speed":0.98,"temperature":0.85,"seed":42,
                "pause_after":0.35,"thinking_seconds":0,"visual":{"marks":[{"target":"要点","box":[10,10,100,50],"kind":"circle","anchor":"要点","start":0.125,"draw_seconds":1.2}]}}]
        });
        if v3 {
            v["schema_version"] = json!(3);
            v["page_count"] = json!(1);
        }
        v
    }
    fn put(root: &Path, name: &str, v: &Value) {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, serde_json::to_vec(v).unwrap()).unwrap();
    }
    #[test]
    fn common_and_v3_normalize_without_touching_old_source_or_profile() {
        for v3 in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path().canonicalize().unwrap();
            let manifest = fixture(v3);
            let filename = if v3 {
                "v3_course_plan.json"
            } else {
                "course.json"
            };
            put(&root, filename, &manifest);
            put(
                &root,
                "inventory.json",
                &json!({"page_count":1,"source_sha256":"a".repeat(64)}),
            );
            let old = fs::read(root.join(filename)).unwrap();
            let scanned = scan_legacy_project(&root).unwrap();
            assert_eq!(
                scanned.inspection.status,
                LegacyImportStatus::ReadyForReadOnlyCopy
            );
            assert!(!scanned.inspection.review_bound);
            assert_eq!(
                scanned.inspection.pptx_sha256.as_deref(),
                Some("a".repeat(64).as_str())
            );
            assert_eq!(scanned.inspection.unit_count, 1);
            let draft = scanned.draft.unwrap();
            assert_eq!(draft.units[0].pause_after_ms, 350);
            let marks = &draft.units[0].visual.as_ref().unwrap().marks;
            assert_eq!((marks[0].start_ms, marks[0].draw_ms), (Some(125), 1200));
            assert_eq!(fs::read(root.join(filename)).unwrap(), old);
            let first_hash = scanned.inspection.source_sha256;
            put(
                &root,
                "report/content_review.json",
                &json!({"status":"PASSED","source_sha256":"a".repeat(64)}),
            );
            let unbound = scan_legacy_project(&root).unwrap();
            assert_eq!(unbound.inspection.receipt_state, "unbound");
            assert_ne!(unbound.inspection.source_sha256, first_hash);
        }
    }
    #[test]
    fn v3_priority_dual_layout_and_unknown_content_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let mut v = fixture(true);
        v["title"] = json!("V3");
        put(&root, "v3_course_plan.json", &v);
        put(&root, "course.json", &fixture(false));
        let s = scan_legacy_project(&root).unwrap();
        assert_eq!(s.inspection.title, "V3");
        assert!(!s.inspection.can_fork);
        fs::remove_file(root.join("course.json")).unwrap();
        v["units"][0]["presenter"] = json!({"file":"../outside.mp4"});
        put(&root, "v3_course_plan.json", &v);
        let s = scan_legacy_project(&root).unwrap();
        assert_eq!(s.units.len(), 1);
        assert_eq!(
            s.inspection.status,
            LegacyImportStatus::ReadOnlyLossyWarning
        );
        assert!(s.draft.is_none());
        v["units"] = json!([{"id":"new","script":"未知变体"}]);
        put(&root, "v3_course_plan.json", &v);
        let s = scan_legacy_project(&root).unwrap();
        assert_eq!(s.inspection.unit_count, 1);
        assert!(!s.inspection.can_fork);
    }
    #[test]
    fn duplicate_keys_and_symlink_are_rejected_and_actual_ppt_fingerprint_is_separate() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        fs::write(root.join("course.json"), br#"{"title":"a","title":"b"}"#).unwrap();
        assert!(scan_legacy_project(&root).is_err());
        put(&root, "course.json", &fixture(false));
        fs::create_dir(root.join("source")).unwrap();
        fs::write(root.join("source/training.pptx"), b"synthetic original").unwrap();
        let s = scan_legacy_project(&root).unwrap();
        assert_eq!(
            s.inspection.pptx_sha256,
            Some(sha256_hex(b"synthetic original"))
        );
        assert!(!s.inspection.can_fork);
        #[cfg(unix)]
        {
            let other = tempfile::tempdir().unwrap();
            fs::write(other.path().join("external"), b"private not read").unwrap();
            fs::remove_file(root.join("source/training.pptx")).unwrap();
            std::os::unix::fs::symlink(
                other.path().join("external"),
                root.join("source/training.pptx"),
            )
            .unwrap();
            assert!(scan_legacy_project(&root).is_err());
        }
    }
    #[test]
    fn machine_pass_and_delivery_are_historical_claims_only() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let v = fixture(false);
        put(&root, "course.json", &v);
        let plan = sha256_hex(&fs::read(root.join("course.json")).unwrap());
        let full = "b".repeat(64);
        put(
            &root,
            "report/content_review.json",
            &json!({"status":"PASSED","source_sha256":"a".repeat(64),"course_plan_sha256":plan,"reviewed_pages":[1],"core_ids_reviewed":["k"],"basis":"合成"}),
        );
        put(
            &root,
            "director.json",
            &json!({"status":"DELIVERED_WITH_QC","course_plan_sha256":plan,"full_sha256":full}),
        );
        put(
            &root,
            "report/media_qc.json",
            &json!({"status":"MACHINE_QC_PASSED_PENDING_PRIMARY_REVIEW","source_sha256":"a".repeat(64),"full_video_sha256":full,"errors":[]}),
        );
        assert_eq!(
            scan_legacy_project(&root).unwrap().inspection.receipt_state,
            "machine_pass_claim_waiting_review"
        );
        put(
            &root,
            "report/primary_review.json",
            &json!({"status":"PASSED","full_video_sha256":full,"reviewed_scene_ids":["u"],"basis":"合成"}),
        );
        fs::create_dir(root.join("output")).unwrap();
        fs::write(root.join("output/交付索引.md"), b"historic only").unwrap();
        let s = scan_legacy_project(&root).unwrap();
        assert_eq!(s.inspection.receipt_state, "historical_delivery");
        assert!(!s.inspection.review_bound);
        put(
            &root,
            "report/content_review.json",
            &json!({"status":"PASSED","course_plan_sha256":"c".repeat(64)}),
        );
        assert_eq!(
            scan_legacy_project(&root).unwrap().inspection.receipt_state,
            "invalid"
        );
    }
}
