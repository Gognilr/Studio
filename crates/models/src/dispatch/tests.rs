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
        review_units: vec![],
        local_context_sha: "b".repeat(64),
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

#[tokio::test]
async fn window_cache_survives_database_reopen_but_not_changed_material_or_permission() {
    window_cache_case().await;
}

async fn window_cache_case() {
    use sqlx::sqlite::SqliteConnectOptions;
    let dir = std::env::temp_dir().join(format!("studio-window-{}.sqlite", uuid::Uuid::new_v4()));
    let options = SqliteConnectOptions::new()
        .filename(&dir)
        .create_if_missing(true);
    let pool = sqlx::SqlitePool::connect_with(options.clone())
        .await
        .unwrap();
    sqlx::raw_sql("CREATE TABLE projects(id TEXT,archived_at TEXT,active_rev INTEGER,source_sha TEXT);CREATE TABLE revisions(project_id TEXT,rev INTEGER,draft_seq INTEGER,state TEXT);").execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO projects VALUES('fictional-course',NULL,1,?)")
        .bind("a".repeat(64))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO revisions VALUES('fictional-course',1,3,'draft')")
        .execute(&pool)
        .await
        .unwrap();
    let p = fixture().build().unwrap();
    ledger::inspect(&pool, false, &p, Some("accepted-receipt"), false)
        .await
        .unwrap();
    checkpoint::finish(
        &pool,
        "accepted-receipt",
        Some("{\"fictional\":true}"),
        "completed",
        Some(1),
        (Some(120), Some(32)),
        60,
    )
    .await
    .unwrap();
    assert!(checkpoint::finish(
        &pool,
        "accepted-receipt",
        None,
        "error",
        None,
        (None, None),
        1
    )
    .await
    .is_err());
    pool.close().await;
    drop(pool);
    let pool = sqlx::SqlitePool::connect_with(options).await.unwrap();
    let (spent, calls, prior) = ledger::inspect(&pool, false, &p, None, false)
        .await
        .unwrap();
    let prior = prior.unwrap();
    assert_eq!(
        (spent, calls, prior.id.as_str(), prior.held),
        (1, 1, "accepted-receipt", 7)
    );
    assert!(prior.content.unwrap().contains("fictional"));
    // No duplicate reservation on replay of a completed window.
    assert!(
        ledger::inspect(&pool, false, &p, Some("must-not-charge"), true)
            .await
            .unwrap()
            .2
            .is_some()
    );
    let mut f = fixture();
    f.local_context_sha = "c".repeat(64);
    let changed = f.build().unwrap();
    assert!(ledger::inspect(&pool, false, &changed, None, false)
        .await
        .unwrap()
        .2
        .is_none());
    let mut f = fixture();
    f.scope.model = "different-deployment".into();
    f.confirmed_scope_sha = f.scope.compute_scope_sha().unwrap();
    assert_ne!(
        checkpoint::key(&p).unwrap(),
        checkpoint::key(&f.build().unwrap()).unwrap()
    );
    // Even an explicit retry cannot replace an ambiguous attempt.
    ledger::inspect(&pool, false, &changed, Some("cancelled-receipt"), false)
        .await
        .unwrap();
    checkpoint::finish(
        &pool,
        "cancelled-receipt",
        None,
        "cancelled_unknown",
        None,
        (None, None),
        80,
    )
    .await
    .unwrap();
    assert!(
        ledger::inspect(&pool, false, &changed, Some("unapproved"), false)
            .await
            .is_err()
    );
    assert!(
        ledger::inspect(&pool, false, &changed, Some("unknown-retry"), true)
            .await
            .err()
            .unwrap()
            .contains("不会重发")
    );
    let mut known = fixture();
    known.scope.max_calls = 8;
    known.confirmed_scope_sha = known.scope.compute_scope_sha().unwrap();
    known.local_context_sha = "d".repeat(64);
    let known = known.build().unwrap();
    ledger::inspect(&pool, false, &known, Some("invalid-1"), false)
        .await
        .unwrap();
    checkpoint::finish(
        &pool,
        "invalid-1",
        None,
        "response_invalid",
        Some(1),
        (Some(100), Some(20)),
        1,
    )
    .await
    .unwrap();
    assert!(
        ledger::inspect(&pool, false, &known, Some("not-confirmed"), false)
            .await
            .is_err()
    );
    ledger::inspect(&pool, false, &known, Some("invalid-2"), true)
        .await
        .unwrap();
    checkpoint::finish(
        &pool,
        "invalid-2",
        None,
        "response_invalid",
        Some(1),
        (Some(100), Some(20)),
        1,
    )
    .await
    .unwrap();
    assert!(
        ledger::inspect(&pool, false, &known, Some("over-retry-limit"), true)
            .await
            .is_err()
    );
    sqlx::query("UPDATE projects SET archived_at='frozen'")
        .execute(&pool)
        .await
        .unwrap();
    assert!(ledger::inspect(&pool, false, &p, None, false)
        .await
        .is_err());
    pool.close().await;
    drop(pool);
    remove_closed_test_db(&dir).await.unwrap();
}

// SQLx pool close is awaited first. Windows can briefly retain a file handle
// across worker teardown; retry only the specific sharing violation and only
// for a bounded interval. Never hide a persistent lock or another IO error.
async fn remove_closed_test_db(path: &std::path::Path) -> std::io::Result<()> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(500);
    loop {
        match std::fs::remove_file(path) {
            Err(error)
                if cfg!(windows)
                    && error.raw_os_error() == Some(32)
                    && std::time::Instant::now() < deadline =>
            {
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }
            result => return result,
        }
    }
}

#[tokio::test]
async fn window_cache_ten_hot_and_ten_concurrent_independent_databases() {
    for i in 1..=10 {
        window_cache_case().await;
        println!("hot case {i}: passed");
    }
    let mut tasks = Vec::new();
    for i in 1..=10 {
        tasks.push(tokio::spawn(async move {
            window_cache_case().await;
            println!("concurrent case {i}: passed");
        }));
    }
    for task in tasks {
        task.await.unwrap();
    }
}

#[cfg(windows)]
#[tokio::test]
async fn closed_test_db_cleanup_distinguishes_short_and_long_windows_locks() {
    use std::os::windows::fs::OpenOptionsExt;
    let path = std::env::temp_dir().join(format!("studio-lock-{}.sqlite", uuid::Uuid::new_v4()));
    let open_exclusive = || {
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .share_mode(0)
            .open(&path)
            .unwrap()
    };
    let held = open_exclusive();
    let worker = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(60));
        drop(held);
    });
    remove_closed_test_db(&path).await.unwrap();
    worker.join().unwrap();
    assert!(!path.exists());

    let held = open_exclusive();
    let start = std::time::Instant::now();
    let error = remove_closed_test_db(&path).await.unwrap_err();
    assert_eq!(error.raw_os_error(), Some(32));
    assert!(start.elapsed() >= std::time::Duration::from_millis(500));
    assert!(start.elapsed() < std::time::Duration::from_secs(3));
    assert!(path.exists());
    drop(held);
    remove_closed_test_db(&path).await.unwrap();
    assert!(!path.exists());
}

#[test]
fn reviewer_cannot_send_unselected_units_or_invent_quotes_or_retarget_rows() {
    let mut f = fixture();
    f.review_units = vec![review::Unit {
        id: "p0001_u001".into(),
        page: 1,
        narration: "这是一段虚构草稿".into(),
    }];
    assert!(f.clone().build().is_err());
    f.scope.task = format!("course_review:{}", digest(&f.review_units).unwrap());
    f.confirmed_scope_sha = f.scope.compute_scope_sha().unwrap();
    let p = f.clone().build().unwrap();
    assert!(p.body.to_string().contains("这是一段虚构草稿"));
    assert_eq!(p.version(), "studio.critic.v1");
    f.review_units[0].narration += "被替换";
    assert!(f.build().is_err());
    let row = json!({"page":1,"unit_key":"p0001_u001","source_id":"p1_notes","quote":"切勿急冷","issue":"缺少限制","suggestion":"请勿急冷。"});
    assert!(review::verify(&p.input, &json!({"issues":[row]}).to_string()).is_ok());
    for (key, value) in [
        ("unit_key", json!("another")),
        ("page", json!(2)),
        ("source_id", json!("p1_title")),
        ("quote", json!("可以急冷")),
        ("approved", json!(true)),
    ] {
        let mut bad = row.clone();
        bad[key] = value;
        assert!(review::verify(&p.input, &json!({"issues":[bad]}).to_string()).is_err());
    }
}
