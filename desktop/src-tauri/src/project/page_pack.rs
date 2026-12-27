//! Offline, current-Windows-user page-image bundle. No paths or names accepted
//! from a package. The sealed manifest is issued only at original COM import.
use super::images::{self, asset_name, read_image, safe_subdir, DECK_LIMIT, PAGE_LIMIT};
use super::{bounded_read, checked_deck, child, deck_dir, sha256_hex, ParsedDeckResult, MIB};
use crate::{decode_base64_std, encode_base64_std};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use studio_engine::deck::decoded_png_size;
use studio_media::protected_cache;
const DOMAIN: &[u8] = b"Studio/OfficePages/WindowsUser/v1";
const MAX_RECEIPT: u64 = MIB;
const MAX_FILE: usize = (DECK_LIMIT + MAX_RECEIPT + 8192) as usize;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    v: u8,
    source: String,
    rows: Vec<Row>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Row {
    page: u32,
    slide_id: u32,
    size: [u32; 2],
    bytes: usize,
    sha: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    source_slug: String,
    source_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Incoming {
    source_slug: String,
    source_sha256: String,
    pack: String,
}
#[derive(Serialize)]
pub struct Accepted {
    pub page: u32,
    pub slide_id: u32,
    pub sha: String,
    pub image: String,
}

pub(super) fn issue(dir: &Path, deck: &ParsedDeckResult, idx: &BTreeMap<u32, (u32, String)>) {
    if idx.len() != deck.slides.len() || idx.is_empty() {
        return;
    }
    let Some(img) = child(dir, "slides") else {
        return;
    };
    let mut rows = Vec::new();
    let mut budget = DECK_LIMIT;
    for s in &deck.slides {
        let Some((id, sha)) = idx.get(&s.page) else {
            return;
        };
        let Some(bytes) = read_image(&img, s.page, None, budget) else {
            return;
        };
        if *id != s.slide_id || sha256_hex(&bytes) != *sha {
            return;
        }
        let Ok(size) = decoded_png_size(&bytes) else {
            return;
        };
        budget -= bytes.len() as u64;
        rows.push(Row {
            page: s.page,
            slide_id: *id,
            size,
            bytes: bytes.len(),
            sha: sha.clone(),
        });
    }
    let Ok(raw) = serde_json::to_vec(&Manifest {
        v: 1,
        source: deck.snapshot.sha256.clone(),
        rows,
    }) else {
        return;
    };
    if let Some(seal) = protected_cache::seal(DOMAIN, &raw) {
        let _ = super::atomic_write(&dir.join("office-pages.proof"), &seal);
    }
}

fn certificate(seal: &[u8], deck: &ParsedDeckResult) -> Result<Manifest, String> {
    if seal.len() > MAX_RECEIPT as usize {
        return Err("页图来源凭证超限".into());
    }
    let raw = protected_cache::open(DOMAIN, seal).ok_or("来源凭证无效或不是本机当前用户签发")?;
    let m: Manifest = serde_json::from_slice(&raw).map_err(|_| "页图包来源格式无效")?;
    if m.v != 1
        || m.source != deck.snapshot.sha256
        || m.rows.is_empty()
        || m.rows.len() != deck.slides.len()
        || m.rows.len() > 500
    {
        return Err("页图包与课件不相符".into());
    }
    let mut ids = BTreeSet::new();
    let mut sum = 0u64;
    for (i, (r, s)) in m.rows.iter().zip(&deck.slides).enumerate() {
        if r.page != s.page
            || s.page as usize != i + 1
            || r.slide_id != s.slide_id
            || !ids.insert(r.slide_id)
            || r.bytes == 0
            || r.bytes as u64 > PAGE_LIMIT
            || !images::valid_hash(&r.sha)
        {
            return Err("页序或页图绑定无效".into());
        }
        sum += r.bytes as u64;
    }
    if sum > DECK_LIMIT {
        return Err("整课页图超限".into());
    }
    Ok(m)
}
pub fn export(root: &Path, q: Query) -> Result<String, String> {
    let dir = deck_dir(root, &q.source_slug).ok_or("项目路径不可用")?;
    let deck = checked_deck(&dir, &q.source_sha256).ok_or("课件原件校验失败")?;
    let seal = bounded_read(&dir, "office-pages.proof", MAX_RECEIPT)
        .ok_or("没有完整 Office 来源凭证，不能导出受信页图包")?;
    let m = certificate(&seal, &deck)?;
    let img = child(&dir, "slides").ok_or("页图缺失")?;
    let mut out = b"STPG1".to_vec();
    out.extend_from_slice(&(seal.len() as u32).to_le_bytes());
    out.extend_from_slice(&seal);
    for r in m.rows {
        let b = read_image(&img, r.page, None, PAGE_LIMIT).ok_or("原页图缺失")?;
        if sha256_hex(&b) != r.sha || b.len() != r.bytes {
            return Err("原页图已变化，不能导出".into());
        }
        out.extend_from_slice(&b);
    }
    Ok(encode_base64_std(&out))
}
pub fn import(root: &Path, q: Incoming) -> Result<Vec<Accepted>, String> {
    if q.pack.len() > MAX_FILE.div_ceil(3) * 4 {
        return Err("页图包过大".into());
    }
    let raw = decode_base64_std(&q.pack)?;
    if raw.len() < 9 || raw.len() > MAX_FILE || &raw[..5] != b"STPG1" {
        return Err("不是有效的 Studio 原生页图包".into());
    }
    let end = 9usize
        .checked_add(u32::from_le_bytes(raw[5..9].try_into().unwrap()) as usize)
        .ok_or("凭证大小无效")?;
    let dir = deck_dir(root, &q.source_slug).ok_or("项目路径不可用")?;
    let deck = checked_deck(&dir, &q.source_sha256).ok_or("课件原件校验失败")?;
    let m = certificate(raw.get(9..end).ok_or("缺少完整的页图凭证")?, &deck)?;
    let mut cur = end;
    let mut chosen = Vec::new();
    for r in m.rows {
        let end = cur.checked_add(r.bytes).ok_or("页图数据超限")?;
        let b = raw.get(cur..end).ok_or("页图包不完整")?;
        cur = end;
        if decoded_png_size(b).ok() != Some(r.size) || sha256_hex(b) != r.sha {
            return Err("页图尺寸或摘要不符".into());
        }
        chosen.push((r, b));
    }
    if cur != raw.len() {
        return Err("页图包包含未声明数据".into());
    }
    // Never modify originals, existing workspace selections or historic delivery.
    let img = safe_subdir(&dir, "slides")?;
    let mut out = Vec::new();
    for (r, b) in chosen {
        let name = asset_name(r.page, &r.sha);
        super::atomic_write(&img.join(&name), b).map_err(|_| "页图暂存失败")?;
        out.push(Accepted {
            page: r.page,
            slide_id: r.slide_id,
            sha: r.sha,
            image: format!("data:image/png;base64,{}", encode_base64_std(b)),
        });
    }
    Ok(out)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn current_user_proof_rejects_reorder_duplicate_version_and_unexpected_names() {
        let base = serde_json::json!({"snapshot":{"original_name":"fixture.pptx","snapshot_path":"fixture.pptx","sha256":"a".repeat(64),"bytes":16},"page_count":2,"slide_size":[4,3],"slides":[
        {"page":1,"slide_id":822,"title":"","body_text":"","source_notes":"","has_chart":false,"has_staticized_animation":false,"missing_image":true},
        {"page":2,"slide_id":263,"title":"","body_text":"","source_notes":"","has_chart":false,"has_staticized_animation":false,"missing_image":true}]});
        let deck: ParsedDeckResult = serde_json::from_value(base).unwrap();
        let good = serde_json::json!({"v":1,"source":"a".repeat(64),"rows":[{"page":1,"slide_id":822,"size":[4,3],"bytes":12,"sha":"b".repeat(64)},{"page":2,"slide_id":263,"size":[4,3],"bytes":12,"sha":"c".repeat(64)}]});
        let run = |v: &serde_json::Value| {
            let proof = protected_cache::seal(DOMAIN, &serde_json::to_vec(v).unwrap()).unwrap();
            certificate(&proof, &deck).is_ok()
        };
        assert!(run(&good));
        assert!(certificate(&serde_json::to_vec(&good).unwrap(), &deck).is_err());
        for (which, value) in [
            ("slide_id", serde_json::json!(822)),
            ("page", serde_json::json!(1)),
            ("file", serde_json::json!("../unexpected.png")),
        ] {
            let mut bad = good.clone();
            bad["rows"][1][which] = value;
            assert!(!run(&bad));
        }
        let mut swapped = good.clone();
        swapped["rows"].as_array_mut().unwrap().swap(0, 1);
        assert!(!run(&swapped));
        let mut future = good.clone();
        future["v"] = serde_json::json!(9);
        assert!(!run(&future));
    }
}
