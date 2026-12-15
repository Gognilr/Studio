use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum CredentialError {
    #[error("expected an HTTPS service URL without credentials, query or fragment")]
    InsecureUrl,
    #[error("offline mode is enabled; remote endpoint probes are forbidden")]
    OfflineModeForbidden,
    #[error("credential not bound for host '{0}'")]
    UnboundForHost(String),
    #[error("api key cannot be empty")]
    EmptySecret,
}

/// Metadata stored in app state — never holds raw secret bytes (ZK-15).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CredentialRecord {
    pub profile_id: String,
    pub bound_host: String,
    pub masked_hint: String,
    pub key_fingerprint: String,
}

/// One-way write-only credential vault with host-change unbinding & log redaction.
#[derive(Debug, Default)]
pub struct CredentialVault {
    records: BTreeMap<String, CredentialRecord>,
    offline_mode: bool,
}

impl CredentialVault {
    pub fn set_offline_mode(&mut self, offline: bool) {
        self.offline_mode = offline;
    }

    pub fn is_offline(&self) -> bool {
        self.offline_mode
    }

    /// Validates HTTPS base URL and extracts normalized host.
    pub fn extract_https_host(base_url: &str) -> Result<String, CredentialError> {
        // Match the URL parser used by the WebView. Reject ambiguous spellings
        // before normalization, and never include the submitted URL in errors.
        let rest = base_url
            .strip_prefix("https://")
            .ok_or(CredentialError::InsecureUrl)?;
        if rest.starts_with('/')
            || base_url.contains(['@', '\\'])
            || base_url
                .chars()
                .any(|c| c.is_control() || c.is_whitespace())
        {
            return Err(CredentialError::InsecureUrl);
        }
        let url = url::Url::parse(base_url).map_err(|_| CredentialError::InsecureUrl)?;
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || url.port() == Some(0)
        {
            return Err(CredentialError::InsecureUrl);
        }
        url.host_str()
            .map(str::to_owned)
            .ok_or(CredentialError::InsecureUrl)
    }

    pub fn store_key(
        &mut self,
        profile_id: &str,
        base_url: &str,
        raw_secret: &str,
    ) -> Result<CredentialRecord, CredentialError> {
        let host = Self::extract_https_host(base_url)?;
        let secret = raw_secret.trim();
        if secret.is_empty() {
            return Err(CredentialError::EmptySecret);
        }
        let tail = if secret.is_ascii() && secret.len() > 4 {
            &secret[secret.len() - 4..]
        } else {
            "****"
        };
        let mut hasher = Sha256::new();
        hasher.update(secret.as_bytes());
        let fp = hex::encode(hasher.finalize());

        let rec = CredentialRecord {
            profile_id: profile_id.to_string(),
            bound_host: host,
            masked_hint: format!("****{tail}"),
            key_fingerprint: fp,
        };
        self.records.insert(profile_id.to_string(), rec.clone());
        Ok(rec)
    }

    /// Changing the endpoint host unbinds any previously saved credential (ZK-15).
    pub fn verify_host_binding(
        &mut self,
        profile_id: &str,
        target_base_url: &str,
    ) -> Result<&CredentialRecord, CredentialError> {
        if self.offline_mode {
            return Err(CredentialError::OfflineModeForbidden);
        }
        let target_host = Self::extract_https_host(target_base_url)?;
        let mismatch = self
            .records
            .get(profile_id)
            .map(|r| r.bound_host != target_host)
            .unwrap_or(true);
        if mismatch {
            self.records.remove(profile_id);
            return Err(CredentialError::UnboundForHost(target_host));
        }
        self.records
            .get(profile_id)
            .ok_or(CredentialError::UnboundForHost(target_host))
    }

    /// Scrubs any secret-like bearer token from diagnostic logs.
    pub fn redact_log_line(line: &str) -> String {
        if let Some(idx) = line.find("sk-") {
            let prefix = &line[..idx];
            format!("{prefix}[REDACTED_API_KEY]")
        } else {
            line.to_string()
        }
    }
}
