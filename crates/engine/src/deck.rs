use crate::registry::sha256_hex;
use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use thiserror::Error;

mod ooxml;

const MAX_PPTX_BYTES: u64 = 200 * 1024 * 1024; // 200 MB safety ceiling
const MAX_XML_BYTES: usize = 64 * 1024 * 1024;
const MAX_TOTAL_XML_BYTES: usize = 256 * 1024 * 1024;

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
    #[error("课件 XML 不完整或格式错误")]
    InvalidXml,
    #[error("课件页序或页面关系缺失、重复或无效，无法确定原始顺序")]
    InvalidRelationship,
    #[error("页面图必须是完整、可解码的静态 PNG（不超过 8 MiB、8192 边长及 1600 万像素）")]
    InvalidPng,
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
    /// Stable PowerPoint SlideID, not the part suffix or the visible position.
    #[serde(default)]
    pub slide_id: u32,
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
    /// Original slide dimensions in EMU, when declared in the presentation.
    #[serde(default)]
    pub slide_size: Option<[u32; 2]>,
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

    let (slides, slide_size) = ooxml::parse(&entries)?;
    let src_sha = sha256_hex(bytes);
    fs::create_dir_all(snapshot_dir.as_ref())?;
    let dst = snapshot_dir.as_ref().join("source.pptx");
    fs::write(&dst, bytes)?;

    let copied_sha = sha256_hex(&fs::read(&dst)?);
    if copied_sha != src_sha {
        return Err(DeckError::SnapshotVerificationFailed);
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
        slide_size,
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
    let mut xml_budget = MAX_TOTAL_XML_BYTES;
    let invalid = || DeckError::InvalidArchiveHeader;
    for _ in 0..total_entries {
        if cursor + 46 > eocd || &data[cursor..cursor + 4] != b"PK\x01\x02" {
            return Err(invalid());
        }
        let flags = read_u16_le(data, cursor + 8).ok_or_else(invalid)?;
        let method = read_u16_le(data, cursor + 10).ok_or_else(invalid)?;
        let crc = read_u32_le(data, cursor + 16).ok_or_else(invalid)?;
        let comp_size = read_u32_le(data, cursor + 20).ok_or_else(invalid)? as usize;
        let raw_size = read_u32_le(data, cursor + 24).ok_or_else(invalid)? as usize;
        let name_len = read_u16_le(data, cursor + 28).ok_or_else(invalid)? as usize;
        let extra_len = read_u16_le(data, cursor + 30).ok_or_else(invalid)? as usize;
        let comment_len = read_u16_le(data, cursor + 32).ok_or_else(invalid)? as usize;
        let local = read_u32_le(data, cursor + 42).ok_or_else(invalid)? as usize;

        let name_start = cursor + 46;
        let name_end = name_start + name_len;
        cursor = name_end + extra_len + comment_len;
        if cursor > eocd || flags & 1 != 0 {
            return Err(invalid());
        }
        let name = std::str::from_utf8(&data[name_start..name_end]).map_err(|_| invalid())?;
        if name.contains('\\')
            || name.starts_with('/')
            || name.split('/').any(|s| matches!(s, ".." | "."))
        {
            return Err(invalid());
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with("/vbaproject.bin") {
            return Err(DeckError::MacroRejected);
        }
        // All relationships (also those of layouts and masters) must be checked
        // before Office is allowed to open the private copy. Never inflate media.
        if !lower.ends_with(".rels")
            && lower != "[content_types].xml"
            && !(name.starts_with("ppt/") && lower.ends_with(".xml"))
        {
            continue;
        }
        if raw_size > MAX_XML_BYTES
            || raw_size > xml_budget
            || entries.contains_key(name)
            || local + 30 > cd_offset
            || &data[local..local + 4] != b"PK\x03\x04"
            || read_u16_le(data, local + 6) != Some(flags)
            || read_u16_le(data, local + 8) != Some(method)
        {
            return Err(invalid());
        }
        let lh_name_len = read_u16_le(data, local + 26).ok_or_else(invalid)? as usize;
        let lh_extra_len = read_u16_le(data, local + 28).ok_or_else(invalid)? as usize;
        let start = local + 30 + lh_name_len + lh_extra_len;
        let end = start.saturating_add(comp_size);
        if end > cd_offset
            || data.get(local + 30..local + 30 + lh_name_len) != Some(name.as_bytes())
        {
            return Err(invalid());
        }
        let compressed = &data[start..end];
        let payload = match method {
            0 if comp_size == raw_size => compressed.to_vec(),
            8 => {
                let mut out = Vec::new();
                DeflateDecoder::new(compressed)
                    .take(raw_size as u64 + 1)
                    .read_to_end(&mut out)
                    .map_err(|_| invalid())?;
                out
            }
            _ => return Err(invalid()),
        };
        if payload.len() != raw_size || crc32fast::hash(&payload) != crc {
            return Err(invalid());
        }
        xml_budget -= raw_size;
        entries.insert(name.to_owned(), payload);
    }
    if cursor != eocd {
        return Err(invalid());
    }
    Ok(entries)
}

/// Decode the complete first frame and require a valid end chunk. A filename,
/// MIME type or PNG signature alone is not evidence of a usable slide.
pub fn decoded_png_size(bytes: &[u8]) -> Result<[u32; 2], DeckError> {
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(DeckError::InvalidPng);
    }
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_ignore_text_chunk(true);
    decoder.ignore_checksums(false);
    let mut reader = decoder.read_info().map_err(|_| DeckError::InvalidPng)?;
    let info = reader.info();
    let (width, height) = (info.width, info.height);
    if width == 0
        || height == 0
        || width > 8192
        || height > 8192
        || width * height > 16_000_000
        || info.animation_control.is_some()
    {
        return Err(DeckError::InvalidPng);
    }
    let size = reader
        .output_buffer_size()
        .filter(|size| *size <= 64 * 1024 * 1024)
        .ok_or(DeckError::InvalidPng)?;
    reader
        .next_frame(&mut vec![0; size])
        .map_err(|_| DeckError::InvalidPng)?;
    reader.finish().map_err(|_| DeckError::InvalidPng)?;
    Ok([width, height])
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
