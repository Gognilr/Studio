//! Protected spill for a single live authorization. The in-memory allowlist is
//! intentionally not restored on app restart: speaker grant revisions currently
//! start from 1 on reimport. No permanent biometric reference or plaintext WAV.
use crate::voice::VoiceOutput;
use serde::Serialize;
use std::{collections::VecDeque, fs, io::Write, path::Path};
use studio_media::{audio_export::decode_pcm16, protected_cache};
const MIB: usize = 1024 * 1024;
const LIMIT: usize = 64 * MIB;
#[derive(Default)]
pub(crate) struct AuditionCache {
    dir: Option<tempfile::TempDir>,
    entries: VecDeque<(String, usize)>,
    bytes: usize,
    retired: bool,
}
impl AuditionCache {
    pub(crate) fn retire(&mut self) {
        self.retired = true;
        self.clear();
    }
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.bytes = 0;
        self.dir.take();
    }
    pub(crate) fn get(&self, key: &str) -> Option<VoiceOutput> {
        if self.retired || !self.entries.iter().any(|e| e.0 == key) {
            return None;
        }
        let p = self.dir.as_ref()?.path().join(key);
        if p.canonicalize().ok()? != self.dir.as_ref()?.path().canonicalize().ok()?.join(key) {
            return None;
        }
        let sealed = protected_cache::read_bounded(&p, 8 * MIB as u64)?;
        let wav = protected_cache::open(key.as_bytes(), &sealed)?;
        let pcm = decode_pcm16(&wav).ok()?;
        if pcm.channels != 1 {
            return None;
        }
        let duration_ms = pcm.duration_ms();
        Some(VoiceOutput::Preview {
            wav,
            duration_ms,
            needs_review: true,
        })
    }
    pub(crate) fn put(&mut self, data: &Path, key: &str, wav: &[u8]) {
        if self.retired || wav.len() > 7 * MIB || self.entries.iter().any(|e| e.0 == key) {
            return;
        }
        let Some(sealed) = protected_cache::seal(key.as_bytes(), wav) else {
            return;
        };
        if self.dir.is_none() {
            self.dir = tempfile::Builder::new()
                .prefix(".protected-audition-")
                .tempdir_in(data)
                .ok();
        }
        let Some(dir) = self.dir.as_ref() else { return };
        while self.entries.len() >= 64 || self.bytes + sealed.len() > LIMIT {
            let Some((old, size)) = self.entries.pop_front() else {
                return;
            };
            let _ = fs::remove_file(dir.path().join(old));
            self.bytes -= size;
        }
        let Ok(mut f) = tempfile::NamedTempFile::new_in(dir.path()) else {
            return;
        };
        if f.write_all(&sealed).is_ok() && f.persist_noclobber(dir.path().join(key)).is_ok() {
            self.bytes += sealed.len();
            self.entries.push_back((key.to_owned(), sealed.len()));
        }
    }
}
pub(crate) fn key<T: Serialize>(inputs: &T) -> Result<String, String> {
    serde_json::to_vec(&("studio-audition-only-v1", inputs))
        .map(|b| crate::registry::sha256_hex(&b))
        .map_err(|_| "试听输入无效。".into())
}
