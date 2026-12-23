use super::*;
use crate::ScopePagePolicy;
use serde_json::json;
pub(super) fn fixture() -> Prepare {
    let t = [
        "虚构课件".into(),
        "冷却时间为六分钟。".into(),
        "切勿急冷".into(),
    ];
    let ctx = ["虚构学员".into(), "practical".into(), "".into(), "".into()];
    let scope = OutboundScopeRequest {
        source_sha256: "a".repeat(64),
        provider: "qwen".into(),
        base_url: "https://example.invalid/work/v1".into(),
        model: "fictional".into(),
        task: "course_draft".into(),
        context_sha256: digest(&ctx).unwrap(),
        pages: vec![
            ScopePagePolicy {
                page: 1,
                include_text: true,
                include_image: false,
                text_sha256: digest(&t),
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
    };
    Prepare {
        confirmed_scope_sha: scope.compute_scope_sha().unwrap(),
        scope,
        project: "fictional-course".into(),
        revision: 1,
        seq: 3,
        context: ctx,
        selected: vec![Page {
            page: 1,
            text: Some(t),
            image: None,
        }],
        price: Price {
            max_context: 16000,
            input_cents_per_million: 250,
            output_cents_per_million: 1000,
            effective_date: "2025-01-01".into(),
            image_cents_each: None,
        },
    }
}
#[test]
fn binding_cost_and_narrow_body() {
    let p = fixture().build().unwrap();
    assert_eq!(p.worst, 7);
    assert_eq!(
        p.endpoint,
        "https://example.invalid/work/v1/chat/completions"
    );
    let body = p.body.to_string();
    assert!(body.contains("冷却时间"));
    assert!(!body.contains("fictional-course"));
    assert!(!body.contains("https://"));
    assert!(!body.contains("image_url"));
    let mut f = fixture();
    f.context[0] = "different".into();
    assert!(f.build().is_err());
    let mut f = fixture();
    f.selected[0].text.as_mut().unwrap()[0] += "changed";
    assert!(f.build().is_err());
    let mut f = fixture();
    f.price.input_cents_per_million = 0;
    assert!(f.build().is_err());
    let mut f = fixture();
    f.scope.budget_usd_cents = 1;
    f.confirmed_scope_sha = f.scope.compute_scope_sha().unwrap();
    assert!(f.build().is_err());
    assert_ne!(
        super::super::os_key::target("qwen", "https://example.invalid").unwrap(),
        super::super::os_key::target("qwen", "https://example.invalid:8443").unwrap()
    );
}
#[test]
fn rejects_invented_unselected_and_extra_fields() {
    let p = fixture().build().unwrap();
    let row = json!({"page":1,"source":"body","quote":"六分钟","outline":"时间","narration":"冷却六分钟。","visual_note":""});
    let assess = |r: serde_json::Value| p.suggestions(&json!({"pages":[r]}).to_string());
    assert!(assess(row.clone()).is_ok());
    for (k, v) in [
        ("page", json!(2)),
        ("quote", json!("六十分钟")),
        ("source", json!("notes")),
        ("approved", json!(true)),
        ("visual_note", json!("图中所示")),
    ] {
        let mut r = row.clone();
        r[k] = v;
        assert!(assess(r).is_err());
    }
}
#[test]
fn checked_image_requires_exact_preview_and_known_price() {
    let mut f = fixture();
    let fake = b"\x89PNG\r\n\x1a\nfixture";
    f.selected[0].image = Some(format!("data:image/png;base64,{}", STANDARD.encode(fake)));
    f.scope.pages[0].include_image = true;
    f.scope.pages[0].image_sha256 = Some(hash(fake));
    f.confirmed_scope_sha = f.scope.compute_scope_sha().unwrap();
    assert!(f.clone().build().is_err());
    f.price.image_cents_each = Some(3);
    assert_eq!(f.clone().build().unwrap().worst, 10);
    f.selected[0].image = Some("data:image/png;base64,b29wcw==".into());
    assert!(f.build().is_err());
}
#[tokio::test]
async fn reservation_is_atomic_across_restarts_and_revisions() {
    let pool = sqlx::sqlite::SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    sqlx::raw_sql("CREATE TABLE projects(id TEXT,archived_at TEXT,active_rev INTEGER,source_sha TEXT);CREATE TABLE revisions(project_id TEXT,rev INTEGER,draft_seq INTEGER,state TEXT);")
        .execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO projects VALUES('fictional-course',NULL,1,?)")
        .bind("a".repeat(64))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO revisions VALUES('fictional-course',1,3,'draft')")
        .execute(&pool)
        .await
        .unwrap();
    let mut f = fixture();
    f.scope.max_calls = 1;
    f.confirmed_scope_sha = f.scope.compute_scope_sha().unwrap();
    let p = f.build().unwrap();
    assert!(ledger::budget(&pool, true, &p, None).await.is_err());
    assert_eq!(
        ledger::budget(&pool, false, &p, None).await.unwrap(),
        (0, 0)
    );
    let (a, b) = tokio::join!(
        ledger::budget(&pool, false, &p, Some("request-A")),
        ledger::budget(&pool, false, &p, Some("request-B"))
    );
    assert_ne!(a.is_ok(), b.is_ok());
    assert!(ledger::budget(&pool, false, &p, None).await.is_err());
    sqlx::query("UPDATE revisions SET draft_seq=4")
        .execute(&pool)
        .await
        .unwrap();
    assert!(ledger::budget(&pool, false, &p, Some("stale"))
        .await
        .unwrap_err()
        .contains("版本"));
}
