use studio_models::{
    parse_sse_chunk, BudgetError, BudgetLedger, CostEstimate, CredentialError, CredentialVault,
    NormalizedProviderError, OutboundScopeRequest, ProviderAdapter, ProviderKind, ScopeError,
    ScopePagePolicy, UsageRecord,
};

#[test]
fn credential_vault_unbinds_on_host_change_and_blocks_offline_probe() {
    let mut vault = CredentialVault::default();
    assert!(matches!(
        vault.store_key("ds", "http://api.deepseek.com/v1", "sk-secret1234"),
        Err(CredentialError::InsecureUrl(_))
    ));

    let rec = vault
        .store_key("ds", "https://api.deepseek.com/v1", "sk-secret1234")
        .unwrap();
    assert_eq!(rec.masked_hint, "****1234");
    assert!(vault
        .verify_host_binding("ds", "https://api.deepseek.com/v1")
        .is_ok());

    // Changing host unbinds credential
    assert!(matches!(
        vault.verify_host_binding("ds", "https://evil.example.com/v1"),
        Err(CredentialError::UnboundForHost(_))
    ));

    vault.set_offline_mode(true);
    assert!(matches!(
        vault.verify_host_binding("ds", "https://api.deepseek.com/v1"),
        Err(CredentialError::OfflineModeForbidden)
    ));
    assert!(
        !CredentialVault::redact_log_line("Authorization: Bearer sk-123456").contains("sk-123456")
    );
}

#[test]
fn scope_sha_invalidates_on_any_mutation_and_budget_rejects_unknown_as_zero() {
    let mut req = OutboundScopeRequest {
        provider: "deepseek".into(),
        model: "deepseek-chat".into(),
        task: "outline".into(),
        pages: vec![ScopePagePolicy {
            page: 1,
            include_text: true,
            include_image: false,
        }],
        glossary_terms: vec!["MCP".into()],
        max_calls: 5,
        max_retries: 0,
        budget_usd_cents: 100,
    };
    let grant = req.authorize().unwrap();
    assert!(req.verify_grant(&grant).is_ok());

    // Enabling image on page 1 mutates scope_sha and invalidates grant
    req.pages[0].include_image = true;
    assert!(matches!(
        req.verify_grant(&grant),
        Err(ScopeError::ScopeChanged { .. })
    ));

    let mut ledger = BudgetLedger::new(100, 2);
    assert!(matches!(
        ledger.reserve(
            "r1",
            &CostEstimate {
                worst_case_cents: None
            }
        ),
        Err(BudgetError::UnknownPricingNotZero)
    ));
    let res = ledger
        .reserve(
            "r1",
            &CostEstimate {
                worst_case_cents: Some(60),
            },
        )
        .unwrap();
    // Cannot dispatch second call while r1 is ambiguous in-flight
    assert!(matches!(
        ledger.reserve(
            "r2",
            &CostEstimate {
                worst_case_cents: Some(20)
            }
        ),
        Err(BudgetError::AmbiguousInFlight(_))
    ));
    // Settle with unknown actual cost keeps worst-case conservative spend
    ledger.settle(
        res,
        &UsageRecord {
            request_id: "r1".into(),
            prompt_tokens: 100,
            completion_tokens: 50,
            actual_cents: None,
        },
    );
    assert_eq!(ledger.unknown_cost_events, 1);
    assert_eq!(ledger.spent_cents, 60);
    assert!(matches!(
        ledger.reserve(
            "r2",
            &CostEstimate {
                worst_case_cents: Some(50)
            }
        ),
        Err(BudgetError::BudgetExceeded { .. })
    ));
}

#[test]
fn provider_capabilities_and_sse_parsing() {
    let ds = ProviderAdapter::for_provider(ProviderKind::DeepSeek, "deepseek-chat", None);
    assert_eq!(
        ds.chat_completions_endpoint(),
        "https://api.deepseek.com/v1/chat/completions"
    );
    assert!(!ds.capabilities.supports_vision);

    let qwen_vl = ProviderAdapter::for_provider(ProviderKind::Qwen, "qwen-vl-max", None);
    assert!(qwen_vl.capabilities.supports_vision);

    let chunk = r#"data: {"choices":[{"delta":{"content":"你好"},"finish_reason":null}]}"#;
    let ev = parse_sse_chunk(chunk).unwrap().unwrap();
    assert_eq!(ev.delta_text, "你好");

    let trunc = r#"data: {"choices":[{"delta":{},"finish_reason":"length"}]}"#;
    assert_eq!(
        parse_sse_chunk(trunc),
        Err(NormalizedProviderError::Truncated)
    );
    assert_eq!(
        NormalizedProviderError::from_http_status(429, Some(30)),
        NormalizedProviderError::RateLimited {
            retry_after_secs: Some(30)
        }
    );
}
