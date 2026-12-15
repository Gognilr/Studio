use crate::registry::sha256_hex;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SpeakerAuthorizationError {
    #[error("explicit operator authorization is required; external boolean flags are ignored")]
    MissingOperatorAttestation,
    #[error("reference audio duration {0}ms is outside allowed range (1500..20000ms)")]
    InvalidReferenceDuration(u64),
    #[error("reference transcript must not be empty")]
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
    pub reference_duration_ms: u64,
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
    pub revoked: bool,
}

#[derive(Debug, Default)]
pub struct SpeakerRegistry {
    profiles: BTreeMap<String, VerifiedSpeakerProfile>,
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
        if input.reference_duration_ms < 1500 || input.reference_duration_ms > 20_000 {
            return Err(SpeakerAuthorizationError::InvalidReferenceDuration(
                input.reference_duration_ms,
            ));
        }
        if input.reference_text.trim().is_empty() {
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
            revoked: false,
        };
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
        Ok(entry.speaker_rev)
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
}
