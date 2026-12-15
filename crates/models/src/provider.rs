use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    DeepSeek,
    Qwen,
    OpenAiCompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub provider: ProviderKind,
    pub default_base_url: String,
    pub supports_json_mode: bool,
    pub supports_streaming: bool,
    pub supports_vision: bool,
    pub supports_reasoning_param: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProviderAdapter {
    pub kind: ProviderKind,
    pub base_url: String,
    pub model: String,
    pub capabilities: ProviderCapabilities,
}

impl ProviderAdapter {
    pub fn for_provider(
        kind: ProviderKind,
        model: impl Into<String>,
        custom_base: Option<String>,
    ) -> Self {
        let model_str = model.into();
        let is_vision_model =
            model_str.contains("vl") || model_str.contains("4o") || model_str.contains("vision");
        let caps = match kind {
            ProviderKind::DeepSeek => ProviderCapabilities {
                provider: kind,
                default_base_url: "https://api.deepseek.com/v1".to_string(),
                supports_json_mode: true,
                supports_streaming: true,
                supports_vision: false,
                supports_reasoning_param: model_str.contains("reasoner"),
            },
            ProviderKind::Qwen => ProviderCapabilities {
                provider: kind,
                default_base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1".to_string(),
                supports_json_mode: true,
                supports_streaming: true,
                supports_vision: is_vision_model,
                supports_reasoning_param: false,
            },
            ProviderKind::OpenAiCompatible => ProviderCapabilities {
                provider: kind,
                default_base_url: "https://api.openai.com/v1".to_string(),
                supports_json_mode: true,
                supports_streaming: true,
                supports_vision: is_vision_model,
                supports_reasoning_param: false,
            },
        };
        let base_url = custom_base.unwrap_or_else(|| caps.default_base_url.clone());
        Self {
            kind,
            base_url,
            model: model_str,
            capabilities: caps,
        }
    }

    pub fn chat_completions_endpoint(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum NormalizedProviderError {
    #[error("unauthorized (HTTP 401): check API key")]
    Unauthorized,
    #[error("rate limited (HTTP 429): retry after {retry_after_secs:?}s")]
    RateLimited { retry_after_secs: Option<u64> },
    #[error("request timed out")]
    Timeout,
    #[error("response truncated (finish_reason=length)")]
    Truncated,
    #[error("empty assistant content")]
    EmptyContent,
    #[error("request cancelled by user")]
    Cancelled,
    #[error("provider http error {0}")]
    HttpStatus(u16),
}

impl NormalizedProviderError {
    pub fn from_http_status(status: u16, retry_after_secs: Option<u64>) -> Self {
        match status {
            401 | 403 => Self::Unauthorized,
            429 => Self::RateLimited { retry_after_secs },
            408 | 504 => Self::Timeout,
            other => Self::HttpStatus(other),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SseEvent {
    pub delta_text: String,
    pub finish_reason: Option<String>,
    pub prompt_tokens: Option<u64>,
    pub completion_tokens: Option<u64>,
    pub done: bool,
}

/// Parses an OpenAI-compatible SSE `data: ...` payload chunk (ZK-16).
pub fn parse_sse_chunk(line: &str) -> Result<Option<SseEvent>, NormalizedProviderError> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return Ok(None);
    }
    let payload = match trimmed.strip_prefix("data:") {
        Some(p) => p.trim(),
        None => return Ok(None),
    };
    if payload == "[DONE]" {
        return Ok(Some(SseEvent {
            delta_text: String::new(),
            finish_reason: Some("stop".to_string()),
            prompt_tokens: None,
            completion_tokens: None,
            done: true,
        }));
    }

    let val: serde_json::Value =
        serde_json::from_str(payload).map_err(|_| NormalizedProviderError::EmptyContent)?;
    let choice = val.get("choices").and_then(|c| c.get(0));
    let delta_text = choice
        .and_then(|c| c.get("delta"))
        .and_then(|d| d.get("content"))
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let finish_reason = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(|s| s.as_str())
        .map(String::from);

    if finish_reason.as_deref() == Some("length") {
        return Err(NormalizedProviderError::Truncated);
    }

    let usage = val.get("usage");
    let prompt_tokens = usage
        .and_then(|u| u.get("prompt_tokens"))
        .and_then(|n| n.as_u64());
    let completion_tokens = usage
        .and_then(|u| u.get("completion_tokens"))
        .and_then(|n| n.as_u64());

    Ok(Some(SseEvent {
        delta_text,
        finish_reason,
        prompt_tokens,
        completion_tokens,
        done: false,
    }))
}
