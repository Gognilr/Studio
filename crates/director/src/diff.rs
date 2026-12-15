use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProposalError {
    #[error("unit '{unit_id}' was edited (rev {current_rev} > base {base_rev}); proposal can only be compared, not overwritten")]
    StaleRevision {
        unit_id: String,
        base_rev: u64,
        current_rev: u64,
    },
    #[error("unit '{0}' is locked and cannot be overwritten by AI proposal")]
    UnitLocked(String),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SegmentDiff {
    pub unit_id: String,
    pub before: String,
    pub after: String,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposalPatch {
    pub unit_id: String,
    pub base_rev: u64,
    pub proposed_narration: String,
    pub mode: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CriticWarning {
    pub unit_id: String,
    pub category: String,
    pub detail: String,
}

/// Applies an AI proposal only if the unit is unlocked and has not been modified since `base_rev` (ZK-18).
pub fn apply_proposal_if_fresh(
    current_narration: &str,
    current_rev: u64,
    locked: bool,
    patch: &ProposalPatch,
) -> Result<SegmentDiff, ProposalError> {
    if locked {
        return Err(ProposalError::UnitLocked(patch.unit_id.clone()));
    }
    if current_rev != patch.base_rev {
        return Err(ProposalError::StaleRevision {
            unit_id: patch.unit_id.clone(),
            base_rev: patch.base_rev,
            current_rev,
        });
    }
    Ok(SegmentDiff {
        unit_id: patch.unit_id.clone(),
        before: current_narration.to_string(),
        after: patch.proposed_narration.clone(),
        mode: patch.mode.clone(),
    })
}

/// Built-in critic checking whether numeric values or negation words drifted between source and draft (ZK-18).
pub fn run_builtin_critic(
    unit_id: &str,
    source_quote: &str,
    draft_narration: &str,
) -> Vec<CriticWarning> {
    let mut warnings = Vec::new();

    for neg in ["不得", "严禁", "禁止", "不要"] {
        if source_quote.contains(neg) && !draft_narration.contains(neg) {
            warnings.push(CriticWarning {
                unit_id: unit_id.to_string(),
                category: "negation_drift".to_string(),
                detail: format!("原句含限定否定词「{neg}」，但起草稿中未保留"),
            });
        }
    }

    // Check ASCII numbers present in source quote
    let src_nums: Vec<&str> = source_quote
        .split(|c: char| !c.is_ascii_digit() && c != '.')
        .filter(|s| s.chars().any(|c| c.is_ascii_digit()))
        .collect();
    for num in src_nums {
        if !draft_narration.contains(num) {
            warnings.push(CriticWarning {
                unit_id: unit_id.to_string(),
                category: "numeric_drift".to_string(),
                detail: format!("原句包含数值 {num}，请核对起草稿是否准确表达"),
            });
        }
    }

    warnings
}
