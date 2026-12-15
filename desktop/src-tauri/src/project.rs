//! Read the committed draft first. The editor sidecar is supplemental: it cannot
//! grant approval, select a speaker, unlock production, or override draft content.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use studio_domain::{sha256_hex, validate_draft, DraftCourse};
use studio_engine::{DeckSnapshot, ParsedDeckResult, ParsedSlide};
use studio_jobs::{IpcRequest, IpcResponse, IPC_PROTOCOL_VERSION};
use studio_store::{atomic_write, ProjectSummary, StoreError, StudioStore};

const MIB: u64 = 1024 * 1024;
const MAX_WORKSPACE: u64 = 2 * MIB;
const MAX_DECK_INDEX: u64 = 16 * MIB;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenBody {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Annotation {
    id: String,
    kind: Option<String>,
    page: u32,
    unit_id: String,
    label: String,
    trigger_word: String,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    source_slug: Option<String>,
    last_unit: Option<String>,
    last_step: String,
    teaching_style: String,
    reviewed_ids: Vec<String>,
    annotations: Vec<Annotation>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WorkspaceFile {
    project_id: String,
    revision: u32,
    seq: u32,
    draft_sha: String,
    workspace: Workspace,
}

#[derive(Debug, Serialize)]
pub struct Opened {
    pub project: ProjectSummary,
    pub draft: DraftCourse,
    pub read_only: bool,
    pub workspace: Option<Workspace>,
    pub deck: Option<ParsedDeckResult>,
}

pub fn error<T>(err: StoreError) -> IpcResponse<T> {
    let code = match err {
        StoreError::RevisionConflict { .. } => "REVISION_CONFLICT",
        StoreError::ReadOnlyHigherSchema { .. } => "READ_ONLY_STORE",
        StoreError::FrozenRevision(_) => "FROZEN_REVISION",
        StoreError::NotFound(_) => "NOT_FOUND",
        _ => "STORE_ERROR",
    };
    IpcResponse::failure(code, err.to_string(), code == "STORE_ERROR", None)
}

pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 96
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

// Only accept direct descendants of the actual data directory. Neither the webview
// nor sidecar JSON may name an arbitrary path; also reject junctions/symlink escapes.
fn child(parent: &Path, name: &str) -> Option<PathBuf> {
    let path = parent.join(name).canonicalize().ok()?;
    (path.parent()? == parent && path.file_name()? == name).then_some(path)
}

fn revision_dir(store: &StudioStore, id: &str, rev: u32) -> Option<PathBuf> {
    if !valid_id(id) {
        return None;
    }
    let projects = child(&store.data_root().canonicalize().ok()?, "projects")?;
    let versions = child(&child(&projects, id)?, "versions")?;
    child(&versions, &format!("v{rev:04}"))
}

fn bounded_read(parent: &Path, name: &str, max: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let file = std::fs::File::open(child(parent, name)?).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > max {
        return None;
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(max + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}

fn deck_dir(root: &Path, slug: &str) -> Option<PathBuf> {
    if !valid_id(slug) {
        return None;
    }
    let decks = child(&root.canonicalize().ok()?, "decks")?;
    child(&decks, slug)
}

/// Cache only the parsed text and flags beside the imported copy. Do not repack
/// image bytes, paths to originals, credentials or mutable workspace state.
pub fn index_deck(root: &Path, slug: &str, deck: &ParsedDeckResult) -> Result<(), String> {
    let dir = deck_dir(root, slug).ok_or("课件快照目录无效")?;
    let slides = deck
        .slides
        .iter()
        .map(|s| ParsedSlide {
            page: s.page,
            title: s.title.clone(),
            body_text: s.body_text.clone(),
            source_notes: s.source_notes.clone(),
            has_chart: s.has_chart,
            has_staticized_animation: s.has_staticized_animation,
            missing_image: true,
            image_data_url: None,
        })
        .collect();
    let index = ParsedDeckResult {
        snapshot: DeckSnapshot {
            original_name: deck
                .snapshot
                .original_name
                .rsplit(['/', '\\'])
                .next()
                .unwrap_or("")
                .to_owned(),
            snapshot_path: PathBuf::new(),
            sha256: deck.snapshot.sha256.clone(),
            bytes: deck.snapshot.bytes,
        },
        page_count: deck.page_count,
        slides,
    };
    let bytes = serde_json::to_vec(&index).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_DECK_INDEX {
        return Err("课件文本索引过大，未写入".into());
    }
    atomic_write(&dir.join("source.index.json"), &bytes).map_err(|e| e.to_string())
}

fn restore_deck(root: &Path, slug: &str, draft: &DraftCourse) -> Option<ParsedDeckResult> {
    let dir = deck_dir(root, slug)?;
    let mut deck: ParsedDeckResult =
        serde_json::from_slice(&bounded_read(&dir, "source.index.json", MAX_DECK_INDEX)?).ok()?;
    if deck.snapshot.sha256 != draft.source_sha256
        || deck.page_count != draft.page_count
        || deck.slides.len() != draft.page_count as usize
        || !deck
            .slides
            .iter()
            .enumerate()
            .all(|(i, s)| s.page as usize == i + 1)
    {
        return None;
    }
    let source = bounded_read(&dir, "source.pptx", 512 * MIB)?;
    if source.len() as u64 != deck.snapshot.bytes || sha256_hex(&source) != draft.source_sha256 {
        return None;
    }
    deck.snapshot.snapshot_path = dir.join("source.pptx");
    let images = child(&dir, "slides");
    let mut budget = 64 * MIB;
    for slide in &mut deck.slides {
        slide.image_data_url = None;
        slide.missing_image = true;
        if let Some(bytes) = images
            .as_deref()
            .and_then(|imgs| {
                bounded_read(
                    imgs,
                    &format!("slide_{:03}.png", slide.page),
                    budget.min(8 * MIB),
                )
            })
            .filter(|bytes| bytes.starts_with(b"\x89PNG\r\n\x1a\n"))
        {
            budget -= bytes.len() as u64;
            slide.image_data_url = Some(format!(
                "data:image/png;base64,{}",
                super::encode_base64_std(&bytes)
            ));
            slide.missing_image = false;
        }
    }
    Some(deck)
}

impl Workspace {
    fn matches(&self, draft: &DraftCourse) -> bool {
        let units: BTreeMap<&str, u32> = draft
            .units
            .iter()
            .map(|u| (u.id.as_str(), u.page))
            .collect();
        let mut ids = BTreeSet::new();
        matches!(self.last_step.as_str(), "intake" | "script")
            && matches!(
                self.teaching_style.as_str(),
                "practical" | "concise" | "interactive"
            )
            && self.source_slug.as_deref().is_none_or(valid_id)
            && self
                .last_unit
                .as_deref()
                .is_none_or(|id| units.contains_key(id))
            && self.reviewed_ids.len() <= units.len()
            && self
                .reviewed_ids
                .iter()
                .all(|id| units.contains_key(id.as_str()))
            && self.annotations.iter().all(|a| {
                !a.id.is_empty()
                    && ids.insert(&a.id)
                    && units.get(a.unit_id.as_str()) == Some(&a.page)
                    && a.kind
                        .as_deref()
                        .is_none_or(|s| matches!(s, "circle" | "underline" | "highlight" | "arrow"))
                    && [a.x, a.y, a.w, a.h].iter().all(|v| (0.0..=1.0).contains(v))
            })
    }
}

fn load_workspace(
    store: &StudioStore,
    id: &str,
    rev: u32,
    seq: u32,
    draft: &DraftCourse,
) -> Option<Workspace> {
    let dir = revision_dir(store, id, rev)?;
    let bytes = bounded_read(&dir, &format!("editor.seq{seq}.json"), MAX_WORKSPACE)?;
    let file: WorkspaceFile = serde_json::from_slice(&bytes).ok()?;
    (file.project_id == id
        && file.revision == rev
        && file.seq == seq
        && file.draft_sha == sha256_hex(&serde_json::to_vec(draft).ok()?)
        && file.workspace.matches(draft))
    .then_some(file.workspace)
}

pub async fn open(store: &StudioStore, req: IpcRequest<OpenBody>) -> IpcResponse<Opened> {
    let Some(id) = req
        .project_id
        .as_deref()
        .filter(|s| valid_id(s) && req.v == IPC_PROTOCOL_VERSION)
    else {
        return IpcResponse::failure("INVALID_PROJECT", "项目标识或协议版本无效", false, None);
    };
    let mut project = match store.list_projects(false).await {
        Ok(list) => match list.into_iter().find(|p| p.id == id) {
            Some(p) => p,
            None => return IpcResponse::failure("NOT_FOUND", "项目不存在或已归档", false, None),
        },
        Err(e) => return error(e),
    };
    let rev = project.active_rev;
    let (draft, seq) = match store.load_verified_draft(id, rev).await {
        Ok(pair) => pair,
        Err(e) => return error(e),
    };
    if draft.source_sha256 != project.source_sha || validate_draft(&draft).is_err() {
        return IpcResponse::failure("INVALID_DRAFT", "草稿结构或来源不一致，未载入", false, None);
    }
    let read_only = match store.is_editable_revision(id, rev).await {
        Ok(editable) => !editable,
        Err(e) => return error(e),
    };
    let workspace = load_workspace(store, id, rev, seq, &draft);
    let deck = workspace
        .as_ref()
        .and_then(|w| w.source_slug.as_deref())
        .and_then(|slug| restore_deck(store.data_root(), slug, &draft));
    if let Some(w) = workspace.as_ref() {
        project.last_step = w.last_step.clone();
        project.last_unit = w.last_unit.clone();
    }
    IpcResponse::success(
        Opened {
            project,
            draft,
            read_only,
            workspace,
            deck,
        },
        Some(rev),
        Some(seq),
    )
}

// A second receipt keeps draft_save's contract intact. The editor only displays
// "saved" after BOTH acknowledgements. A crash between them reopens unreviewed.
pub async fn save_workspace(store: &StudioStore, req: IpcRequest<Workspace>) -> IpcResponse<u32> {
    let (Some(id), Some(rev), Some(seq)) = (
        req.project_id
            .as_deref()
            .filter(|s| valid_id(s) && req.v == IPC_PROTOCOL_VERSION),
        req.base_revision,
        req.draft_seq,
    ) else {
        return IpcResponse::failure("MISSING_VERSION_LOCK", "缺少项目、版本或序号", false, None);
    };
    match store.is_editable_revision(id, rev).await {
        Ok(true) => (),
        Ok(false) => {
            return IpcResponse::failure("READ_ONLY_STORE", "当前版本已切换或只读", false, None)
        }
        Err(e) => return error(e),
    }
    let (draft, current) = match store.load_verified_draft(id, rev).await {
        Ok(pair) => pair,
        Err(e) => return error(e),
    };
    if current != seq {
        return IpcResponse::failure("REVISION_CONFLICT", "已有更高序号的讲稿", false, None);
    }
    let write = || -> Result<(), String> {
        if !req.body.matches(&draft) {
            return Err("编排状态与当前草稿不匹配".into());
        }
        let dir = revision_dir(store, id, rev).ok_or("项目版本目录无效")?;
        let file = WorkspaceFile {
            project_id: id.into(),
            revision: rev,
            seq,
            draft_sha: sha256_hex(&serde_json::to_vec(&draft).map_err(|e| e.to_string())?),
            workspace: req.body,
        };
        let bytes = serde_json::to_vec(&file).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_WORKSPACE {
            return Err("编排状态超出大小限制".into());
        }
        atomic_write(&dir.join(format!("editor.seq{seq}.json")), &bytes).map_err(|e| e.to_string())
    };
    match write() {
        Ok(()) => IpcResponse::success(seq, Some(rev), Some(seq)),
        Err(e) => IpcResponse::failure("WORKSPACE_SAVE_FAILED", e, true, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{create_in_store, save_in_store, DraftSaveBody, ProjectCreateBody};
    use serde_json::json;

    fn request<T>(id: &str, seq: u32, body: T) -> IpcRequest<T> {
        IpcRequest {
            v: IPC_PROTOCOL_VERSION,
            request_id: "synthetic-only".to_string(),
            project_id: Some(id.to_owned()),
            base_revision: Some(1),
            draft_seq: Some(seq),
            body,
        }
    }

    fn workspace() -> Workspace {
        serde_json::from_value(json!({
            "source_slug":"deck-test",
            "last_unit":"intro", "last_step":"script", "teaching_style":"interactive",
            "reviewed_ids":["intro"],
            "annotations":[{"id":"a1","unitId":"intro","kind":"circle","page":1,
                "label":"标注","triggerWord":"开场","x":0.1,"y":0.2,"w":0.2,"h":0.1}]
        }))
        .unwrap()
    }

    fn ok<T>(res: IpcResponse<T>, seq: u32) -> T {
        match res {
            IpcResponse::Ok {
                data,
                revision,
                draft_seq,
                ..
            } => {
                assert_eq!(revision, Some(1));
                assert_eq!(draft_seq, Some(seq));
                data
            }
            IpcResponse::Err { error, .. } => panic!("unexpected {error:?}"),
        }
    }

    fn failure<T>(res: IpcResponse<T>, code: &str) {
        assert!(matches!(res, IpcResponse::Err { error, .. } if error.code == code));
    }

    #[tokio::test]
    async fn reopen_exact_draft_and_workspace_and_fail_closed_on_stale_or_missing_evidence() {
        let parent = std::env::temp_dir().canonicalize().unwrap();
        let name = format!(
            "studio-resume-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        );
        let root = parent.join(&name);
        std::fs::create_dir(&root).unwrap();
        let store = StudioStore::open(&root).await.unwrap().store;

        // Simulate the parsed-deck boundary, never launch Office or read existing courses.
        let dir = root.join("decks/deck-test");
        std::fs::create_dir_all(&dir).unwrap();
        let source = b"synthetic-source-only";
        let sha = sha256_hex(source);
        std::fs::write(dir.join("source.pptx"), source).unwrap();
        let deck = ParsedDeckResult {
            snapshot: DeckSnapshot {
                original_name: "input.pptx".into(),
                snapshot_path: dir.join("source.pptx"),
                bytes: source.len() as u64,
                sha256: sha.clone(),
            },
            page_count: 1,
            slides: vec![ParsedSlide {
                page: 1,
                title: "开场".into(),
                body_text: "原文".into(),
                source_notes: "备注".into(),
                has_chart: false,
                has_staticized_animation: false,
                missing_image: false,
                image_data_url: Some("must-not-be-embedded".into()),
            }],
        };
        assert!(index_deck(&root, "../unsafe", &deck).is_err());
        index_deck(&root, "deck-test", &deck).unwrap();
        assert!(!std::fs::read_to_string(dir.join("source.index.json"))
            .unwrap()
            .contains("must-not-be-embedded"));
        let mut draft: DraftCourse = serde_json::from_value(json!({
            "schema_version":1, "title":"合成课程", "audience":"测试", "source_sha256":sha, "page_count":1,
            "chapters":[{"id":1,"title":"开篇"}], "core_items":[{"id":"k1","page":1,"text":"要点"}],
            "units":[{"id":"intro","page":1,"chapter":1,"kind":"lecture","narration":"开场","core_ids":["k1"]}]
        })).unwrap();
        let created = ok(
            create_in_store(
                &store,
                request(
                    "",
                    0,
                    ProjectCreateBody {
                        title: draft.title.clone(),
                        source_sha256: sha.clone(),
                        draft: draft.clone(),
                    },
                ),
            )
            .await
            .unwrap(),
            1,
        );
        let id = &created.id;
        let initial = ok(open(&store, request(id, 0, OpenBody {})).await, 1);
        assert!(initial.workspace.is_none() && initial.deck.is_none());
        let mut wrong = draft.clone();
        wrong.source_sha256 = "different".into();
        failure(
            save_in_store(&store, request(id, 1, DraftSaveBody { draft: wrong }))
                .await
                .unwrap(),
            "INVALID_PROJECT",
        );
        draft.units[0].narration = "修订讲稿".to_owned();
        let save = || {
            request(
                id,
                1,
                DraftSaveBody {
                    draft: draft.clone(),
                },
            )
        };
        assert_eq!(ok(save_in_store(&store, save()).await.unwrap(), 2), 2);
        failure(
            save_in_store(&store, save()).await.unwrap(),
            "REVISION_CONFLICT",
        );
        failure(
            save_workspace(&store, request(id, 1, workspace())).await,
            "REVISION_CONFLICT",
        );
        let mut invalid = workspace();
        invalid.reviewed_ids.push("another-course".into());
        failure(
            save_workspace(&store, request(id, 2, invalid)).await,
            "WORKSPACE_SAVE_FAILED",
        );
        assert_eq!(
            ok(save_workspace(&store, request(id, 2, workspace())).await, 2),
            2
        );
        store.pool().close().await;

        let store = StudioStore::open(&root).await.unwrap().store;
        let reopen = || request(id, 0, OpenBody {});
        let restored = ok(open(&store, reopen()).await, 2);
        assert!(!restored.read_only);
        assert_eq!(restored.project.last_step, "script");
        assert_eq!(restored.draft, draft);
        let ws = restored.workspace.unwrap();
        assert_eq!(ws.reviewed_ids, vec!["intro"]);
        assert_eq!(ws.annotations[0].unit_id, "intro");
        let parsed = restored.deck.unwrap();
        assert_eq!(parsed.slides[0].source_notes, "备注");
        assert!(parsed.slides[0].missing_image);

        std::fs::write(dir.join("source.pptx"), b"changed").unwrap();
        let missing = ok(open(&store, reopen()).await, 2);
        assert!(missing.deck.is_none());
        assert_eq!(missing.draft.units[0].narration, "修订讲稿");
        let metadata = revision_dir(&store, id, 1)
            .unwrap()
            .join("editor.seq2.json");
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&metadata).unwrap()).unwrap();
        value["seq"] = json!(1);
        std::fs::write(&metadata, value.to_string()).unwrap();
        assert!(ok(open(&store, reopen()).await, 2).workspace.is_none());
        store.freeze_revision(id, 1).await.unwrap();
        assert!(ok(open(&store, reopen()).await, 2).read_only);
        failure(
            save_workspace(&store, request(id, 2, workspace())).await,
            "READ_ONLY_STORE",
        );
        failure(
            open(&store, request("../bad", 0, OpenBody {})).await,
            "INVALID_PROJECT",
        );
        store.pool().close().await;
        let verified = child(&parent, &name).unwrap();
        assert_eq!(verified, root);
        std::fs::remove_dir_all(verified).unwrap();
    }

    #[test]
    fn only_actual_version_conflicts_get_a_conflict_badge() {
        failure(
            error::<()>(StoreError::FrozenRevision(2)),
            "FROZEN_REVISION",
        );
        failure(
            error::<()>(StoreError::Io(std::io::Error::other("disk full"))),
            "STORE_ERROR",
        );
        failure(
            error::<()>(StoreError::ReadOnlyHigherSchema {
                found: 9,
                supported: 1,
            }),
            "READ_ONLY_STORE",
        );
    }
}
