//! Only Windows Credential Manager persists a key. Other platforms fail closed.
use crate::CredentialVault;
use sha2::{Digest, Sha256};

pub fn target(profile: &str, base: &str) -> Result<String, &'static str> {
    if !matches!(profile, "deepseek" | "qwen" | "openai_compatible")
        || CredentialVault::extract_https_host(base).is_err()
    {
        return Err("服务配置不合法。");
    }
    let url = url::Url::parse(base).map_err(|_| "服务配置不合法。")?;
    Ok(format!(
        "Studio.Model/v1/{profile}/{}",
        hex::encode(Sha256::digest(
            url.as_str().trim_end_matches('/').as_bytes()
        ))
    ))
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::Security::Credentials::*;
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    pub fn save(target: &str, secret: &str) -> Result<(), &'static str> {
        let mut name = wide(target);
        let mut blob = secret.as_bytes().to_vec();
        if blob.is_empty() || blob.len() > 2560 || blob.iter().any(|&c| c <= 32 || c >= 127) {
            return Err("密钥格式不合法。");
        }
        let mut cred: CREDENTIALW = unsafe { std::mem::zeroed() };
        cred.Type = CRED_TYPE_GENERIC;
        cred.TargetName = name.as_mut_ptr();
        cred.CredentialBlobSize = blob.len() as u32;
        cred.CredentialBlob = blob.as_mut_ptr();
        cred.Persist = CRED_PERSIST_LOCAL_MACHINE; // user credential, never machine-wide access
        let ok = unsafe { CredWriteW(&cred, 0) };
        blob.fill(0);
        (ok != 0)
            .then_some(())
            .ok_or("Windows 用户凭据库写入失败。")
    }
    pub fn remove(target: &str) -> Result<(), &'static str> {
        if unsafe { CredDeleteW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0) } != 0
            || std::io::Error::last_os_error().raw_os_error() == Some(1168)
        {
            Ok(())
        } else {
            Err("Windows 当前用户凭据清除失败。")
        }
    }
    pub fn read(target: &str) -> Result<String, &'static str> {
        let mut ptr = std::ptr::null_mut();
        if unsafe { CredReadW(wide(target).as_ptr(), CRED_TYPE_GENERIC, 0, &mut ptr) } == 0
            || ptr.is_null()
        {
            return Err("请为当前服务重新绑定密钥。");
        }
        let res = unsafe {
            let c = &*ptr;
            let res = if c.CredentialBlob.is_null()
                || c.CredentialBlobSize == 0
                || c.CredentialBlobSize > 2560
            {
                None
            } else {
                std::str::from_utf8(std::slice::from_raw_parts(
                    c.CredentialBlob,
                    c.CredentialBlobSize as usize,
                ))
                .ok()
                .map(str::to_owned)
            };
            CredFree(ptr.cast());
            res
        };
        res.ok_or("Windows 用户凭据库记录无效。")
    }
}
#[cfg(not(windows))]
mod platform {
    pub fn save(_: &str, _: &str) -> Result<(), &'static str> {
        Err("云端密钥仅保存在 Windows 用户凭据库。")
    }
    pub fn remove(_: &str) -> Result<(), &'static str> {
        Err("当前系统无法清除 Windows 用户凭据。")
    }
    pub fn read(_: &str) -> Result<String, &'static str> {
        Err("当前系统无法读取 Windows 用户凭据。")
    }
}
pub use platform::{read, remove, save};

#[cfg(all(windows, test))]
#[test]
fn s11_removes_only_one_ephemeral_current_user_profile_and_endpoint() {
    let uniq = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let a = format!("https://s11-{uniq}.invalid/first");
    let b = format!("https://s11-{uniq}.invalid/second");
    let addresses = [
        target("qwen", &a).unwrap(),
        target("qwen", &b).unwrap(),
        target("deepseek", &a).unwrap(),
    ];
    struct Cleanup<'a>(&'a [String]);
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            for key in self.0 {
                let _ = remove(key);
            }
        }
    }
    for key in &addresses {
        assert!(read(key).is_err());
    }
    let _cleanup = Cleanup(&addresses);
    for key in &addresses {
        save(key, "fixture-only").unwrap();
    }
    remove(&addresses[0]).unwrap();
    remove(&addresses[0]).unwrap();
    assert!(read(&addresses[0]).is_err());
    for key in &addresses[1..] {
        assert!(read(key).is_ok());
    }
}
