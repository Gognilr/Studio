//! Optional fixed-text capability probe. A renderer cannot provide any prompt, document or image.
use super::{digest, hash, Page, Prepare, Prepared, Price};
use crate::{OutboundScopeRequest, ScopePagePolicy};
use serde::Deserialize;
use serde_json::json;
pub const TASK: &str = "studio_fixed_probe_v1";
pub const TEXT: &str = "Reply with exactly STUDIO_OK.";
pub const OUTPUT: u64 = 16;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub project: String,
    pub revision: u32,
    pub seq: u32,
    pub source_sha: String,
    pub provider: String,
    pub base_url: String,
    pub model: String,
    pub budget_usd_cents: u64,
    pub max_calls: u32,
    pub price: Price,
}
impl Probe {
    pub fn prepare(self, nonce: &str) -> Result<Prepared, &'static str> {
        if uuid::Uuid::parse_str(nonce).is_err() {
            return Err("测试编号无效。");
        }
        let text = [String::new(), TEXT.to_owned(), String::new()];
        let context = std::array::from_fn(|_| String::new());
        // Validate endpoint/provider/rates/budget with the same canonical scope policy as actual work.
        let s = OutboundScopeRequest {
            provider: self.provider,
            base_url: self.base_url,
            model: self.model,
            source_sha256: self.source_sha,
            task: TASK.into(),
            context_sha256: digest(&context).ok_or("固定文本摘要失败。")?,
            pages: vec![ScopePagePolicy {
                page: 1,
                include_text: true,
                include_image: false,
                text_sha256: digest(&text),
                image_sha256: None,
            }],
            max_calls: self.max_calls,
            max_retries: 0,
            budget_usd_cents: self.budget_usd_cents,
        };
        let scope_sha = s
            .compute_scope_sha()
            .map_err(|_| "端点、预算或项目无效。")?;
        if self.project.is_empty()
            || self.project.len() > 64
            || self.revision == 0
            || self.seq == 0
            || s.model.len() > 160
            || s.base_url.len() > 1024
        {
            return Err("请先保存当前项目，并检查服务端点和模型名称。");
        }
        self.price.validate()?;
        let worst = self
            .price
            .cost(self.price.max_context, OUTPUT, 0)
            .ok_or("费率无效。")?;
        if worst > s.budget_usd_cents {
            return Err("本次保守预留超过课程预算，不发送。");
        }
        let base = s.base_url.trim_end_matches('/');
        let endpoint = if base.ends_with("/chat/completions") {
            base.to_owned()
        } else {
            format!("{base}/chat/completions")
        };
        // Intentionally only the model name and this constant can enter a probe's network payload.
        let body = json!({"model":s.model,"max_tokens":OUTPUT,"stream":false,"messages":[{"role":"user","content":TEXT}]});
        let input = Prepare {
            scope: s,
            confirmed_scope_sha: scope_sha,
            project: self.project,
            revision: self.revision,
            seq: self.seq,
            context,
            selected: vec![Page {
                page: 1,
                text: Some(text),
                image: None,
            }],
            local_context_sha: hash(nonce.as_bytes()),
            review_units: vec![],
            price: self.price,
        };
        Ok(Prepared {
            input,
            body,
            worst,
            images: 0,
            endpoint,
        })
    }
}
pub fn verify(body: &str) -> Result<(), &'static str> {
    if body.trim() == "STUDIO_OK" {
        Ok(())
    } else {
        Err("服务已响应，但未返回固定测试标记。没有写入讲稿或保存返回文本。")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    fn input() -> Value {
        json!({"project":"private-project","revision":1,"seq":2,"source_sha":"c".repeat(64),"provider":"deepseek","base_url":"https://model.example/v1","model":"example","budget_usd_cents":10,"max_calls":2,
 "price":{"max_context":2048,"input_cents_per_million":50,"output_cents_per_million":80,"effective_date":"2025-01-01","image_cents_each":null}})
    }
    #[test]
    fn native_fixed_payload_excludes_local_bindings_and_cannot_accept_private_text() {
        let mut raw = input();
        let n = "b9237e03-9857-4337-ad1e-1c845da45e47";
        let p = serde_json::from_value::<Probe>(raw.clone())
            .unwrap()
            .prepare(n)
            .unwrap();
        assert_eq!(
            p.body,
            json!({"model":"example","max_tokens":16,"stream":false,"messages":[{"role":"user","content":"Reply with exactly STUDIO_OK."}]})
        );
        assert_eq!(p.worst, 1);
        assert_eq!(p.images, 0);
        assert_eq!(p.input.scope.max_retries, 0);
        raw["text"] = json!("private");
        assert!(serde_json::from_value::<Probe>(raw).is_err());
        assert!(verify(" STUDIO_OK\n").is_ok());
        assert!(verify("some private unexpected response").is_err());
    }
    #[test]
    fn invalid_scope_url_and_budget_do_not_produce_a_ticket() {
        for (k, v) in [
            ("base_url", json!("http://example.com")),
            ("budget_usd_cents", json!(0)),
            ("revision", json!(0)),
        ] {
            let mut raw = input();
            raw[k] = v;
            assert!(serde_json::from_value::<Probe>(raw)
                .unwrap()
                .prepare("30d46d80-25d1-4912-a2c9-be60a1b73567")
                .is_err());
        }
    }
}
