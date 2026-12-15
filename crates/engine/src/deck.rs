use crate::registry::sha256_hex;
use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use thiserror::Error;

const MAX_PPTX_BYTES: u64 = 200 * 1024 * 1024; // 200 MB safety ceiling

#[derive(Debug, Error)]
pub enum DeckError {
    #[error("only .pptx files are supported (got: {0})")]
    UnsupportedExtension(String),
    #[error("file exceeds 200 MB limit ({0} bytes)")]
    TooLarge(u64),
    #[error("corrupt or encrypted file: missing ZIP PK header")]
    InvalidArchiveHeader,
    #[error("macro-enabled or VBA payload rejected for security")]
    MacroRejected,
    #[error("external remote media relationship rejected")]
    ExternalMediaRejected,
    #[error("snapshot checksum mismatch after copy")]
    SnapshotVerificationFailed,
    #[error("pptx archive contains no readable slides")]
    NoSlidesFound,
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SlideAspect {
    Ratio16x9,
    Ratio4x3,
    Other,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckSnapshot {
    pub original_name: String,
    pub snapshot_path: PathBuf,
    pub sha256: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedSlide {
    pub page: u32,
    pub title: String,
    pub body_text: String,
    pub source_notes: String,
    pub has_chart: bool,
    pub has_staticized_animation: bool,
    pub missing_image: bool,
    #[serde(default)]
    pub image_data_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParsedDeckResult {
    pub snapshot: DeckSnapshot,
    pub page_count: u32,
    pub slides: Vec<ParsedSlide>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeckInventory {
    pub page_count: u32,
    pub aspect: SlideAspect,
    pub missing_note_pages: Vec<u32>,
    pub staticized_pages: Vec<u32>,
    pub image_only_pages: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SlideFallbackItem {
    pub page: u32,
    pub file_name: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FallbackPngReport {
    pub total_expected: u32,
    pub matched_pages: Vec<u32>,
    pub missing_pages: Vec<u32>,
    pub low_res_pages: Vec<u32>,
    pub aspect_mismatch_pages: Vec<u32>,
}

fn validate_pptx_raw(file_name: &str, bytes: &[u8]) -> Result<(), DeckError> {
    let ext = Path::new(file_name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext != "pptx" {
        return Err(DeckError::UnsupportedExtension(ext));
    }
    if bytes.len() as u64 > MAX_PPTX_BYTES {
        return Err(DeckError::TooLarge(bytes.len() as u64));
    }
    if bytes.len() < 4 || &bytes[0..4] != b"PK\x03\x04" {
        return Err(DeckError::InvalidArchiveHeader);
    }

    // Fast security scan against embedded VBA macros or external target URLs
    let lossy = String::from_utf8_lossy(bytes);
    if lossy.contains("vbaProject.bin") || lossy.contains("macroEnabled") {
        return Err(DeckError::MacroRejected);
    }
    if lossy.contains("TargetMode=\"External\"") && lossy.contains("http://") {
        return Err(DeckError::ExternalMediaRejected);
    }
    Ok(())
}

/// Validates a `.pptx` file (extension, ZIP magic header, size, no VBA macro,
/// no external link payloads), copies it into a clean project snapshot directory,
/// and verifies the copied SHA-256 (ZK-10).
pub fn snapshot_pptx(
    source_path: impl AsRef<Path>,
    snapshot_dir: impl AsRef<Path>,
) -> Result<DeckSnapshot, DeckError> {
    let src = source_path.as_ref();
    let file_name = src
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("source.pptx")
        .to_string();

    let meta = fs::metadata(src)?;
    if meta.len() > MAX_PPTX_BYTES {
        return Err(DeckError::TooLarge(meta.len()));
    }

    let bytes = fs::read(src)?;
    validate_pptx_raw(&file_name, &bytes)?;

    let src_sha = sha256_hex(&bytes);
    fs::create_dir_all(snapshot_dir.as_ref())?;
    let dst = snapshot_dir.as_ref().join("source.pptx");
    fs::write(&dst, &bytes)?;

    let copied_sha = sha256_hex(&fs::read(&dst)?);
    if copied_sha != src_sha {
        return Err(DeckError::SnapshotVerificationFailed);
    }

    Ok(DeckSnapshot {
        original_name: file_name,
        snapshot_path: dst,
        sha256: src_sha,
        bytes: bytes.len() as u64,
    })
}

/// Validates, snapshots, and parses a real `.pptx` archive from memory bytes,
/// extracting actual slide titles, body text, speaker notes, charts, and animations.
pub fn parse_pptx_bytes(
    file_name: &str,
    bytes: &[u8],
    snapshot_dir: impl AsRef<Path>,
) -> Result<ParsedDeckResult, DeckError> {
    validate_pptx_raw(file_name, bytes)?;

    let entries = read_zip_entries(bytes)?;

    // Collect slide XML entries: ppt/slides/slide{N}.xml
    let mut slide_entries: Vec<(u32, String)> = Vec::new();
    for name in entries.keys() {
        if let Some(num) = parse_slide_xml_index(name) {
            slide_entries.push((num, name.clone()));
        }
    }
    slide_entries.sort_by_key(|(num, _)| *num);

    if slide_entries.is_empty() {
        return Err(DeckError::NoSlidesFound);
    }

    let src_sha = sha256_hex(bytes);
    fs::create_dir_all(snapshot_dir.as_ref())?;
    let dst = snapshot_dir.as_ref().join("source.pptx");
    fs::write(&dst, bytes)?;

    let copied_sha = sha256_hex(&fs::read(&dst)?);
    if copied_sha != src_sha {
        return Err(DeckError::SnapshotVerificationFailed);
    }

    let mut slides = Vec::with_capacity(slide_entries.len());
    for (idx, (slide_num, slide_path)) in slide_entries.iter().enumerate() {
        let page = (idx + 1) as u32;
        let slide_xml = entries
            .get(slide_path)
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();

        let paragraphs = extract_drawingml_paragraphs(&slide_xml);
        let title = paragraphs
            .first()
            .cloned()
            .unwrap_or_else(|| format!("第 {page} 页"));
        let body_text = if paragraphs.len() > 1 {
            paragraphs[1..].join("\n")
        } else {
            paragraphs.first().cloned().unwrap_or_default()
        };

        let rels_path = format!("ppt/slides/_rels/slide{slide_num}.xml.rels");
        let rels_xml = entries
            .get(&rels_path)
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();

        let notes_path = find_notes_target_in_rels(&rels_xml)
            .unwrap_or_else(|| format!("ppt/notesSlides/notesSlide{slide_num}.xml"));
        let notes_xml = entries
            .get(&notes_path)
            .map(|b| String::from_utf8_lossy(b).into_owned())
            .unwrap_or_default();
        let note_paragraphs = extract_notes_body_paragraphs(&notes_xml);
        let source_notes = note_paragraphs.join("\n");

        let has_chart = rels_xml.contains("charts/") || slide_xml.contains("<c:chart");
        let has_staticized_animation = slide_xml.contains("<p:timing");

        slides.push(ParsedSlide {
            page,
            title,
            body_text,
            source_notes,
            has_chart,
            has_staticized_animation,
            missing_image: false,
            image_data_url: None,
        });
    }

    let page_count = slides.len() as u32;
    Ok(ParsedDeckResult {
        snapshot: DeckSnapshot {
            original_name: file_name.to_string(),
            snapshot_path: dst,
            sha256: src_sha,
            bytes: bytes.len() as u64,
        },
        page_count,
        slides,
    })
}

fn read_u16_le(buf: &[u8], off: usize) -> Option<u16> {
    let slice: [u8; 2] = buf.get(off..off + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(slice))
}

fn read_u32_le(buf: &[u8], off: usize) -> Option<u32> {
    let slice: [u8; 4] = buf.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(slice))
}

/// Minimal pure-Rust ZIP central-directory reader supporting Stored (0) and Deflate (8).
fn read_zip_entries(data: &[u8]) -> Result<HashMap<String, Vec<u8>>, DeckError> {
    if data.len() < 22 {
        return Err(DeckError::InvalidArchiveHeader);
    }
    let search_start = data.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    for pos in (search_start..=data.len() - 22).rev() {
        if &data[pos..pos + 4] == b"PK\x05\x06" {
            eocd_pos = Some(pos);
            break;
        }
    }
    let eocd = eocd_pos.ok_or(DeckError::InvalidArchiveHeader)?;
    let total_entries =
        read_u16_le(data, eocd + 10).ok_or(DeckError::InvalidArchiveHeader)? as usize;
    let cd_offset = read_u32_le(data, eocd + 16).ok_or(DeckError::InvalidArchiveHeader)? as usize;

    let mut entries = HashMap::new();
    let mut cursor = cd_offset;
    for _ in 0..total_entries {
        if cursor + 46 > data.len() || &data[cursor..cursor + 4] != b"PK\x01\x02" {
            break;
        }
        let method = read_u16_le(data, cursor + 10).unwrap_or(0);
        let comp_size = read_u32_le(data, cursor + 20).unwrap_or(0) as usize;
        let name_len = read_u16_le(data, cursor + 28).unwrap_or(0) as usize;
        let extra_len = read_u16_le(data, cursor + 30).unwrap_or(0) as usize;
        let comment_len = read_u16_le(data, cursor + 32).unwrap_or(0) as usize;
        let local_header_off = read_u32_le(data, cursor + 42).unwrap_or(0) as usize;

        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        if name_end > data.len() {
            break;
        }
        let name = String::from_utf8_lossy(&data[name_start..name_end]).replace('\\', "/");
        cursor = name_end + extra_len + comment_len;

        // Only decompress XML/rels files we actually need for slide & notes parsing
        let is_relevant = name.starts_with("ppt/slides/") || name.starts_with("ppt/notesSlides/");
        if !is_relevant || local_header_off + 30 > data.len() {
            continue;
        }
        if &data[local_header_off..local_header_off + 4] != b"PK\x03\x04" {
            continue;
        }
        let lh_name_len = read_u16_le(data, local_header_off + 26).unwrap_or(0) as usize;
        let lh_extra_len = read_u16_le(data, local_header_off + 28).unwrap_or(0) as usize;
        let data_start = local_header_off + 30 + lh_name_len + lh_extra_len;
        let data_end = data_start.saturating_add(comp_size);
        if data_end > data.len() {
            continue;
        }
        let compressed = &data[data_start..data_end];
        let payload = match method {
            0 => compressed.to_vec(),
            8 => {
                let mut decoder = DeflateDecoder::new(compressed);
                let mut out = Vec::new();
                if decoder.read_to_end(&mut out).is_ok() {
                    out
                } else {
                    continue;
                }
            }
            _ => continue,
        };
        entries.insert(name, payload);
    }

    Ok(entries)
}

fn parse_slide_xml_index(entry_name: &str) -> Option<u32> {
    let rest = entry_name.strip_prefix("ppt/slides/slide")?;
    let digits = rest.strip_suffix(".xml")?;
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    digits.parse::<u32>().ok()
}

fn find_notes_target_in_rels(rels_xml: &str) -> Option<String> {
    for part in rels_xml.split("Target=\"") {
        if let Some(end) = part.find('"') {
            let target = &part[..end];
            if target.contains("notesSlide") && target.ends_with(".xml") {
                let cleaned = target.trim_start_matches("../").trim_start_matches('/');
                if cleaned.starts_with("ppt/") {
                    return Some(cleaned.to_string());
                }
                return Some(format!("ppt/{cleaned}"));
            }
        }
    }
    None
}

/// Extracts paragraphs strictly from the speaker-notes body placeholder (`type="body"`),
/// ignoring hidden PowerPoint header/date/footer/slide-number placeholders (e.g. template date `1.7.2013`).
fn extract_notes_body_paragraphs(notes_xml: &str) -> Vec<String> {
    if notes_xml.is_empty() {
        return Vec::new();
    }
    let mut body_chunks = Vec::new();
    let mut rest = notes_xml;
    while let Some(sp_start) = rest.find("<p:sp") {
        let after = &rest[sp_start..];
        let Some(sp_end) = after.find("</p:sp>") else {
            break;
        };
        let shape = &after[..sp_end + 7];
        if shape.contains("type=\"body\"") {
            body_chunks.push(shape);
        }
        rest = &after[sp_end + 7..];
    }

    let raw_paragraphs = if !body_chunks.is_empty() {
        body_chunks
            .into_iter()
            .flat_map(extract_drawingml_paragraphs)
            .collect::<Vec<_>>()
    } else {
        extract_drawingml_paragraphs(notes_xml)
    };

    raw_paragraphs
        .into_iter()
        .map(|p| p.replace("<#>", "").trim().to_string())
        .filter(|p| !p.is_empty() && !p.chars().all(|c| c.is_ascii_digit()))
        .collect()
}

/// Extracts non-empty text paragraphs from DrawingML XML (`<a:p>` -> `<a:t>`).
fn extract_drawingml_paragraphs(xml: &str) -> Vec<String> {
    let mut paragraphs = Vec::new();
    let mut rest = xml;
    while let Some(p_start) = rest.find("<a:p") {
        let after_tag = &rest[p_start + 4..];
        let Some(open_end) = after_tag.find('>') else {
            break;
        };
        if after_tag[..open_end].ends_with('/') {
            rest = &after_tag[open_end + 1..];
            continue;
        }
        let inner_start = &after_tag[open_end + 1..];
        let Some(p_end) = inner_start.find("</a:p>") else {
            break;
        };
        let p_body = &inner_start[..p_end];
        let mut text = String::new();
        let mut t_rest = p_body;
        while let Some(t_start) = t_rest.find("<a:t") {
            let after_t = &t_rest[t_start + 4..];
            let Some(t_open_end) = after_t.find('>') else {
                break;
            };
            if after_t[..t_open_end].ends_with('/') {
                t_rest = &after_t[t_open_end + 1..];
                continue;
            }
            let t_inner = &after_t[t_open_end + 1..];
            let Some(t_end) = t_inner.find("</a:t>") else {
                break;
            };
            text.push_str(&decode_xml_entities(&t_inner[..t_end]));
            t_rest = &t_inner[t_end + 6..];
        }
        let trimmed = text.trim();
        if !trimmed.is_empty() {
            paragraphs.push(trimmed.to_string());
        }
        rest = &inner_start[p_end + 6..];
    }
    paragraphs
}

fn decode_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '&' {
            if let Some(semi) = input[i..].find(';') {
                let entity = &input[i + 1..i + semi];
                let decoded = match entity {
                    "amp" => Some('&'),
                    "lt" => Some('<'),
                    "gt" => Some('>'),
                    "quot" => Some('"'),
                    "apos" => Some('\''),
                    _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                        u32::from_str_radix(&entity[2..], 16)
                            .ok()
                            .and_then(char::from_u32)
                    }
                    _ if entity.starts_with('#') => {
                        entity[1..].parse::<u32>().ok().and_then(char::from_u32)
                    }
                    _ => None,
                };
                if let Some(ch) = decoded {
                    out.push(ch);
                    while let Some(&(idx, _)) = chars.peek() {
                        if idx <= i + semi {
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    continue;
                }
            }
        }
        out.push(c);
    }
    out
}

/// Validates user-supplied PNG page images when PowerPoint COM is unavailable (ZK-10).
pub fn inspect_png_fallback(
    expected_pages: u32,
    expected_aspect: SlideAspect,
    items: &[SlideFallbackItem],
) -> FallbackPngReport {
    let mut matched = Vec::new();
    let mut low_res = Vec::new();
    let mut mismatch = Vec::new();

    for item in items {
        if item.page >= 1 && item.page <= expected_pages {
            matched.push(item.page);
        }
        if item.width < 1280 || item.height < 720 {
            low_res.push(item.page);
        }
        let ratio = if item.height > 0 {
            item.width as f64 / item.height as f64
        } else {
            0.0
        };
        let target = match expected_aspect {
            SlideAspect::Ratio16x9 => 16.0 / 9.0,
            SlideAspect::Ratio4x3 => 4.0 / 3.0,
            SlideAspect::Other => ratio,
        };
        if (ratio - target).abs() > 0.08 {
            mismatch.push(item.page);
        }
    }

    matched.sort_unstable();
    matched.dedup();
    let missing = (1..=expected_pages)
        .filter(|p| !matched.contains(p))
        .collect();

    FallbackPngReport {
        total_expected: expected_pages,
        matched_pages: matched,
        missing_pages: missing,
        low_res_pages: low_res,
        aspect_mismatch_pages: mismatch,
    }
}
