//! Only derived, standalone clip copies with an authentic producer receipt. No raw path or
//! archive/file name ever crosses IPC. Loss of proof or a changed preview preserves the bytes.
use crate::native_render::{ProtectedClip, CLIP_SEAL_DOMAIN};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Read},
    path::Path,
    time::{Duration, SystemTime},
};

#[derive(Default, Serialize)]
pub struct CleanupResult {
    pub eligible: u64,
    pub bytes: u64,
    pub protected: u64,
    pub removed: u64,
    pub removed_bytes: u64,
    pub failed: u64,
    pub token: String,
}
fn ordinary(p: &Path, dir: bool) -> bool {
    let Ok(m) = fs::symlink_metadata(p) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if m.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    m.is_dir() == dir
        && (dir || m.is_file())
        && !m.is_symlink()
        && p.canonicalize().ok().as_deref() == Some(p)
}
fn digest(f: &mut fs::File) -> io::Result<String> {
    let mut h = Sha256::new();
    let mut b = [0; 65536];
    loop {
        let n = f.read(&mut b)?;
        if n == 0 {
            return Ok(hex::encode(h.finalize()));
        }
        h.update(&b[..n]);
    }
}
#[cfg(windows)]
fn identify(f: &fs::File, p: &Path) -> io::Result<String> {
    use std::ffi::{c_void, OsString};
    use std::os::windows::{ffi::OsStringExt, io::AsRawHandle};
    #[repr(C)]
    struct Info {
        attr: u32,
        times: [u32; 6],
        volume: u32,
        hi: u32,
        lo: u32,
        links: u32,
        idx_hi: u32,
        idx_lo: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(h: *mut c_void, i: *mut Info) -> i32;
        fn GetFinalPathNameByHandleW(h: *mut c_void, p: *mut u16, len: u32, flags: u32) -> u32;
    }
    let mut i: Info = unsafe { std::mem::zeroed() };
    let h = f.as_raw_handle();
    let mut path = vec![0; 32768];
    let n = unsafe { GetFinalPathNameByHandleW(h, path.as_mut_ptr(), path.len() as u32, 0) };
    if n == 0
        || n as usize >= path.len()
        || Path::new(&OsString::from_wide(&path[..n as usize])) != p
        || unsafe { GetFileInformationByHandle(h, &mut i) } == 0
        || i.links != 1
        || i.attr & 0x410 != 0
    {
        return Err(io::Error::other("CACHE_IDENTITY_CHANGED"));
    }
    Ok(format!("{}:{}:{}", i.volume, i.idx_hi, i.idx_lo))
}
#[cfg(unix)]
fn identify(f: &fs::File, p: &Path) -> io::Result<String> {
    use std::os::unix::fs::MetadataExt;
    let m = f.metadata()?;
    let path = fs::symlink_metadata(p)?;
    if !m.is_file() || m.nlink() != 1 || m.dev() != path.dev() || m.ino() != path.ino() {
        return Err(io::Error::other("CACHE_IDENTITY_CHANGED"));
    }
    Ok(format!("{}:{}", m.dev(), m.ino()))
}
fn open(path: &Path, delete: bool) -> io::Result<fs::File> {
    let mut opt = fs::OpenOptions::new();
    opt.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        opt.access_mode(if delete { 0x80010000 } else { 0x80000000 })
            .share_mode(1)
            .custom_flags(0x00200000);
    }
    #[cfg(not(windows))]
    let _ = delete;
    opt.open(path)
}
#[cfg(windows)]
fn remove(f: fs::File, _p: &Path) -> io::Result<()> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle};
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetFileInformationByHandle(
            h: *mut c_void,
            kind: i32,
            info: *const c_void,
            size: u32,
        ) -> i32;
    }
    // FILE_DISPOSITION_INFO.DeleteFile is a one-byte BOOLEAN; unlink the validated open handle, never a re-resolved name.
    let yes = 1u8;
    if unsafe { SetFileInformationByHandle(f.as_raw_handle(), 4, (&raw const yes).cast(), 1) } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
#[cfg(not(windows))]
fn remove(_f: fs::File, _p: &Path) -> io::Result<()> {
    Err(io::Error::other("CACHE_CLEANUP_WINDOWS_ONLY"))
}
pub fn managed_clips(
    root: &Path,
    days: u32,
    confirmed: Option<&str>,
) -> Result<CleanupResult, String> {
    if !(1..=3650).contains(&days) {
        return Err("RETENTION_UNSET".into());
    }
    if root.file_name().and_then(|v| v.to_str()) != Some("native-unit-cache")
        || !ordinary(root, true)
    {
        return Err("CACHE_ROOT_UNAVAILABLE".into());
    }
    let until = SystemTime::now()
        .checked_sub(Duration::from_secs(u64::from(days) * 86400))
        .ok_or("RETENTION_UNSET")?;
    let mut result = CleanupResult::default();
    let mut items = Vec::new();
    for entry in fs::read_dir(root)
        .map_err(|_| "CACHE_ROOT_UNAVAILABLE")?
        .take(10001)
    {
        let entry = entry.map_err(|_| "CACHE_ENUM_FAILED")?;
        let name = entry.file_name();
        if items.len() + result.protected as usize >= 10000 {
            return Err("CACHE_LIST_LIMIT".into());
        }
        let Some(name) = name.to_str() else {
            result.protected += 1;
            continue;
        };
        let p = entry.path();
        let item = (|| {
            let base = name.strip_suffix(".mkv")?;
            if !base.bytes().all(|v| v.is_ascii_alphanumeric() || v == b'-') || !ordinary(&p, false)
            {
                return None;
            }
            let receipt = root.join(format!("{base}.protected"));
            if !ordinary(&receipt, false) {
                return None;
            }
            let raw = crate::protected_cache::read_bounded(&receipt, 1024 * 1024)?;
            let value = crate::protected_cache::open(CLIP_SEAL_DOMAIN, &raw)?;
            let rec: ProtectedClip = serde_json::from_slice(&value).ok()?;
            if rec.filename != name
                || rec.key.len() != 64
                || !base.starts_with(&format!("{}-", rec.key))
                || rec.digest.len() != 64
            {
                return None;
            }
            let mut f = open(&p, false).ok()?;
            let m = f.metadata().ok()?;
            if m.modified().ok()? > until {
                return None;
            }
            let id = identify(&f, &p).ok()?;
            if digest(&mut f).ok()? != rec.digest {
                return None;
            }
            Some((p.clone(), id, m.len(), rec.digest))
        })();
        if let Some(item) = item {
            items.push(item)
        } else {
            result.protected += 1;
        }
    }
    items.sort();
    let mut h = Sha256::new();
    h.update(days.to_le_bytes());
    for (p, i, n, d) in &items {
        h.update(p.to_string_lossy().as_bytes());
        h.update([0]);
        h.update(i.as_bytes());
        h.update(n.to_le_bytes());
        h.update(d.as_bytes());
        result.eligible += 1;
        result.bytes += n;
    }
    result.token = hex::encode(h.finalize());
    if let Some(t) = confirmed {
        if t != result.token {
            return Err("CACHE_PREVIEW_CHANGED".into());
        }
        for (p, id, n, d) in items {
            let ok = (|| {
                let mut f = open(&p, true)?;
                if !ordinary(&p, false)
                    || identify(&f, &p)? != id
                    || f.metadata()?.modified()? > until
                    || digest(&mut f)? != d
                {
                    return Err(io::Error::other("CACHE_CHANGED"));
                }
                remove(f, &p)
            })();
            if ok.is_ok() {
                result.removed += 1;
                result.removed_bytes += n;
            } else {
                result.failed += 1;
            }
        }
    }
    Ok(result)
}

/// Scan only standalone regenerated speech *copies*. The trusted engine callback validates
/// the protected producer receipt against the exact locally revoked authorization and project.
/// Unknown, linked, partially written, or legacy cache directories never qualify.
pub fn managed_voice_pairs(
    root: &Path,
    days: u32,
    confirmed: Option<&str>,
    allow: impl Fn(&[u8], &str) -> Option<String>,
) -> Result<CleanupResult, String> {
    if !(1..=3650).contains(&days)
        || root.file_name().and_then(|s| s.to_str()) != Some("protected-course-voice")
        || !ordinary(root, true)
    {
        return Err("CACHE_ROOT_UNAVAILABLE".into());
    }
    let mut result = CleanupResult::default();
    let mut items = Vec::new();
    let until = SystemTime::now()
        .checked_sub(Duration::from_secs(u64::from(days) * 86400))
        .ok_or("RETENTION_UNSET")?;
    for (n, entry) in fs::read_dir(root)
        .map_err(|_| "CACHE_ROOT_UNAVAILABLE")?
        .enumerate()
    {
        if n >= 10000 {
            return Err("CACHE_LIST_LIMIT".into());
        }
        let dir = entry.map_err(|_| "CACHE_ENUM_FAILED")?.path();
        let pair = (|| {
            if !ordinary(&dir, true) {
                return None;
            }
            let names = fs::read_dir(&dir)
                .ok()?
                .take(3)
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            if names.len() != 2 {
                return None;
            }
            let rp = dir.join("voice.protected");
            let wp = dir.join("voice.wav");
            if !ordinary(&rp, false) || !ordinary(&wp, false) {
                return None;
            }
            let mut rf = open(&rp, false).ok()?;
            let mut wf = open(&wp, false).ok()?;
            let (rm, wm) = (rf.metadata().ok()?, wf.metadata().ok()?);
            if wm.modified().ok()? > until
                || rm.len() > 8 * 1024 * 1024
                || wm.len() > 32 * 1024 * 1024
            {
                return None;
            }
            let (ri, wi) = (identify(&rf, &rp).ok()?, identify(&wf, &wp).ok()?);
            let mut bytes = Vec::new();
            rf.read_to_end(&mut bytes).ok()?;
            let expected = allow(&bytes, dir.file_name()?.to_str()?)?;
            if digest(&mut wf).ok()? != expected {
                return None;
            }
            Some((
                wp,
                wi,
                expected,
                rp,
                ri,
                hex::encode(Sha256::digest(&bytes)),
                rm.len() + wm.len(),
            ))
        })();
        if let Some(p) = pair {
            items.push(p)
        } else {
            result.protected += 1;
        }
    }
    items.sort();
    let mut h = Sha256::new();
    h.update(b"revoked-voice/v1");
    h.update(days.to_le_bytes());
    for (p, wi, w, r, ri, rd, len) in &items {
        for st in [
            p.to_string_lossy().as_ref(),
            wi.as_str(),
            w.as_str(),
            r.to_string_lossy().as_ref(),
            ri.as_str(),
            rd.as_str(),
        ] {
            h.update(st.as_bytes());
            h.update([0]);
        }
        h.update(len.to_le_bytes());
        result.eligible += 1;
        result.bytes += len;
    }
    result.token = hex::encode(h.finalize());
    if let Some(t) = confirmed {
        if t != result.token {
            return Err("CACHE_PREVIEW_CHANGED".into());
        }
        for (p, i, d, r, j, e, n) in items {
            let ok = (|| {
                let mut wav = open(&p, true)?;
                let mut rec = open(&r, true)?;
                if !ordinary(&p, false)
                    || !ordinary(&r, false)
                    || identify(&wav, &p)? != i
                    || identify(&rec, &r)? != j
                    || wav.metadata()?.modified()? > until
                    || digest(&mut wav)? != d
                    || digest(&mut rec)? != e
                {
                    return Err(io::Error::other("CACHE_CHANGED"));
                }
                remove(wav, &p)?;
                remove(rec, &r)
            })();
            if ok.is_ok() {
                result.removed += 1;
                result.removed_bytes += n;
            } else {
                result.failed += 1;
            }
        }
    }
    Ok(result)
}

#[cfg(all(windows, test))]
mod tests {
    use super::*;
    #[test]
    fn preview_and_identity_bound_removal_leave_unknown_and_source_untouched() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("native-unit-cache");
        fs::create_dir(&root).unwrap();
        let root = root.canonicalize().unwrap();
        let key = "a".repeat(64);
        let filename = format!("{key}-1.mkv");
        let clip = root.join(&filename);
        let b = b"fictional managed segment";
        fs::write(&clip, b).unwrap();
        let old = SystemTime::now() - Duration::from_secs(8 * 86400);
        fs::File::options()
            .write(true)
            .open(&clip)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let r = ProtectedClip {
            key: key.clone(),
            filename: filename.clone(),
            digest: hex::encode(Sha256::digest(b)),
        };
        let bytes =
            crate::protected_cache::seal(CLIP_SEAL_DOMAIN, &serde_json::to_vec(&r).unwrap())
                .unwrap();
        fs::write(root.join(format!("{key}-1.protected")), bytes).unwrap();
        let unknown = root.join("do-not-delete.txt");
        fs::write(&unknown, b).unwrap();
        let archived = t.path().join("delivery.mkv");
        fs::write(&archived, b).unwrap();
        assert!(managed_clips(&root, 0, None).is_err());
        let v = managed_clips(&root, 7, None).unwrap();
        assert_eq!(v.eligible, 1);
        assert_eq!(v.removed, 0);
        assert!(managed_clips(&root, 7, Some("wrong")).is_err());
        assert!(clip.exists());
        let r = managed_clips(&root, 7, Some(&v.token)).unwrap();
        assert_eq!((r.removed, r.failed), (1, 0));
        assert!(!clip.exists());
        assert_eq!(fs::read(unknown).unwrap(), b);
        assert_eq!(fs::read(archived).unwrap(), b);
    }
}
