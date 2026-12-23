//! OS-account protected cache receipts. DPAPI authenticates their contents under
//! the current Windows account; this is not protection against an arbitrary
//! malicious program already executing with that account's privileges.
//! Other platforms cannot acquire this authority and never persist/reuse it.
#[cfg(windows)]
mod platform {
    use std::ffi::c_void;
    #[repr(C)]
    struct Blob {
        len: u32,
        data: *mut u8,
    }
    #[link(name = "crypt32")]
    unsafe extern "system" {
        fn CryptProtectData(
            input: *mut Blob,
            description: *const u16,
            entropy: *mut Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
        fn CryptUnprotectData(
            input: *mut Blob,
            description: *mut *mut u16,
            entropy: *mut Blob,
            reserved: *mut c_void,
            prompt: *mut c_void,
            flags: u32,
            output: *mut Blob,
        ) -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LocalFree(mem: *mut c_void) -> *mut c_void;
    }
    pub fn transform(bytes: &[u8], domain: &[u8], protect: bool) -> Option<Vec<u8>> {
        let mut input = Blob {
            len: u32::try_from(bytes.len()).ok()?,
            data: bytes.as_ptr() as *mut u8,
        };
        let mut entropy = Blob {
            len: u32::try_from(domain.len()).ok()?,
            data: domain.as_ptr() as *mut u8,
        };
        let mut out = Blob {
            len: 0,
            data: std::ptr::null_mut(),
        };
        let ok = unsafe {
            if protect {
                CryptProtectData(
                    &mut input,
                    std::ptr::null(),
                    &mut entropy,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    1,
                    &mut out,
                )
            } else {
                CryptUnprotectData(
                    &mut input,
                    std::ptr::null_mut(),
                    &mut entropy,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    1,
                    &mut out,
                )
            }
        };
        let result = if ok != 0 && !out.data.is_null() && out.len <= 8 * 1024 * 1024 {
            Some(unsafe { std::slice::from_raw_parts(out.data, out.len as usize) }.to_vec())
        } else {
            None
        };
        if !out.data.is_null() {
            unsafe {
                LocalFree(out.data.cast());
            }
        }
        result
    }
}
#[cfg(not(windows))]
mod platform {
    pub fn transform(_: &[u8], _: &[u8], _: bool) -> Option<Vec<u8>> {
        None
    }
}
pub fn seal(domain: &[u8], bytes: &[u8]) -> Option<Vec<u8>> {
    platform::transform(bytes, domain, true)
}
pub fn open(domain: &[u8], bytes: &[u8]) -> Option<Vec<u8>> {
    platform::transform(bytes, domain, false)
}
pub fn read_bounded(path: &std::path::Path, max: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() || file.metadata().ok()?.len() > max {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn platform_requires_os_authority_and_disallows_plaintext_and_wrong_scope() {
        assert!(open(b"unit-a", b"plain forged receipt").is_none());
        if cfg!(windows) {
            let sealed = seal(b"unit-a", b"verified digest").expect("DPAPI current user");
            assert_eq!(open(b"unit-a", &sealed).unwrap(), b"verified digest");
            assert!(open(b"unit-b", &sealed).is_none());
            let mut corrupt = sealed;
            let i = corrupt.len() / 2;
            corrupt[i] ^= 1;
            assert!(open(b"unit-a", &corrupt).is_none());
        } else {
            assert!(seal(b"unit-a", b"verified digest").is_none());
        }
    }
}
