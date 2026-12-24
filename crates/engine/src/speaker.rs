use crate::audition_cache::AuditionCache;
use crate::registry::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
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
}

struct Recording {
    cache: Arc<Mutex<AuditionCache>>,
    bytes: Arc<[u8]>,
    cancel: watch::Sender<bool>,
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
}

impl SpeakerRegistry {
    /// Imports a speaker profile while ignoring any untrusted external authorization boolean.
    pub fn import_with_attestation(
        &mut self,
        input: LegacySpeakerInput,
        operator_confirmed: bool,
        operator_name: &str,
    ) -> Result<VerifiedSpeakerProfile, SpeakerAuthorizationError> {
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
            .map(|p| p.speaker_rev + 1)
            .unwrap_or(1);

        let profile = VerifiedSpeakerProfile {
            id: input.id.clone(),
            display_name: input.display_name,
            speaker_rev: next_rev,
            operator_attested_by: operator_name.to_string(),
            reference_text: input.reference_text.trim().to_string(),
            reference_audio_sha256: sha256_hex(&input.reference_audio_bytes),
            reference_duration_ms: pcm.duration_ms(),
            revoked: false,
        };
        let (cancel, _) = watch::channel(false);
        if let Some(old) = self.recordings.insert(
            input.id.clone(),
            Recording {
                cache: Default::default(),
                bytes: input.reference_audio_bytes.into(),
                cancel,
            },
        ) {
            old.cancel.send_replace(true);
            if let Ok(mut c) = old.cache.lock() {
                c.retire();
            };
        }
        self.profiles.insert(input.id, profile.clone());
        Ok(profile)
    }

    /// Revokes a speaker profile and increments `speaker_rev`, blocking queued jobs immediately.
    pub fn revoke(&mut self, speaker_id: &str) -> Result<u32, SpeakerAuthorizationError> {
        let entry = self
            .profiles
            .get_mut(speaker_id)
            .ok_or_else(|| SpeakerAuthorizationError::NotFound(speaker_id.to_string()))?;
        entry.revoked = true;
        entry.speaker_rev += 1;
        if let Some(old) = self.recordings.remove(speaker_id) {
            old.cancel.send_replace(true);
            if let Ok(mut c) = old.cache.lock() {
                c.retire();
            };
        }
        Ok(entry.speaker_rev)
    }

    pub(crate) fn snapshot(
        &self,
        id: &str,
        rev: u32,
    ) -> Result<ActiveVoice, SpeakerAuthorizationError> {
        let profile = self.verify_active_for_job(id, rev)?.clone();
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
        Ok(entry)
    }

    pub fn list_active(&self) -> Vec<VerifiedSpeakerProfile> {
        self.profiles
            .values()
            .filter(|p| !p.revoked && self.recordings.contains_key(&p.id))
            .cloned()
            .collect()
    }
}
