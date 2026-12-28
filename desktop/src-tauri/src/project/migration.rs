//! Rebind a missing immutable PPTX without recreating a lesson, and fork a verified
//! revision without carrying a human approval or touching the old export folder.
use super::*;
use crate::{decode_base64_std, delivery, render_office, AppState};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc,
};
use tauri::State;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Rebind {
    file_name: String,
    bytes_base64: String,
    expected_source_sha256: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ForkBody {}
static COUNTER: AtomicU64 = AtomicU64::new(1);
fn clean_workspace(w: Option<Workspace>, draft: &DraftCourse) -> Workspace {
    let mut w = w.unwrap_or(Workspace {
        speaker_id: None,
        speaker_rev: None,
        source_slug: None,
        slide_images: BTreeMap::new(),
        last_unit: draft.units.first().map(|u| u.id.clone()),
        last_step: "script".into(),
        teaching_style: "practical".into(),
        reviewed_ids: vec![],
        review_bindings: BTreeMap::new(),
        model_sources: BTreeMap::new(),
        annotations: vec![],
    });
    w.reviewed_ids.clear();
    w.review_bindings.clear();
    w.speaker_id = None;
    w.speaker_rev = None;
    w.last_step = "script".into();
    w
}
fn err<T>(msg: &str) -> IpcResponse<T> {
    IpcResponse::failure("PROJECT_RECOVERY_REFUSED", msg, false, None)
}
fn scoped<T>(id: &str, r: u32, s: u32, body: T) -> IpcRequest<T> {
    IpcRequest {
        v: IPC_PROTOCOL_VERSION,
        request_id: "native-recovery".into(),
        project_id: Some(id.into()),
        base_revision: Some(r),
        draft_seq: Some(s),
        body,
    }
}
async fn finish(
    store: &StudioStore,
    id: &str,
    r: u32,
    s: u32,
    w: Workspace,
) -> IpcResponse<Opened> {
    match save_workspace(store, scoped(id, r, s, w)).await {
        IpcResponse::Ok { .. } => match open(store, scoped(id, r, s, OpenBody {})).await {
            ok @ IpcResponse::Ok {
                revision: Some(rev),
                draft_seq: Some(seq),
                ..
            } if rev == r && seq == s => ok,
            _ => err("打开期间版本再度变化。请重新从项目库打开。"),
        },
        IpcResponse::Err { error, .. } => IpcResponse::Err { ok: false, error },
    }
}
#[tauri::command]
pub(crate) async fn project_fork_revision(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<ForkBody>,
) -> Result<IpcResponse<Opened>, String> {
    Ok(fork(&state.store, req).await)
}
pub(super) async fn fork(store: &StudioStore, req: IpcRequest<ForkBody>) -> IpcResponse<Opened> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return delivery::stale();
    };
    let (draft, seq) = match store.load_verified_draft(id, r).await {
        Ok(v) => v,
        Err(e) => return error(e),
    };
    if seq != s {
        return delivery::stale();
    }
    let Some(original) = load_workspace(store, id, r, s, &draft) else {
        return err("当前编排记录缺失或损坏，未创建副本。");
    };
    let w = clean_workspace(Some(original), &draft);
    if let Err(e) = images::verify_workspace(store.data_root(), &w, &draft, None) {
        return err(&e);
    }
    let mut project = match store.list_projects(false).await {
        Ok(list) => match list.into_iter().find(|p| p.id == id && p.active_rev == r) {
            Some(p) => p,
            None => return delivery::stale(),
        },
        Err(e) => return error(e),
    };
    if project.source_sha != draft.source_sha256
        || !studio_domain::validate::repairable_draft(&draft)
    {
        return err("草稿来源不一致，未切换版本。");
    }
    let last_unit = w.last_unit.clone();
    let mut ready = None;
    let prepare = |rev, dir: &Path, now: &str| {
        images::verify_workspace(store.data_root(), &w, &draft, None)
            .map_err(std::io::Error::other)?;
        let deck = restore_deck(store.data_root(), &w, &draft)
            .ok_or_else(|| std::io::Error::other("课件快照不完整，未切换版本。"))?;
        let bytes = serde_json::to_vec(&WorkspaceFile {
            project_id: id.into(),
            revision: rev,
            seq: 1,
            draft_sha: sha256_hex(&serde_json::to_vec(&draft)?),
            workspace: w.clone(),
        })?;
        if bytes.len() as u64 > MAX_WORKSPACE {
            return Err(std::io::Error::other("编排过大").into());
        }
        let dir = revision_dir(store, id, rev)
            .filter(|p| dir.canonicalize().ok().as_ref() == Some(p))
            .ok_or_else(|| std::io::Error::other("副本目录无效"))?;
        atomic_write(&dir.join("editor.seq1.json"), &bytes)?;
        if bounded_read(&dir, "editor.seq1.json", MAX_WORKSPACE).as_deref()
            != Some(bytes.as_slice())
        {
            return Err(std::io::Error::other("副本编排写入复验失败").into());
        }
        project.active_rev = rev;
        project.updated_at = now.to_owned();
        project.last_step = w.last_step.clone();
        project.last_unit = w.last_unit.clone();
        ready = Some(Opened {
            project,
            draft,
            read_only: false,
            workspace_recovery: false,
            workspace: Some(w),
            deck: Some(deck),
        });
        Ok(())
    };
    let new_rev = match store
        .fork_current_with(id, r, s, Some(("script", last_unit.as_deref())), prepare)
        .await
    {
        Ok(v) => v,
        Err(e) => return error(e),
    };
    // All fallible validation and response construction happened before the commit.
    IpcResponse::success(
        ready.expect("prepared before commit"),
        Some(new_rev),
        Some(1),
    )
}
#[tauri::command]
pub(crate) async fn project_rebind_source(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<Rebind>,
) -> Result<IpcResponse<Opened>, String> {
    Ok(rebind(&state.store, req, render_office).await)
}
pub(super) async fn rebind(
    store: &StudioStore,
    req: IpcRequest<Rebind>,
    office: impl FnOnce(&Path, &ParsedDeckResult) + Send + 'static,
) -> IpcResponse<Opened> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return delivery::stale();
    };
    let id = id.to_owned();
    let b = req.body;
    if (b.bytes_base64.len() as u64) > ((200 * MIB).div_ceil(3) * 4)
        || b.file_name.contains(['\\', '/'])
        || !b.file_name.to_ascii_lowercase().ends_with(".pptx")
    {
        return err("只接受手动选取、最多 200 MiB 的原始 .pptx 课件。");
    }
    if store.is_editable_revision(&id, r).await.ok() != Some(true) {
        return err("当前版本不可编辑或已切换。");
    }
    let (draft, seq) = match store.load_verified_draft(&id, r).await {
        Ok(v) => v,
        Err(e) => return error(e),
    };
    if s != seq
        || draft.source_sha256 != b.expected_source_sha256
        || !images::valid_hash(&draft.source_sha256)
    {
        return delivery::stale();
    }
    let old = load_workspace(store, &id, r, s, &draft);
    if old
        .as_ref()
        .and_then(|w| restore_deck(store.data_root(), w, &draft))
        .is_some()
    {
        return err("当前版本原件有效，不需要重绑。");
    }
    let root = store.data_root().to_owned();
    let expected = draft.source_sha256.clone();
    let pages = draft.page_count;
    let staged = tokio::task::spawn_blocking(move || -> Result<String, String> {
        let bytes = decode_base64_std(&b.bytes_base64)?;
        if sha256_hex(&bytes) != expected {
            return Err("课件与原稿的内容指纹不同；未改动讲稿或原件。".into());
        }
        let slug = format!(
            "rebind-{}-{}",
            chrono::Utc::now().timestamp_micros(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        );
        let dir = images::allocate_deck(&root, &slug)?;
        let owned = dir.canonicalize().map_err(|_| "创建本机快照失败")?;
        let result = (|| {
            let parsed = studio_engine::parse_pptx_bytes(&b.file_name, &bytes, &dir)
                .map_err(|_| "无法读入该原始课件")?;
            if parsed.page_count != pages || parsed.snapshot.sha256 != expected {
                return Err("原课件页数或指纹与讲稿不符".into());
            }
            index_deck(&root, &slug, &parsed)?;
            office(&dir, &parsed);
            images::record_native_images(&dir, &parsed)?;
            checked_deck(&owned, &expected).ok_or("新的课程快照未通过读取复验")?;
            Ok(slug)
        })();
        // Remove only the private, newly allocated failed stage; never the selected source.
        if result.is_err() && dir.canonicalize().ok().as_ref() == Some(&owned) {
            let _ = std::fs::remove_dir_all(&owned);
        }
        result
    })
    .await;
    let slug = match staged {
        Ok(Ok(v)) => v,
        Ok(Err(e)) => return err(&e),
        Err(_) => return err("本地课件解析中断，原稿未被替换"),
    };
    let mut w = clean_workspace(old, &draft);
    w.source_slug = Some(slug.clone());
    w.slide_images.clear();
    // Change the sequence before publishing the new workspace. A crash between
    // these writes is a recoverable unreviewed draft, never previous approval.
    let seq = match store.save_draft_context(&id, r, s, &draft, true).await {
        Ok(v) => v,
        Err(e) => {
            // This unique stage has never been attached to a workspace; a stale competing
            // request may clean only its own unreferenced, path-checked stage.
            if let Some(ours) = deck_dir(store.data_root(), &slug) {
                let _ = std::fs::remove_dir_all(ours);
            }
            return error(e);
        }
    };
    finish(store, &id, r, seq, w).await
}

#[tauri::command]
pub(crate) async fn project_delivery_history(
    state: State<'_, Arc<AppState>>,
    req: IpcRequest<ForkBody>,
) -> Result<IpcResponse<Vec<studio_store::delivery_history::DeliveryRecord>>, String> {
    let Some((id, r, s)) = delivery::scope(&req) else {
        return Ok(delivery::stale());
    };
    Ok(match state.store.project_delivery_records(id, r, s).await {
        Ok(v) => IpcResponse::success(v, Some(r), Some(s)),
        Err(e) => err(&e),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[tokio::test]
    async fn native_rebind_real_pptx_then_fork_resets_approval_and_reopens_unchanged_old_source() {
        let temp = tempfile::tempdir().unwrap();
        let store = StudioStore::open(temp.path()).await.unwrap().store;
        let bytes=super::super::pptx::build_zip(&[
 ("ppt/presentation.xml",br#"<p:presentation xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId r:id="a" id="263"/></p:sldIdLst><p:sldSz cx="1600" cy="900"/></p:presentation>"#),
 ("ppt/_rels/presentation.xml.rels",br#"<Relationships><Relationship Id="a" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/></Relationships>"#),
 ("ppt/slides/slide1.xml",br#"<p:sld><a:p><a:t>FICTIONAL</a:t></a:p></p:sld>"#)]);
        let sha = sha256_hex(&bytes);
        let draft:DraftCourse=serde_json::from_value(json!({"schema_version":1,"title":"虚构复验","audience":"测试","source_sha256":sha,"page_count":1,"chapters":[{"id":1,"title":"第一章"}],"core_items":[{"id":"k1","page":1,"text":"原文"}],"units":[{"id":"u1","page":1,"chapter":1,"kind":"lecture","narration":"保留这句话","core_ids":["k1"]}]})).unwrap();
        let id = store
            .create_project(&draft.title, &sha, &draft)
            .await
            .unwrap()
            .id;
        let req = |seq, data: &[u8]| {
            scoped(
                &id,
                1,
                seq,
                Rebind {
                    file_name: "原课.pptx".into(),
                    expected_source_sha256: sha.clone(),
                    bytes_base64: crate::encode_base64_std(data),
                },
            )
        };
        assert!(matches!(
            rebind(&store, req(1, b"wrong"), |_, _| panic!(
                "wrong file must not reach Office"
            ))
            .await,
            IpcResponse::Err { .. }
        ));
        let open = |r, s| scoped(&id, r, s, OpenBody {});
        let IpcResponse::Ok {
            data: o,
            revision: Some(1),
            draft_seq: Some(2),
            ..
        } = rebind(&store, req(1, &bytes), |_, _| {}).await
        else {
            panic!("actual OOXML not rebound")
        };
        assert_eq!(o.draft.units[0].narration, "保留这句话");
        assert_eq!(o.deck.unwrap().page_count, 1);
        assert!(matches!(
            rebind(&store, req(2, &bytes), |_, _| panic!(
                "valid source should not be replaced"
            ))
            .await,
            IpcResponse::Err { .. }
        ));
        let mut w = o.workspace.unwrap();
        assert!(w.model_sources.is_empty());
        let trace = "6432ca5f-93e5-497b-9499-5097e808eef1:P1";
        w.model_sources.insert("u1".into(), trace.into());
        w.reviewed_ids = vec!["u1".into()];
        w.speaker_id = Some("synthetic".into());
        w.speaker_rev = Some(1);
        assert_eq!(
            store
                .save_draft_context(&id, 1, 2, &draft, true)
                .await
                .unwrap(),
            3
        );
        let w = w.bind_test_reviews(&id, 1, 3, &draft);
        assert!(matches!(
            save_workspace(&store, scoped(&id, 1, 3, w)).await,
            IpcResponse::Ok { .. }
        ));
        assert!(matches!(
            fork(&store, scoped(&id, 1, 1, ForkBody {})).await,
            IpcResponse::Err { .. }
        ));
        let IpcResponse::Ok {
            data: f,
            revision: Some(2),
            draft_seq: Some(1),
            ..
        } = fork(&store, scoped(&id, 1, 3, ForkBody {})).await
        else {
            panic!("copy not forked")
        };
        let fresh = f.workspace.unwrap();
        assert!(fresh.reviewed_ids.is_empty() && fresh.speaker_id.is_none());
        assert_eq!(
            fresh.model_sources.get("u1").map(String::as_str),
            Some(trace)
        );
        assert_eq!(f.deck.unwrap().page_count, 1);
        assert_eq!(f.draft.units[0].narration, "保留这句话");
        let old = load_workspace(&store, &id, 1, 3, &draft).unwrap();
        assert_eq!(old.reviewed_ids, ["u1"]);
        assert_eq!(old.speaker_id.as_deref(), Some("synthetic"));
        assert!(matches!(
            super::super::open(&store, open(2, 1)).await,
            IpcResponse::Ok {
                revision: Some(2),
                draft_seq: Some(1),
                ..
            }
        ));
        store.pool().close().await;
    }
}
