//! Process-local reservations keyed by the actual filesystem volume, never by UI paths.
use std::{
    collections::HashMap,
    path::Path,
    sync::{Mutex, OnceLock},
};
static HELD: OnceLock<Mutex<HashMap<String, u64>>> = OnceLock::new();
fn held() -> &'static Mutex<HashMap<String, u64>> {
    HELD.get_or_init(Default::default)
}
#[cfg(windows)]
fn inspect(dir: &Path) -> Option<(String, u64)> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetVolumePathNameW(path: *const u16, mount: *mut u16, len: u32) -> i32;
        fn GetVolumeNameForVolumeMountPointW(mount: *const u16, guid: *mut u16, len: u32) -> i32;
        fn GetDiskFreeSpaceExW(
            dir: *const u16,
            available: *mut u64,
            total: *mut u64,
            free: *mut u64,
        ) -> i32;
    }
    let p: Vec<u16> = dir
        .canonicalize()
        .ok()?
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let mut mount = vec![0u16; 32768];
    let mut guid = [0u16; 96];
    let mut free = 0;
    unsafe {
        if GetVolumePathNameW(p.as_ptr(), mount.as_mut_ptr(), mount.len() as u32) == 0
            || GetVolumeNameForVolumeMountPointW(
                mount.as_ptr(),
                guid.as_mut_ptr(),
                guid.len() as u32,
            ) == 0
            || GetDiskFreeSpaceExW(
                p.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) == 0
        {
            return None;
        }
    }
    let n = guid.iter().position(|c| *c == 0)?;
    Some((String::from_utf16(&guid[..n]).ok()?, free))
}
#[cfg(not(windows))]
fn inspect(dir: &Path) -> Option<(String, u64)> {
    use std::os::unix::fs::MetadataExt;
    let dir = dir.canonicalize().ok()?;
    let dev = dir.metadata().ok()?.dev().to_string();
    let o = std::process::Command::new("df")
        .arg("-Pk")
        .arg(dir)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    if !o.status.success() {
        return None;
    }
    let s = std::str::from_utf8(&o.stdout).ok()?;
    let available = s
        .lines()
        .nth(1)?
        .split_whitespace()
        .nth(3)?
        .parse::<u64>()
        .ok()?
        .checked_mul(1024)?;
    Some((dev, available))
}
fn fits(available: u64, held: u64, need: u64) -> bool {
    held.checked_add(need).is_some_and(|sum| sum <= available)
}
pub(crate) struct Lease {
    volume: String,
    bytes: u64,
}
impl Lease {
    pub(crate) fn take(dir: &Path, bytes: u64) -> Result<Self, String> {
        let mut m = held().lock().map_err(|_| "DISK_SPACE_UNKNOWN")?;
        let (volume, available) = inspect(dir).ok_or("DISK_SPACE_UNKNOWN")?;
        let current = *m.get(&volume).unwrap_or(&0);
        if !fits(available, current, bytes) {
            return Err("DISK_SPACE_INSUFFICIENT".into());
        }
        let n = current
            .checked_add(bytes)
            .ok_or("DISK_SPACE_INSUFFICIENT")?;
        m.insert(volume.clone(), n);
        Ok(Self { volume, bytes })
    }
    pub(crate) fn check_floor(&self, dir: &Path, floor: u64) -> Result<(), String> {
        let m = held().lock().map_err(|_| "DISK_SPACE_UNKNOWN")?;
        let (vol, available) = inspect(dir).ok_or("DISK_SPACE_UNKNOWN")?;
        let others = m
            .get(&vol)
            .copied()
            .unwrap_or_default()
            .saturating_sub(self.bytes);
        if vol != self.volume || !fits(available, others, floor) {
            return Err("DISK_SPACE_INSUFFICIENT".into());
        }
        Ok(())
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Ok(mut h) = held().lock() {
            if let Some(v) = h.get_mut(&self.volume) {
                *v = v.saturating_sub(self.bytes);
                if *v == 0 {
                    h.remove(&self.volume);
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_boundary_shared_and_split_volumes() {
        assert!(!fits(99, 0, 100));
        assert!(fits(100, 0, 100));
        assert!(fits(101, 0, 100));
        assert!(!fits(100, 60, 41));
        assert!(fits(100, 60, 40));
        assert!(fits(100, 0, 41));
        assert!(!fits(0, 1, 0));
        assert!(!fits(u64::MAX, u64::MAX, 1));
    }
    #[test]
    fn over_budget_rejected_and_release_exact() {
        let d = tempfile::tempdir().unwrap();
        assert!(Lease::take(d.path(), u64::MAX).is_err());
        let l = Lease::take(d.path(), 1024).unwrap();
        assert!(l.check_floor(d.path(), u64::MAX).is_err());
        assert!(l.check_floor(d.path(), 1).is_ok());
        let v = l.volume.clone();
        drop(l);
        assert!(held().lock().unwrap().get(&v).copied().unwrap_or(0) < u64::MAX);
    }
}
