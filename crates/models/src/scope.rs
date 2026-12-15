use crate::CredentialVault;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum ScopeError {
    #[error("scope authorization mismatch: expected {expected}, actual payload is {actual}")]
    ScopeChanged { expected: String, actual: String },
    #[error("scope has been revoked")]
    Revoked,
    #[error("no pages selected for outbound payload")]
    EmptyScope,
    #[error("invalid preview scope, endpoint or budget")]
    InvalidScope,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopePagePolicy {
    pub page: u32,
    pub include_text: bool,
    pub include_image: bool,
    pub text_sha256: Option<String>,
    pub image_sha256: Option<String>,
}

/// Serialized in this field order by both the WebView and serde. Only digests
/// cross the local IPC boundary for page text, images and additional context.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OutboundScopeRequest {
    pub source_sha256: String,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub task: String,
    pub context_sha256: String,
    pub pages: Vec<ScopePagePolicy>,
    pub max_calls: u32,
    pub max_retries: u32,
    pub budget_usd_cents: u64,
}

/// A local confirmation only. This is neither permission to dispatch a network
/// request nor evidence that a provider received or charged for anything.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScopeGrant {
    pub scope_sha: String,
    pub provider: String,
    pub model: String,
    pub revoked: bool,
    pub preview_only: bool,
}

fn is_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn checked_digest(selected: bool, value: &Option<String>) -> bool {
    match value {
        Some(digest) => selected && is_digest(digest),
        None => !selected,
    }
}

impl OutboundScopeRequest {
    pub fn compute_scope_sha(&self) -> Result<String, ScopeError> {
        if !self.pages.iter().any(|p| p.include_text || p.include_image) {
            return Err(ScopeError::EmptyScope);
        }
        if !is_digest(&self.source_sha256)
            || !is_digest(&self.context_sha256)
            || !matches!(
                self.provider.as_str(),
                "deepseek" | "qwen" | "openai_compatible"
            )
            || CredentialVault::extract_https_host(&self.base_url).is_err()
            || [&self.model, &self.task]
                .iter()
                .any(|v| v.is_empty() || v.trim() != v.as_str() || v.chars().any(char::is_control))
            || !(1..=100).contains(&self.max_calls)
            || self.max_retries > 1
            || !(1..=9_007_199_254_740_991).contains(&self.budget_usd_cents)
            || self.pages.iter().enumerate().any(|(i, p)| {
                p.page as usize != i + 1
                    || !checked_digest(p.include_text, &p.text_sha256)
                    || !checked_digest(p.include_image, &p.image_sha256)
            })
        {
            return Err(ScopeError::InvalidScope);
        }
        let canonical = serde_json::to_vec(self).map_err(|_| ScopeError::InvalidScope)?;
        Ok(hex::encode(Sha256::digest(canonical)))
    }

    pub fn authorize(&self) -> Result<ScopeGrant, ScopeError> {
        let sha = self.compute_scope_sha()?;
        Ok(ScopeGrant {
            scope_sha: sha,
            provider: self.provider.clone(),
            model: self.model.clone(),
            revoked: false,
            preview_only: true,
        })
    }

    pub fn verify_grant(&self, grant: &ScopeGrant) -> Result<(), ScopeError> {
        if grant.revoked {
            return Err(ScopeError::Revoked);
        }
        let actual = self.compute_scope_sha()?;
        if actual != grant.scope_sha {
            return Err(ScopeError::ScopeChanged {
                expected: grant.scope_sha.clone(),
                actual,
            });
        }
        if !grant.preview_only || grant.provider != self.provider || grant.model != self.model {
            return Err(ScopeError::InvalidScope);
        }
        Ok(())
    }
}
