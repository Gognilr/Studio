use crate::audition_cache::AuditionCache;
use crate::registry::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};
use studio_media::audio_export::decode_pcm16;
use thiserror::Error;
use tokio::sync::watch;

#[derive(Debug, Error)]
pub enum SpeakerAuthorizationError {
    #[error("explicit operator authorization is required; external boolean flags are ignored")]
    MissingOperatorAttestation,
    #[error("参考录音必须为 3 至 10 秒，当前为 {0} 毫秒。")]
    InvalidReferenceDuration(u64),
    #[error("请提供本人或已授权的非静音 PCM16 WAV 录音（不超过 8 MiB）。")]
    InvalidReferenceAudio,
    #[error("讲师标识、名称或授权人无效。")]
    InvalidIdentity,
    #[error("请核对参考句文字。")]
    EmptyTranscript,
    #[error("此次声音授权不包含所需用途，或已到期。")]
    UseDenied,
    #[error("speaker '{0}' not found")]
    NotFound(String),
    #[error("speaker '{0}' has been revoked at rev {1}")]
    Revoked(String, u32),
}

/// Incoming legacy profile or offline `speaker.json` payload.
/// Notice: any incoming `authorized` boolean is deliberately ignored (ZK-11).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacySpeakerInput {
    pub id: String,
    pub display_name: String,
    #[serde(default)]
    pub external_authorized_flag: bool,
    pub reference_text: String,
    pub reference_audio_bytes: Vec<u8>,
}

/// A personal, local grant only. It never conveys commercial or redistribution rights.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LocalUse {
    Audition,
    Production,
    Delivery,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VoiceGrant {
    pub scope: LocalUse,
    pub keep_playback: bool,
    pub expires_unix: Option<u64>,
}
impl VoiceGrant {
    pub fn valid_at(&self, now: u64) -> bool {
        self.expires_unix.is_none_or(|end| now < end)
    }
    pub fn permits(&self, use_: LocalUse, now: u64) -> bool {
        self.valid_at(now)
            && match use_ {
                LocalUse::Audition => true,
                LocalUse::Production => self.scope != LocalUse::Audition,
                LocalUse::Delivery => self.scope == LocalUse::Delivery,
            }
    }
}
pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(u64::MAX, |d| d.as_secs())
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifiedSpeakerProfile {
    pub id: String,
    pub display_name: String,
    pub speaker_rev: u32,
    pub operator_attested_by: String,
    pub reference_text: String,
    pub reference_audio_sha256: String,
    pub reference_duration_ms: u64,
    pub revoked: bool,
    pub grant: VoiceGrant,
    pub grant_id: String,
}

struct Recording {
    cache: Arc<Mutex<AuditionCache>>,
    bytes: Arc<[u8]>,
    cancel: watch::Sender<bool>,
    expiry_task: Option<tokio::task::JoinHandle<()>>,
}
impl Drop for Recording {
    fn drop(&mut self) {
        if let Some(timer) = self.expiry_task.take() {
            timer.abort();
        }
        self.cancel.send_replace(true);
        if let Ok(mut cache) = self.cache.lock() {
            cache.retire();
        }
    }
}

/// Never Serialize, log, or store recordings in the project database.
pub(crate) struct ActiveVoice {
    pub cache: Arc<Mutex<AuditionCache>>,
    pub profile: VerifiedSpeakerProfile,
    pub bytes: Arc<[u8]>,
    pub cancellation: watch::Receiver<bool>,
}

#[derive(Default)]
pub struct SpeakerRegistry {
    profiles: BTreeMap<String, VerifiedSpeakerProfile>,
    recordings: BTreeMap<String, Recording>,
    denied: BTreeSet<String>,
}

impl SpeakerRegistry {
    /// Imports a speaker profile while ignoring any untrusted external authorization boolean.
    pub fn import_with_attestation(
        &mut self,
        input: LegacySpeakerInput,
        operator_confirmed: bool,
        operator_name: &str,
    ) -> Result<VerifiedSpeakerProfile, SpeakerAuthorizationError> {
        self.import_scoped(
            input,
            operator_confirmed,
            operator_name,
            VoiceGrant {
                scope: LocalUse::Production,
                keep_playback: false,
                expires_unix: None,
            },
            0,
            String::new(),
        )
    }
    pub fn import_scoped(
        &mut self,
        input: LegacySpeakerInput,
        operator_confirmed: bool,
        operator_name: &str,
        grant: VoiceGrant,
        previous_revision: u32,
        grant_id: String,
    ) -> Result<VerifiedSpeakerProfile, SpeakerAuthorizationError> {
        if !grant.valid_at(unix_now()) || input.id.starts_with("preset-") {
            return Err(SpeakerAuthorizationError::UseDenied);
        }
        if !operator_confirmed || operator_name.trim().is_empty() {
            return Err(SpeakerAuthorizationError::MissingOperatorAttestation);
        }
        if input.id.is_empty()
            || input.id.len() > 100
            || !input
                .id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
            || input.display_name.trim().is_empty()
            || input.display_name.len() > 512
            || operator_name.len() > 512
        {
            return Err(SpeakerAuthorizationError::InvalidIdentity);
        }
        if input.reference_audio_bytes.len() > 8 * 1024 * 1024 {
            return Err(SpeakerAuthorizationError::InvalidReferenceAudio);
        }
        let pcm = decode_pcm16(&input.reference_audio_bytes)
            .map_err(|_| SpeakerAuthorizationError::InvalidReferenceAudio)?;
        if !(3 * u64::from(pcm.rate)..=10 * u64::from(pcm.rate)).contains(&pcm.frames) {
            return Err(SpeakerAuthorizationError::InvalidReferenceDuration(
                pcm.duration_ms(),
            ));
        }
        if input.reference_text.trim().is_empty() || input.reference_text.chars().count() > 500 {
            return Err(SpeakerAuthorizationError::EmptyTranscript);
        }

        let next_rev = self
            .profiles
            .get(&input.id)
            .map_or(previous_revision, |p| p.speaker_rev.max(previous_revision))
            .checked_add(1)
            .ok_or(SpeakerAuthorizationError::InvalidIdentity)?;

        let profile = VerifiedSpeakerProfile {
            id: input.id.clone(),
            display_name: input.display_name,
            speaker_rev: next_rev,
            operator_attested_by: operator_name.to_string(),
            reference_text: input.reference_text.trim().to_string(),
            reference_audio_sha256: sha256_hex(&input.reference_audio_bytes),
            reference_duration_ms: pcm.duration_ms(),
            revoked: false,
            grant,
            grant_id,
        };
        let (cancel, _) = watch::channel(false);
        let cache: Arc<Mutex<AuditionCache>> = Default::default();
        let expiry_task = grant.expires_unix.and_then(|deadline| {
            let runtime = tokio::runtime::Handle::try_current().ok()?;
            let stop = cancel.clone();
            let cache = cache.clone();
            Some(runtime.spawn(async move {
                loop {
                    let remaining = deadline.saturating_sub(unix_now());
                    if remaining == 0 {
                        break;
                    }
                    tokio::time::sleep(std::time::Duration::from_secs(remaining.min(60))).await;
                }
                stop.send_replace(true);
                if let Ok(mut guard) = cache.lock() {
                    guard.retire();
                }
            }))
        });
        self.recordings.insert(
            input.id.clone(),
            Recording {
                cache,
                expiry_task,
                bytes: input.reference_audio_bytes.into(),
                cancel,
            },
        );
        self.denied.remove(&input.id);
        self.profiles.insert(input.id, profile.clone());
        Ok(profile)
    }

    /// Revokes a speaker profile and increments `speaker_rev`, blocking queued jobs immediately.
    pub fn revoke(&mut self, speaker_id: &str) -> Result<u32, SpeakerAuthorizationError> {
        self.denied.insert(speaker_id.into());
        let entry = self
            .profiles
            .get_mut(speaker_id)
            .ok_or_else(|| SpeakerAuthorizationError::NotFound(speaker_id.to_string()))?;
        if entry.revoked {
            return Ok(entry.speaker_rev);
        }
        entry.revoked = true;
        entry.speaker_rev = entry.speaker_rev.saturating_add(1);
        self.recordings.remove(speaker_id);
        Ok(entry.speaker_rev)
    }

    pub(crate) fn snapshot(
        &self,
        id: &str,
        rev: u32,
    ) -> Result<ActiveVoice, SpeakerAuthorizationError> {
        let profile = self.verify_use(id, rev, LocalUse::Audition)?.clone();
        let recording = self
            .recordings
            .get(id)
            .ok_or(SpeakerAuthorizationError::InvalidReferenceAudio)?;
        Ok(ActiveVoice {
            cache: recording.cache.clone(),
            profile,
            bytes: recording.bytes.clone(),
            cancellation: recording.cancel.subscribe(),
        })
    }

    pub fn verify_active_for_job(
        &self,
        speaker_id: &str,
        expected_rev: u32,
    ) -> Result<&VerifiedSpeakerProfile, SpeakerAuthorizationError> {
        self.verify_use(speaker_id, expected_rev, LocalUse::Production)
    }
    pub fn verify_use(
        &self,
        speaker_id: &str,
        expected_rev: u32,
        purpose: LocalUse,
    ) -> Result<&VerifiedSpeakerProfile, SpeakerAuthorizationError> {
        if self.denied.contains(speaker_id) && !self.profiles.contains_key(speaker_id) {
            return Err(SpeakerAuthorizationError::Revoked(speaker_id.into(), 0));
        }
        let entry = self
            .profiles
            .get(speaker_id)
            .ok_or_else(|| SpeakerAuthorizationError::NotFound(speaker_id.to_string()))?;
        if entry.revoked || entry.speaker_rev != expected_rev {
            return Err(SpeakerAuthorizationError::Revoked(
                speaker_id.to_string(),
                entry.speaker_rev,
            ));
        }
        if !entry.grant.permits(purpose, unix_now()) {
            return Err(SpeakerAuthorizationError::UseDenied);
        }
        Ok(entry)
    }

    pub fn revision_state(&self, id: &str) -> Option<(u32, bool)> {
        self.profiles.get(id).map(|p| (p.speaker_rev, p.revoked))
    }
    /// Only explicit current-process revocations, never missing profiles or expiry.
    pub fn revoked_cache_grants(&self) -> std::collections::BTreeSet<String> {
        self.profiles
            .values()
            .filter(|p| p.revoked && !p.grant_id.is_empty())
            .map(|p| crate::registry::sha256_hex(p.grant_id.as_bytes()))
            .collect()
    }
    pub fn list_active(&self) -> Vec<VerifiedSpeakerProfile> {
        self.profiles
            .values()
            .filter(|p| !p.revoked && self.recordings.contains_key(&p.id))
            .cloned()
            .collect()
    }
}

#[cfg(test)]
mod s05 {
    use super::*;
    fn wav() -> Vec<u8> {
        let n = 3 * 8000u32;
        let mut w = Vec::new();
        w.extend(b"RIFF");
        w.extend((36 + n * 2).to_le_bytes());
        w.extend(b"WAVEfmt ");
        w.extend(16u32.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(1u16.to_le_bytes());
        w.extend(8000u32.to_le_bytes());
        w.extend(16000u32.to_le_bytes());
        w.extend(2u16.to_le_bytes());
        w.extend(16u16.to_le_bytes());
        w.extend(b"data");
        w.extend((n * 2).to_le_bytes());
        for i in 0..n {
            w.extend((if i % 20 < 10 { 1200i16 } else { -1200i16 }).to_le_bytes());
        }
        w
    }
    fn input(id: &str) -> LegacySpeakerInput {
        LegacySpeakerInput {
            id: id.into(),
            display_name: "TEST_ONLY".into(),
            external_authorized_flag: true,
            reference_text: "测试".into(),
            reference_audio_bytes: wav(),
        }
    }
    fn grant(scope: LocalUse) -> VoiceGrant {
        VoiceGrant {
            scope,
            keep_playback: true,
            expires_unix: None,
        }
    }
    #[test]
    fn matrix_expiry_and_scope_changes_cannot_reuse_a_previous_revision() {
        let mut r = SpeakerRegistry::default();
        let p = r
            .import_scoped(
                input("test"),
                true,
                "TEST_ONLY",
                grant(LocalUse::Audition),
                11,
                "grant-a".into(),
            )
            .unwrap();
        assert_eq!(p.speaker_rev, 12);
        assert!(r.verify_use("test", 12, LocalUse::Audition).is_ok());
        assert!(r.verify_use("test", 12, LocalUse::Production).is_err());
        assert!(r.verify_use("test", 12, LocalUse::Delivery).is_err());
        let voice = r.snapshot("test", 12).unwrap();
        assert_eq!(r.revoke("test").unwrap(), 13);
        assert!(*voice.cancellation.borrow());
        assert!(r.snapshot("test", 12).is_err());
        let p = r
            .import_scoped(
                input("test"),
                true,
                "TEST_ONLY",
                grant(LocalUse::Production),
                0,
                "grant-b".into(),
            )
            .unwrap();
        assert_eq!(p.speaker_rev, 14);
        assert!(r.verify_use("test", 12, LocalUse::Audition).is_err());
        assert!(r.verify_use("test", 14, LocalUse::Production).is_ok());
        assert!(r.verify_use("test", 14, LocalUse::Delivery).is_err());
        assert!(r
            .import_scoped(
                input("preset-x"),
                true,
                "TEST_ONLY",
                grant(LocalUse::Delivery),
                0,
                "x".into()
            )
            .is_err());
        assert!(r
            .import_scoped(
                input("test"),
                false,
                "TEST_ONLY",
                grant(LocalUse::Delivery),
                0,
                "x".into()
            )
            .is_err());
        let end = VoiceGrant {
            expires_unix: Some(42),
            ..grant(LocalUse::Delivery)
        };
        assert!(end.permits(LocalUse::Delivery, 41));
        assert!(!end.permits(LocalUse::Audition, 42));
        // Separate simulated accounts: no voice or active consent implicitly crosses the boundary.
        assert!(SpeakerRegistry::default()
            .verify_use("test", 14, LocalUse::Audition)
            .is_err());
        let p = r
            .import_scoped(
                input("test"),
                true,
                "TEST_ONLY",
                grant(LocalUse::Delivery),
                0,
                "grant-c".into(),
            )
            .unwrap();
        assert!(r
            .verify_use("test", p.speaker_rev, LocalUse::Delivery)
            .is_ok());
    }
}
