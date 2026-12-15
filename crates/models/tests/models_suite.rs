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
        Err(CredentialError::InsecureUrl)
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
        source_sha256: "a".repeat(64),
        provider: "deepseek".into(),
        base_url: "https://api.deepseek.com/v1".into(),
        model: "deepseek-chat".into(),
        task: "outline".into(),
        pages: vec![ScopePagePolicy {
            page: 1,
            include_text: true,
            include_image: false,
            text_sha256: Some("c".repeat(64)),
            image_sha256: None,
        }],
        context_sha256: "b".repeat(64),
        max_calls: 5,
        max_retries: 0,
        budget_usd_cents: 100,
    };
    let grant = req.authorize().unwrap();
    assert!(req.verify_grant(&grant).is_ok());

    // Enabling image on page 1 mutates scope_sha and invalidates grant
    req.pages[0].include_image = true;
    req.pages[0].image_sha256 = Some("d".repeat(64));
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
    ledger
        .settle(
            res,
            &UsageRecord {
                request_id: "r1".into(),
                prompt_tokens: 100,
                completion_tokens: 50,
                actual_cents: None,
            },
        )
        .unwrap();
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

fn scope_fixture() -> OutboundScopeRequest {
    OutboundScopeRequest {
        source_sha256: "a".repeat(64),
        provider: "deepseek".into(),
        base_url: "https://model.example:444/v1".into(),
        model: "模型-A".into(),
        task: "course_draft".into(),
        context_sha256: "b".repeat(64),
        pages: vec![
            ScopePagePolicy {
                page: 1,
                include_text: true,
                include_image: false,
                text_sha256: Some("c".repeat(64)),
                image_sha256: None,
            },
            ScopePagePolicy {
                page: 2,
                include_text: false,
                include_image: false,
                text_sha256: None,
                image_sha256: None,
            },
        ],
        max_calls: 2,
        max_retries: 1,
        budget_usd_cents: 200,
    }
}

#[test]
fn local_scope_is_bound_to_content_context_and_exact_service() {
    let req = scope_fixture();
    let grant = req.authorize().unwrap();
    // Shared golden vector with the WebView, including UTF-8 and excluded-page nulls.
    assert_eq!(
        grant.scope_sha,
        "2d9e6111830e5d43a0bbaf032cb85d742404872e1de5678079505c3ca66d0b62"
    );
    assert!(grant.preview_only);
    let mutations: &[fn(&mut OutboundScopeRequest)] = &[
        |r| r.source_sha256 = "e".repeat(64),
        |r| r.provider = "openai_compatible".into(),
        |r| r.base_url = "https://model.example:444/v2".into(),
        |r| r.model = "模型-B".into(),
        |r| r.context_sha256 = "f".repeat(64),
        |r| r.pages[0].text_sha256 = Some("0".repeat(64)),
        |r| r.budget_usd_cents += 1,
        |r| r.max_calls += 1,
        |r| r.max_retries -= 1,
    ];
    for mutate in mutations {
        let mut changed = req.clone();
        mutate(&mut changed);
        assert!(matches!(
            changed.verify_grant(&grant),
            Err(ScopeError::ScopeChanged { .. })
        ));
    }
    let mut forged = grant.clone();
    forged.model = "other".into();
    assert!(req.verify_grant(&forged).is_err());
    let mut revoked = grant;
    revoked.revoked = true;
    assert!(matches!(
        req.verify_grant(&revoked),
        Err(ScopeError::Revoked)
    ));
}

#[test]
fn unbound_stale_or_invalid_previews_are_never_authorized() {
    let req = scope_fixture();
    let invalid: &[fn(&mut OutboundScopeRequest)] = &[
        |r| r.source_sha256.clear(),
        |r| r.context_sha256 = "z".repeat(64),
        |r| r.provider = "local_notes".into(),
        |r| r.model = " ".into(),
        |r| r.pages[0].text_sha256 = None,
        |r| r.pages[1].image_sha256 = Some("1".repeat(64)),
        |r| r.pages[1].include_image = true,
        |r| r.pages[1].page = 1,
        |r| r.pages.clear(),
        |r| r.budget_usd_cents = 0,
        |r| r.max_calls = 0,
        |r| r.max_calls = 101,
        |r| r.max_retries = 2,
    ];
    for mutate in invalid {
        let mut changed = req.clone();
        mutate(&mut changed);
        assert!(changed.authorize().is_err());
    }
    for url in [
        "http://model.example",
        "https://m:1@other.example/v1",
        "https://model.example/v1?x=1",
        "https://model.example/#secret",
        "https://model.example:99999",
        "https:///model.example",
    ] {
        let mut bad = req.clone();
        bad.base_url = url.into();
        assert!(bad.authorize().is_err());
        assert!(CredentialVault::extract_https_host(url).is_err());
    }
    let mut wire = serde_json::to_value(&req).unwrap();
    wire["undisclosed_payload"] = "unexpected".into();
    assert!(serde_json::from_value::<OutboundScopeRequest>(wire).is_err());
}

#[test]
fn budget_rejects_wrong_replayed_or_overflowed_receipts_without_releasing_reservation() {
    let mut ledger = BudgetLedger::new(100, 3);
    let est = CostEstimate {
        worst_case_cents: Some(90),
    };
    let reserved = ledger.reserve("a", &est).unwrap();
    let mut usage = UsageRecord {
        request_id: "b".into(),
        prompt_tokens: 1,
        completion_tokens: 1,
        actual_cents: Some(30),
    };
    assert!(ledger.settle(reserved, &usage).is_err());
    usage.request_id = "a".into();
    assert!(ledger.settle(reserved - 1, &usage).is_err());
    assert_eq!(ledger.reserved_cents, 90);
    assert!(ledger.reserve("b", &est).is_err());
    ledger.settle(reserved, &usage).unwrap();
    assert!(ledger.settle(reserved, &usage).is_err());
    assert_eq!(ledger.spent_cents, 30);
    assert!(ledger
        .reserve(
            "b",
            &CostEstimate {
                worst_case_cents: Some(u64::MAX)
            }
        )
        .is_err());
    assert_eq!(ledger.calls_used, 1);
    assert_eq!(ledger.reserved_cents, 0);
}

#[test]
fn short_or_unicode_secrets_do_not_leak_or_panic_in_masked_hints() {
    let mut vault = CredentialVault::default();
    for synthetic in ["abcd", "测试值"] {
        let rec = vault
            .store_key("ds", "https://model.example/v1", synthetic)
            .unwrap();
        assert!(!rec.masked_hint.contains(synthetic));
    }
    let error =
        CredentialVault::extract_https_host("https://model.example?token=CANARY").unwrap_err();
    assert!(!error.to_string().contains("CANARY"));
}
