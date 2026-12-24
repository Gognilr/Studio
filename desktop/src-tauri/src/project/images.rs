//! Page-image bytes are immutable staging assets. A project selects them only
//! via its versioned, saved workspace, never by mutating an old render in place.
use super::{
    atomic_write, bounded_read, checked_deck, child, deck_dir, sha256_hex, valid_id, DraftCourse,
    ParsedDeckResult, Workspace, MIB,
};
use crate::{decode_base64_std, encode_base64_std};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use studio_engine::deck::decoded_png_size;

const PAGE_LIMIT: u64 = 8 * MIB;
const DECK_LIMIT: u64 = 64 * MIB;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageInput {
    source_slug: String,
    source_sha256: String,
    page: u32,
    slide_id: u32,
    bytes_base64: String,
}

#[derive(Debug, Serialize)]
pub struct ImageReceipt {
    pub page: u32,
    pub slide_id: u32,
    pub source_sha256: String,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
    pub aspect_mismatch: bool,
}

pub fn valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
}

fn safe_subdir(parent: &Path, name: &str) -> Result<PathBuf, String> {
    match fs::create_dir(parent.join(name)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.to_string()),
    }
    child(parent, name).ok_or_else(|| "不是有效的课件子目录".into())
}

/// A second import (even of the same PPTX) must never overwrite the previous
/// source, rendered previews or manual images.
pub fn allocate_deck(root: &Path, slug: &str) -> Result<PathBuf, String> {
    if !valid_id(slug) {
        return Err("课件标识无效".into());
    }
    let decks = safe_subdir(&root.canonicalize().map_err(|e| e.to_string())?, "decks")?;
    fs::create_dir(decks.join(slug)).map_err(|e| format!("未能创建独立课件目录：{e}"))?;
    deck_dir(root, slug).ok_or("课件快照目录无效")?;
    // Preserve the ordinary (non-verbatim) spelling for Windows PowerShell.
    Ok(root.join("decks").join(slug))
}

fn asset_name(page: u32, hash: &str) -> String {
    format!("manual_{page:03}_{hash}.png")
}

fn read_image(dir: &Path, page: u32, hash: Option<&String>, budget: u64) -> Option<Vec<u8>> {
    let name = match hash {
        Some(hash) if valid_hash(hash) => asset_name(page, hash),
        Some(_) => return None,
        None => format!("slide_{page:03}.png"),
    };
    let bytes = bounded_read(dir, &name, budget.min(PAGE_LIMIT))?;
    if hash.is_some_and(|hash| sha256_hex(&bytes) != *hash) || decoded_png_size(&bytes).is_err() {
        return None;
    }
    Some(bytes)
}

pub fn attach(dir: &Path, deck: &mut ParsedDeckResult, selected: &BTreeMap<u32, String>) {
    let images = dir
        .canonicalize()
        .ok()
        .and_then(|dir| child(&dir, "slides"));
    let mut budget = DECK_LIMIT;
    // A large render cache must never push a saved manual choice over budget.
    for manual in [true, false] {
        for slide in &mut deck.slides {
            let choice = selected.get(&slide.page);
            if choice.is_some() != manual {
                continue;
            }
            let bytes = images
                .as_deref()
                .and_then(|dir| read_image(dir, slide.page, choice, budget));
            slide.image_data_url = bytes.map(|bytes| {
                budget -= bytes.len() as u64;
                format!("data:image/png;base64,{}", encode_base64_std(&bytes))
            });
            slide.missing_image = slide.image_data_url.is_none();
        }
    }
}

pub fn stage(root: &Path, input: ImageInput) -> Result<ImageReceipt, String> {
    if input.bytes_base64.len() > (PAGE_LIMIT as usize).div_ceil(3) * 4 {
        return Err("每张页面 PNG 不能超过 8 MiB".into());
    }
    let bytes = decode_base64_std(&input.bytes_base64)?;
    if encode_base64_std(&bytes) != input.bytes_base64 {
        return Err("页面图编码不完整".into());
    }
    let [width, height] = decoded_png_size(&bytes).map_err(|e| e.to_string())?;
    let dir = deck_dir(root, &input.source_slug).ok_or("课件目录无效")?;
    let deck = checked_deck(&dir, &input.source_sha256).ok_or("课件快照校验未通过")?;
    if !deck
        .slides
        .iter()
        .any(|s| s.page == input.page && s.slide_id == input.slide_id)
    {
        return Err("请核对课件与页码后重试".into());
    }
    let aspect_mismatch = deck.slide_size.is_some_and(|[cx, cy]| {
        (width as f64 / height as f64 - cx as f64 / cy as f64).abs() > 0.08
    });
    let images = safe_subdir(&dir, "slides")?;
    let sha256 = sha256_hex(&bytes);
    let name = asset_name(input.page, &sha256);
    atomic_write(&images.join(&name), &bytes).map_err(|e| e.to_string())?;
    if bounded_read(&images, &name, PAGE_LIMIT).as_deref() != Some(&bytes[..]) {
        return Err("补图写入后未通过校验".into());
    }
    Ok(ImageReceipt {
        page: input.page,
        slide_id: input.slide_id,
        source_sha256: input.source_sha256,
        sha256,
        width,
        height,
        aspect_mismatch,
    })
}

/// No user-provided paths. Reject unverified references before issuing a
/// workspace receipt. On reopen a corrupt individual asset simply becomes missing.
pub fn verify_workspace(
    root: &Path,
    workspace: &Workspace,
    draft: &DraftCourse,
) -> Result<(), String> {
    if workspace.slide_images.is_empty() {
        return Ok(());
    }
    let dir = deck_dir(
        root,
        workspace.source_slug.as_deref().ok_or("补图缺少课件来源")?,
    )
    .ok_or("课件目录无效")?;
    let images = child(&dir, "slides").ok_or("图片目录无效")?;
    let index: ParsedDeckResult = serde_json::from_slice(
        &bounded_read(&dir, "source.index.json", super::MAX_DECK_INDEX).ok_or("课件索引缺失")?,
    )
    .map_err(|_| "课件索引损坏")?;
    if index.snapshot.sha256 != draft.source_sha256 || index.page_count != draft.page_count {
        return Err("补图所属课件与讲稿不符".into());
    }
    let mut budget = DECK_LIMIT;
    for (&page, hash) in &workspace.slide_images {
        let bytes = read_image(&images, page, Some(hash), budget)
            .ok_or_else(|| format!("第 {page} 页补图损坏、缺失或累计超过 64 MiB"))?;
        budget -= bytes.len() as u64;
    }
    Ok(())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct NativeImageIndex {
    source_sha256: String,
    pages: BTreeMap<u32, (u32, String)>,
}

/// Called exactly once following the normal import's Office identity check.
/// Never generate this index retrospectively from a reopened cache.
pub fn record_native_images(dir: &Path, deck: &ParsedDeckResult) -> Result<(), String> {
    let dir = dir.canonicalize().map_err(|e| e.to_string())?;
    if dir.join("native.images.json").exists() {
        return Err("原生页图索引已存在".into());
    }
    let mut pages = BTreeMap::new();
    let mut budget = DECK_LIMIT;
    if let Some(images) = child(&dir, "slides") {
        for slide in &deck.slides {
            if let Some(bytes) = read_image(&images, slide.page, None, budget) {
                budget -= bytes.len() as u64;
                pages.insert(slide.page, (slide.slide_id, sha256_hex(&bytes)));
            }
        }
    }
    let receipt = NativeImageIndex {
        source_sha256: deck.snapshot.sha256.clone(),
        pages,
    };
    atomic_write(
        &dir.join("native.images.json"),
        &serde_json::to_vec(&receipt).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())
}

pub(super) fn production_images(
    dir: &Path,
    deck: &ParsedDeckResult,
    manual: &BTreeMap<u32, String>,
    selected_pages: Option<&BTreeSet<u32>>,
) -> Result<BTreeMap<u32, Vec<u8>>, String> {
    let images = child(dir, "slides").ok_or("课件缺少图片目录，请重新导入或补图")?;
    let native: Option<NativeImageIndex> =
        bounded_read(dir, "native.images.json", super::MAX_DECK_INDEX)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    let mut budget = DECK_LIMIT;
    let mut result = BTreeMap::new();
    for slide in &deck.slides {
        if selected_pages.is_some_and(|pages| !pages.contains(&slide.page)) {
            continue;
        }
        // PowerPoint animation is deliberately not reproduced. A validated
        // native or user-selected static image is the supported source frame.
        let bytes = if let Some(hash) = manual.get(&slide.page) {
            read_image(&images, slide.page, Some(hash), budget)
        } else {
            let (id, hash) = native
                .as_ref()
                .filter(|n| n.source_sha256 == deck.snapshot.sha256)
                .and_then(|n| n.pages.get(&slide.page))
                .ok_or_else(|| {
                    format!(
                        "第 {} 页缺少导入时的原生页图校验回执，请重新导入或补图",
                        slide.page
                    )
                })?;
            if *id != slide.slide_id || !valid_hash(hash) {
                return Err(format!("第 {} 页原生图来源无效", slide.page));
            }
            read_image(&images, slide.page, None, budget).filter(|b| sha256_hex(b) == *hash)
        }
        .ok_or_else(|| format!("第 {} 页图缺失、损坏、校验不符或超过容量限制", slide.page))?;
        budget -= bytes.len() as u64;
        result.insert(slide.page, bytes);
    }
    Ok(result)
}
