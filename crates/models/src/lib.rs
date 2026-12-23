//! Local credential binding, outbound send-scope preview/SHA, worst-case budget
//! accounting, and unified DeepSeek / Qwen / OpenAI-compatible adapters (ZK-15, ZK-16).

pub mod budget;
pub mod credential;
pub mod provider;
pub mod scope;

pub use budget::{BudgetError, BudgetLedger, CostEstimate, UsageRecord};
pub use credential::{CredentialError, CredentialRecord, CredentialVault};
pub use provider::{
    parse_sse_chunk, NormalizedProviderError, ProviderAdapter, ProviderCapabilities, ProviderKind,
    SseEvent,
};
pub use scope::{OutboundScopeRequest, ScopeError, ScopeGrant, ScopePagePolicy};

pub mod dispatch;
pub mod os_key;
