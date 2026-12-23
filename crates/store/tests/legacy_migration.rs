//! ZK-25 G3: real SQLite persistence, completely synthetic 19/155 and 28/190
//! legacy directory structures. No actual PPT, video, speaker or profile data.
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use studio_domain::sha256_hex;
use studio_store::{legacy::scan_legacy_project, StudioStore};
use tempfile::tempdir;

fn write_json(root: &Path, name: &str, v: &Value) {
    let p = root.join(name);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, serde_json::to_vec(v).unwrap()).unwrap();
}
fn manifest_name(v3: bool) -> &'static str {
    if v3 {
        "v3_course_plan.json"
    } else {
        "course.json"
    }
}
fn generate(root: &Path, pages: u32, total: usize, v3: bool) {
    fs::create_dir_all(root.join("source")).unwrap();
    // Deliberately not an executable or real PPT. Legacy scanning only hashes
    // the fixed source bytes; a later native PPT rebind must parse real content.
    let source = format!("SYNTHETIC-PPT-FINGERPRINT-{pages}-{total}");
    fs::write(root.join("source/training.pptx"), source.as_bytes()).unwrap();
    let ppt = sha256_hex(source.as_bytes());
    let chunks=(1..=pages).map(|page|json!({"id":format!("k{page:03}"),"page":page,"text":format!("第{page}页合成要点")})).collect::<Vec<_>>();
    let mut units = Vec::new();
    for page in 1..=pages {
        let count = total / pages as usize + usize::from(page as usize <= total % pages as usize);
        for i in 0..count {
            let chapter = 1 + (page - 1) * 3 / pages;
            let text = format!("第{page}页第{}段合成说明，不包含任何真实历史课程。", i + 1);
            units.push(json!({
                "id":format!("p{page:03}-u{i:03}"),"page":page,"chapter":chapter,
                "kind":"lecture","narration":text,"tts_input":text,
                "core_ids":[format!("k{page:03}")],"reference":"neutral",
                "speed":0.98,"temperature":0.85,"seed":42,"pause_after":0.35,
                "thinking_seconds":0
            }));
        }
    }
    assert_eq!(units.len(), total);
    let mut manifest = json!({
        "title":format!("合成历史课程 {pages}/{total}"),"audience":"合成测试",
        "source_sha256":ppt,"page_count":pages,"profile":"../../DO_NOT_READ_OR_EXECUTE.json",
        "chapters":[{"id":1,"title":"合成第一章"},{"id":2,"title":"合成第二章"},{"id":3,"title":"合成第三章"}],
        "core_items":chunks,"units":units,"critical_phrases":[],"protected_terms":[]
    });
    if v3 {
        manifest["schema_version"] = json!(3);
    }
    write_json(root, manifest_name(v3), &manifest);
    write_json(
        root,
        "inventory.json",
        &json!({"review_binding":1,"page_count":pages,"source_sha256":ppt}),
    );
    // Deliberately unbound claim; must never become new human approval.
    write_json(
        root,
        "report/content_review.json",
        &json!({"status":"PASSED","source_sha256":ppt}),
    );
}
fn old_files(root: &Path, v3: bool) -> BTreeMap<String, String> {
    [
        manifest_name(v3),
        "inventory.json",
        "source/training.pptx",
        "report/content_review.json",
    ]
    .into_iter()
    .map(|name| {
        (
            name.to_owned(),
            sha256_hex(&fs::read(root.join(name)).unwrap()),
        )
    })
    .collect()
}
async fn close(store: StudioStore) {
    store.pool().close().await;
    drop(store);
}
async fn scenario(pages: u32, total: usize, v3: bool) {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let old = root.join("old-original");
    let twin = root.join("identical-old");
    let db = root.join("app-db");
    fs::create_dir(&old).unwrap();
    fs::create_dir(&twin).unwrap();
    fs::create_dir(&db).unwrap();
    generate(&old, pages, total, v3);
    generate(&twin, pages, total, v3);
    let original_hashes = old_files(&old, v3);
    let twin_hashes = old_files(&twin, v3);
    assert_eq!(original_hashes, twin_hashes);
    let initial = scan_legacy_project(&old).unwrap();
    assert!(initial.inspection.can_fork);
    assert_eq!(initial.inspection.page_count, pages);
    assert_eq!(initial.inspection.unit_count, total);
    assert!(!initial.inspection.review_bound);
    assert_eq!(initial.inspection.receipt_state, "unbound");
    let source = initial.inspection.source_sha256.clone().unwrap();
    let original_ppt = initial.inspection.pptx_sha256.clone().unwrap();
    let originals = initial
        .units
        .iter()
        .map(|u| u.narration.clone())
        .collect::<Vec<_>>();
    let store = StudioStore::open(&db).await.unwrap().store;
    assert!(store
        .import_legacy_copy(&old, &"f".repeat(64))
        .await
        .is_err());
    assert!(store.list_legacy_copies().await.unwrap().is_empty());
    let copy = store.import_legacy_copy(&old, &source).await.unwrap();
    assert_eq!(copy.format, if v3 { "legacy_v3" } else { "legacy_course" });
    assert_eq!(copy.status, "imported_read_only_copy");
    assert!(copy.can_fork);
    assert_eq!(copy.page_count, pages);
    assert_eq!(copy.unit_count, total);
    assert_eq!(copy.pptx_sha256.as_deref(), Some(original_ppt.as_str()));
    assert_eq!(copy.receipt_state, "unbound");
    assert!(store.list_projects(false).await.unwrap().is_empty());
    // Same normalized source directory content, different source directory.
    let duplicate = store.import_legacy_copy(&twin, &source).await.unwrap();
    assert_eq!(duplicate.project_id, copy.project_id);
    assert_eq!(store.list_legacy_copies().await.unwrap().len(), 1);
    assert_eq!(old_files(&old, v3), original_hashes);
    assert_eq!(old_files(&twin, v3), twin_hashes);
    // A changed file after preflight must not add a new stored copy.
    write_json(
        &twin,
        "report/content_review.json",
        &json!({"status":"PASSED","note":"post-scan tamper"}),
    );
    assert!(store.import_legacy_copy(&twin, &source).await.is_err());
    assert_eq!(store.list_legacy_copies().await.unwrap().len(), 1);
    let snapshot_blob: Vec<u8> =
        sqlx::query_scalar("SELECT snapshot_json FROM legacy_course_copies WHERE id=?")
            .bind(&copy.project_id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    let raw = String::from_utf8(snapshot_blob.clone()).unwrap();
    assert!(!raw.contains("DO_NOT_READ_OR_EXECUTE"));
    assert!(!raw.contains("old-original"));
    close(store).await;
    // Prove independently persisted DB reading, not rereading the source.
    let moved = root.join("moved-old");
    fs::rename(&old, &moved).unwrap();
    assert!(!old.exists());
    let reopened = StudioStore::open(&db).await.unwrap().store;
    let opened = reopened.open_legacy_copy(&copy.project_id).await.unwrap();
    assert_eq!(opened.summary.source_sha256, source);
    assert_eq!(
        opened
            .units
            .iter()
            .map(|u| u.narration.clone())
            .collect::<Vec<_>>(),
        originals
    );
    assert_eq!(reopened.list_legacy_copies().await.unwrap().len(), 1);
    assert!(reopened
        .fork_legacy_copy(&copy.project_id, &"e".repeat(64))
        .await
        .is_err());
    assert!(reopened.list_projects(false).await.unwrap().is_empty());
    let fork = reopened
        .fork_legacy_copy(&copy.project_id, &source)
        .await
        .unwrap();
    assert_ne!(fork.id, copy.project_id);
    assert_eq!(fork.active_rev, 1);
    assert_eq!(fork.source_sha, original_ppt);
    let (mut draft, seq) = reopened.load_verified_draft(&fork.id, 1).await.unwrap();
    assert_eq!(seq, 1);
    assert_eq!(draft.page_count, pages);
    assert_eq!(draft.units.len(), total);
    assert_eq!(
        draft
            .units
            .iter()
            .map(|u| u.narration.clone())
            .collect::<Vec<_>>(),
        originals
    );
    let edited = total / 2;
    draft.units[edited].narration = "仅修改新编辑工程中的一段。".into();
    assert_eq!(
        reopened.save_draft(&fork.id, 1, seq, &draft).await.unwrap(),
        2
    );
    let (saved, seq) = reopened.load_verified_draft(&fork.id, 1).await.unwrap();
    assert_eq!(seq, 2);
    assert_eq!(saved.units[edited].narration, "仅修改新编辑工程中的一段。");
    for (i, u) in saved.units.iter().enumerate() {
        if i != edited {
            assert_eq!(u.narration, originals[i]);
        }
    }
    // No source modification, no changes to stored immutable snapshot.
    assert_eq!(old_files(&moved, v3), original_hashes);
    assert_eq!(
        reopened
            .open_legacy_copy(&copy.project_id)
            .await
            .unwrap()
            .units
            .iter()
            .map(|u| u.narration.clone())
            .collect::<Vec<_>>(),
        originals
    );
    let blob_after: Vec<u8> =
        sqlx::query_scalar("SELECT snapshot_json FROM legacy_course_copies WHERE id=?")
            .bind(&copy.project_id)
            .fetch_one(reopened.pool())
            .await
            .unwrap();
    assert_eq!(blob_after, snapshot_blob);
    // SQL blob corruption is not equivalent to a trusted mutable legacy draft.
    let mut value: Value = serde_json::from_slice(&blob_after).unwrap();
    value["units"][0]["narration"] = json!("篡改SQL副本");
    sqlx::query("UPDATE legacy_course_copies SET snapshot_json=? WHERE id=?")
        .bind(serde_json::to_vec(&value).unwrap())
        .bind(&copy.project_id)
        .execute(reopened.pool())
        .await
        .unwrap();
    assert!(reopened.open_legacy_copy(&copy.project_id).await.is_err());
    assert!(reopened
        .fork_legacy_copy(&copy.project_id, &source)
        .await
        .is_err());
    assert_eq!(reopened.list_projects(false).await.unwrap().len(), 1);
    assert_eq!(old_files(&moved, v3), original_hashes);
    close(reopened).await;
}
#[tokio::test]
async fn general_19_pages_155_units_persist_reopen_dedupe_and_fork() {
    scenario(19, 155, false).await;
}
#[tokio::test]
async fn v3_28_pages_190_units_persist_reopen_dedupe_and_fork() {
    scenario(28, 190, true).await;
}

#[tokio::test]
async fn non_lossless_presenter_legacy_can_be_copied_but_never_forked() {
    let temp = tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let old: PathBuf = root.join("unsupported");
    let db = root.join("app-db");
    fs::create_dir(&old).unwrap();
    fs::create_dir(&db).unwrap();
    generate(&old, 19, 155, false);
    let mut manifest: Value =
        serde_json::from_slice(&fs::read(old.join("course.json")).unwrap()).unwrap();
    manifest["units"][0]["presenter"] =
        json!({"file":"../../DO_NOT_READ_PERSONAL_VIDEO.mp4","verified_sync":true});
    write_json(&old, "course.json", &manifest);
    let hashes = old_files(&old, false);
    let scan = scan_legacy_project(&old).unwrap();
    assert!(!scan.inspection.can_fork);
    assert!(scan.draft.is_none());
    let source = scan.inspection.source_sha256.unwrap();
    let store = StudioStore::open(&db).await.unwrap().store;
    let copy = store.import_legacy_copy(&old, &source).await.unwrap();
    assert!(!copy.can_fork);
    assert_eq!(copy.unit_count, 155);
    let open = store.open_legacy_copy(&copy.project_id).await.unwrap();
    assert_eq!(open.units.len(), 155);
    assert!(store
        .fork_legacy_copy(&copy.project_id, &source)
        .await
        .is_err());
    assert!(store.list_projects(false).await.unwrap().is_empty());
    assert_eq!(old_files(&old, false), hashes);
    close(store).await;
}
