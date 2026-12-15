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
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopePagePolicy {
    pub page: u32,
    pub include_text: bool,
    pub include_image: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutboundScopeRequest {
    pub provider: String,
    pub model: String,
    pub task: String,
    pub pages: Vec<ScopePagePolicy>,
    pub glossary_terms: Vec<String>,
    pub max_calls: u32,
    pub max_retries: u32,
    pub budget_usd_cents: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScopeGrant {
    pub scope_sha: String,
    pub provider: String,
    pub model: String,
    pub revoked: bool,
}

impl OutboundScopeRequest {
    /// Computes deterministic `scope_sha` over the exact outbound scope parameters (ZK-15).
    pub fn compute_scope_sha(&self) -> Result<String, ScopeError> {
        let any_included = self.pages.iter().any(|p| p.include_text || p.include_image);
        if !any_included {
            return Err(ScopeError::EmptyScope);
        }
        let canonical = serde_json::to_string(self).unwrap_or_default();
        let mut hasher = Sha256::new();
        hasher.update(canonical.as_bytes());
        Ok(hex::encode(hasher.finalize()))
    }

    pub fn authorize(&self) -> Result<ScopeGrant, ScopeError> {
        let sha = self.compute_scope_sha()?;
        Ok(ScopeGrant {
            scope_sha: sha,
            provider: self.provider.clone(),
            model: self.model.clone(),
            revoked: false,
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
        Ok(())
    }
}
