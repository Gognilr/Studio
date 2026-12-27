//! Whole-tree inventory; identity comes from the executable, not from a candidate.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};
const MANIFESTS: [(&str, &[u8]); 2] = [
    (
        "windows-cpu.json",
        include_bytes!("../../../resources/runtime-manifest/windows-cpu.json"),
    ),
    (
        "skills.json",
        include_bytes!("../../../resources/runtime-manifest/skills.json"),
    ),
];
const ENGINE: &str = "engines/TrainingVoiceOffline";
#[derive(Deserialize)]
struct Manifest {
    root: String,
    files: Vec<Row>,
}
#[derive(Deserialize)]
struct Row {
    file: String,
    bytes: u64,
    sha256: String,
}

fn records() -> Result<&'static BTreeMap<String, Row>, String> {
    static CACHE: OnceLock<Result<BTreeMap<String, Row>, String>> = OnceLock::new();
    CACHE
        .get_or_init(|| {
            let mut entries = BTreeMap::new();
            let mut aliases = BTreeSet::new();
            for (_, raw) in MANIFESTS {
                let m: Manifest = serde_json::from_slice(raw).map_err(|_| "内置清单损坏")?;
                if m.root != ENGINE {
                    return Err("内置清单根错误".into());
                }
                for row in m.files {
                    if !aliases.insert(row.file.to_lowercase()) {
                        return Err(format!("清单有重复路径：{}", row.file));
                    }
                    entries.insert(row.file.clone(), row);
                }
            }
            Ok(entries)
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn clean(path: &Path) -> Result<fs::Metadata, String> {
    let m = fs::symlink_metadata(path).map_err(|_| {
        format!(
            "缺文件或无法读取：{}",
            path.file_name().unwrap_or_default().to_string_lossy()
        )
    })?;
    #[cfg(windows)]
    let linked = {
        use std::os::windows::fs::MetadataExt;
        (m.file_attributes() & 0x400) != 0
    };
    #[cfg(not(windows))]
    let linked = m.file_type().is_symlink();
    if linked {
        return Err(format!(
            "拒绝重定向：{}",
            path.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    Ok(m)
}

fn verified_file(path: &Path, row: &Row, rel: &str) -> Result<fs::File, String> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1);
    }
    let mut file = options.open(path).map_err(|_| format!("无法读取：{rel}"))?;
    let mut digest = Sha256::new();
    std::io::copy(&mut file, &mut digest).map_err(|_| format!("无法核对：{rel}"))?;
    if hex::encode(digest.finalize()) != row.sha256 {
        return Err(format!("组件摘要不符：{rel}"));
    }
    Ok(file)
}

pub(crate) fn version_key() -> &'static str {
    static DIGEST: OnceLock<String> = OnceLock::new();
    DIGEST.get_or_init(|| {
        let mut h = Sha256::new();
        for (_, raw) in MANIFESTS {
            h.update((raw.len() as u64).to_le_bytes());
            h.update(raw);
        }
        hex::encode(h.finalize())
    })
}

pub(crate) fn verify(root: &Path) -> Result<(), String> {
    #[cfg(windows)]
    type Leases = (PathBuf, BTreeMap<String, same_file::Handle>);
    #[cfg(windows)]
    static VERIFIED: std::sync::Mutex<Option<Leases>> = std::sync::Mutex::new(None);
    #[cfg(windows)]
    let mut cached = VERIFIED
        .lock()
        .map_err(|_| "Runtime verification lock unavailable")?;
    #[cfg(windows)]
    let previous = cached.as_ref().filter(|(p, _)| p == root).map(|(_, v)| v);
    #[cfg(windows)]
    let mut fresh = BTreeMap::new();
    let base = root.parent().and_then(Path::parent).ok_or("缺安装根")?;
    // Validate the candidate's copy as well as the trusted compiled identities.
    let manifests = base.join("resources/runtime-manifest");
    for p in manifests.ancestors() {
        clean(p)?;
    }
    for (name, raw) in MANIFESTS {
        let path = manifests.join(name);
        clean(&path)?;
        if fs::read(path).map_err(|_| format!("缺清单：{name}"))? != raw {
            return Err(format!("版本清单不符：{name}"));
        }
    }
    for p in root.ancestors() {
        clean(p)?;
    }
    let rows = records()?;
    let mut seen = BTreeSet::new();
    let mut dirs = vec![PathBuf::from(root)];
    while let Some(dir) = dirs.pop() {
        for item in fs::read_dir(&dir).map_err(|_| "无法枚举离线组件")? {
            let path = item.map_err(|_| "离线组件目录不可读")?.path();
            let rel = path
                .strip_prefix(root)
                .map_err(|_| "文件超出受信根")?
                .to_str()
                .ok_or("无效路径")?
                .replace('\\', "/");
            let m = clean(&path)?;
            if m.is_dir() {
                dirs.push(path);
                continue;
            }
            let row = rows
                .get(&rel)
                .ok_or_else(|| format!("发现未列组件：{rel}"))?;
            if !m.is_file() || m.len() != row.bytes {
                return Err(format!("文件类型/大小不符：{rel}"));
            }
            #[cfg(windows)]
            if let Some(map) = previous {
                if same_file::Handle::from_path(&path).ok().as_ref() != map.get(&rel) {
                    return Err(format!("Installed file identity changed: {rel}"));
                }
                seen.insert(rel);
                continue;
            }
            let file = verified_file(&path, row, &rel)?;
            #[cfg(not(windows))]
            drop(file);
            #[cfg(windows)]
            fresh.insert(
                rel.clone(),
                same_file::Handle::from_file(file).map_err(|_| format!("Cannot lease {rel}"))?,
            );
            seen.insert(rel);
        }
    }
    if let Some(name) = rows.keys().find(|n| !seen.contains(*n)) {
        return Err(format!("缺组件：{name}"));
    }
    #[cfg(windows)]
    if previous.is_none() {
        *cached = Some((root.to_path_buf(), fresh));
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn verified_model_remains_readonly_for_active_windows_job() {
        let d = tempfile::tempdir().unwrap();
        let p = d.path().join("fiction.bin");
        fs::write(&p, b"fixture A").unwrap();
        let row = Row {
            file: "fiction.bin".into(),
            bytes: 9,
            sha256: hex::encode(Sha256::digest(b"fixture A")),
        };
        let held = verified_file(&p, &row, "fiction.bin").unwrap();
        assert_eq!(
            fs::write(&p, b"fixture B").unwrap_err().raw_os_error(),
            Some(32)
        );
        assert_eq!(fs::read(&p).unwrap(), b"fixture A");
        drop(held);
        fs::write(&p, b"fixture B").unwrap();
        assert!(verified_file(&p, &row, "fiction.bin").is_err());
    }
}
