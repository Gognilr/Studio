//! Read the committed draft first. The editor sidecar is supplemental: it cannot
//! grant approval, select a speaker, unlock production, or override draft content.
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use studio_domain::{sha256_hex, validate_draft, DraftCourse};
use studio_engine::{DeckSnapshot, ParsedDeckResult, ParsedSlide};
use studio_jobs::{IpcRequest, IpcResponse, IPC_PROTOCOL_VERSION};
use studio_store::{atomic_write, ProjectSummary, StoreError, StudioStore};

pub mod images;
pub mod migration;

const MIB: u64 = 1024 * 1024;
const MAX_WORKSPACE: u64 = 2 * MIB;
const MAX_DECK_INDEX: u64 = 16 * MIB;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenBody {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Annotation {
    pub(crate) id: String,
    pub(crate) kind: Option<String>,
    pub(crate) page: u32,
    pub(crate) unit_id: String,
    pub(crate) label: String,
    pub(crate) trigger_word: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) coordinate_space: Option<String>,
    pub(crate) x: f64,
    pub(crate) y: f64,
    pub(crate) w: f64,
    pub(crate) h: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) speaker_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) speaker_rev: Option<u32>,
    source_slug: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    slide_images: BTreeMap<u32, String>,
    last_unit: Option<String>,
    last_step: String,
    teaching_style: String,
    reviewed_ids: Vec<String>,
    // Optional local provenance, never an approval or a model credential.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    model_sources: BTreeMap<String, String>,
    pub(crate) annotations: Vec<Annotation>,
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
        StoreError::LibraryConflict => "LIBRARY_CONFLICT",
        StoreError::ProjectBusy => "PROJECT_BUSY",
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
            slide_id: s.slide_id,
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
        slide_size: deck.slide_size,
        slides,
    };
    let bytes = serde_json::to_vec(&index).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_DECK_INDEX {
        return Err("课件文本索引过大，未写入".into());
    }
    atomic_write(&dir.join("source.index.json"), &bytes).map_err(|e| e.to_string())
}

fn checked_deck(dir: &Path, sha: &str) -> Option<ParsedDeckResult> {
    let mut deck: ParsedDeckResult =
        serde_json::from_slice(&bounded_read(dir, "source.index.json", MAX_DECK_INDEX)?).ok()?;
    let mut ids = BTreeSet::new();
    if deck.snapshot.sha256 != sha
        || deck.page_count == 0
        || deck.slides.len() != deck.page_count as usize
        || !deck
            .slides
            .iter()
            .enumerate()
            .all(|(i, s)| s.page as usize == i + 1 && s.slide_id != 0 && ids.insert(s.slide_id))
    {
        return None;
    }
    let source = bounded_read(dir, "source.pptx", 200 * MIB)?;
    if source.len() as u64 != deck.snapshot.bytes || sha256_hex(&source) != sha {
        return None;
    }
    deck.snapshot.snapshot_path = dir.join("source.pptx");
    Some(deck)
}

fn restore_deck(
    root: &Path,
    workspace: &Workspace,
    draft: &DraftCourse,
) -> Option<ParsedDeckResult> {
    let dir = deck_dir(root, workspace.source_slug.as_deref()?)?;
    let mut deck = checked_deck(&dir, &draft.source_sha256)?;
    if deck.page_count != draft.page_count {
        return None;
    }
    images::attach(&dir, &mut deck, &workspace.slide_images);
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
            && match (&self.speaker_id, self.speaker_rev) {
                (None, None) => true,
                (Some(id), Some(rev)) => valid_id(id) && rev > 0,
                _ => false,
            }
            && self.slide_images.iter().all(|(&page, hash)| {
                self.source_slug.is_some()
                    && (1..=draft.page_count).contains(&page)
                    && images::valid_hash(hash)
            })
            && self
                .last_unit
                .as_deref()
                .is_none_or(|id| units.contains_key(id))
            && self.model_sources.iter().all(|(id, trace)| {
                let Some((request, page)) = trace.split_once(":P") else {
                    return false;
                };
                uuid::Uuid::parse_str(request).is_ok()
                    && page.parse::<u32>().ok() == units.get(id.as_str()).copied()
                    && units.contains_key(id.as_str())
            })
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
                    && a.coordinate_space.as_deref().is_none_or(|v| v == "image-v1")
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

/// Native worker input only; do not use restored display data or a renderer path.
pub(crate) async fn render_snapshot(
    store: &StudioStore,
    id: &str,
    rev: u32,
    seq: u32,
) -> Result<(DraftCourse, Workspace, String), String> {
    let project = store
        .list_projects(false)
        .await
        .map_err(|e| e.to_string())?
        .into_iter()
        .find(|p| p.id == id && p.active_rev == rev)
        .ok_or("项目版本已切换或归档")?;
    let (draft, current) = store
        .load_verified_draft(id, rev)
        .await
        .map_err(|e| e.to_string())?;
    if current != seq
        || draft.source_sha256 != project.source_sha
        || validate_draft(&draft).is_err()
    {
        return Err("已保存课程版本或来源无效".into());
    }
    let workspace = load_workspace(store, id, rev, seq, &draft)
        .ok_or("当前保存版本缺少有效编排回执，请重新保存")?;
    let actual: BTreeSet<_> = workspace.reviewed_ids.iter().map(String::as_str).collect();
    let expected: BTreeSet<_> = draft.units.iter().map(|u| u.id.as_str()).collect();
    if actual != expected || actual.len() != workspace.reviewed_ids.len() {
        return Err(format!(
            "尚有 {} 段讲稿未核对，请完成当前版本审稿",
            expected.difference(&actual).count()
        ));
    }
    let hash = sha256_hex(&serde_json::to_vec(&(&draft, &workspace)).map_err(|e| e.to_string())?);
    Ok((draft, workspace, hash))
}

pub(crate) fn render_images(
    root: &Path,
    workspace: &Workspace,
    draft: &DraftCourse,
) -> Result<BTreeMap<u32, Vec<u8>>, String> {
    render_selected_images(root, workspace, draft, None)
}

pub(crate) fn render_selected_images(
    root: &Path,
    workspace: &Workspace,
    draft: &DraftCourse,
    selected_pages: Option<&BTreeSet<u32>>,
) -> Result<BTreeMap<u32, Vec<u8>>, String> {
    let slug = workspace
        .source_slug
        .as_deref()
        .ok_or("未保存课程课件来源")?;
    let dir = deck_dir(root, slug).ok_or("课件目录无效")?;
    let deck = checked_deck(&dir, &draft.source_sha256).ok_or("课件原件或索引校验失败")?;
    if deck.page_count != draft.page_count {
        return Err("课件页数与讲稿不一致".into());
    }
    images::production_images(&dir, &deck, &workspace.slide_images, selected_pages)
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
        .and_then(|w| restore_deck(store.data_root(), w, &draft));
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
        images::verify_workspace(store.data_root(), &req.body, &draft)?;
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
#[path = "../../../crates/engine/tests/support/pptx.rs"]
mod pptx;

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

    async fn close_fixture_store(store: StudioStore) {
        let pool = store.pool();
        // SQLx 0.8.6 returns connections asynchronously on drop. A pending
        // return can race the final idle-queue drain. Yield to those tasks and
        // explicitly drain late handles before reopening/removing the fixture:
        // Windows keeps the database and WAL locked while they are live.
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                pool.close().await;
                if pool.size() == 0 {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("fixture SQLite connections failed to close");
        assert_eq!(pool.size(), 0, "fixture SQLite connection is still live");
        drop(store);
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
            slide_size: Some([12192000, 6858000]),
            slides: vec![ParsedSlide {
                page: 1,
                slide_id: 256,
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
        close_fixture_store(store).await;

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
        close_fixture_store(store).await;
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

    #[tokio::test]
    async fn reordered_deck_manual_png_is_verified_saved_and_reopened_by_logical_page() {
        use crate::{decode_base64_std, encode_base64_std, import_deck, DeckImportBytesBody};
        const WIDE: &str = "iVBORw0KGgoAAAANSUhEUgAAABAAAAAJCAIAAAC0SDtlAAAADklEQVR4nGNgGAVDEgAAAbkAAftY4pIAAAAASUVORK5CYII=";
        const STANDARD: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAADCAIAAAA7ljmRAAAADElEQVR4nGNgIAoAAAAnAAHKRxGqAAAAAElFTkSuQmCC";
        let parent = std::env::temp_dir().canonicalize().unwrap();
        let name = format!(
            "studio-images-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        );
        let root = parent.join(&name);
        std::fs::create_dir(&root).unwrap();
        let store = StudioStore::open(&root).await.unwrap().store;
        let src = pptx::build_zip(&[
            ("ppt/presentation.xml", br#"<p:presentation xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><p:sldIdLst><p:sldId r:id="b" id="822"/><p:sldId r:id="a" id="263"/></p:sldIdLst><p:sldSz cx="1600" cy="900"/></p:presentation>"#),
            ("ppt/_rels/presentation.xml.rels", br#"<Relationships><Relationship Id="a" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/><Relationship Id="b" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide20.xml"/></Relationships>"#),
            ("ppt/slides/slide1.xml", br#"<p:sld><a:p><a:t>FIRST</a:t></a:p><p:timing/></p:sld>"#),
            ("ppt/slides/slide20.xml", br#"<p:sld show="0"><a:p><a:t>SECOND</a:t></a:p><p:timing/></p:sld>"#),
            ("ppt/slides/_rels/slide1.xml.rels", br#"<Relationships><Relationship Id="n" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide7.xml"/></Relationships>"#),
            ("ppt/notesSlides/notesSlide7.xml", br#"<p:notes><p:sp><p:ph type="body"/><a:p><a:t>FIRST NOTES</a:t></a:p></p:sp></p:notes>"#),
        ]);
        let sha = sha256_hex(&src);
        let import = || {
            request(
                "",
                0,
                DeckImportBytesBody {
                    file_name: "副本.pptx".into(),
                    project_slug: "deck-test".into(),
                    bytes_base64: encode_base64_std(&src),
                },
            )
        };
        // Real import and image handling; replace only PowerPoint with a synthetic render.
        let IpcResponse::Ok { data: parsed, .. } = import_deck(&root, import(), |dir, deck| {
            assert_eq!(deck.slides[0].slide_id, 822);
            assert_eq!(deck.slides[1].slide_id, 263);
            std::fs::create_dir(dir.join("slides")).unwrap();
            std::fs::write(
                dir.join("slides/slide_001.png"),
                decode_base64_std(WIDE).unwrap(),
            )
            .unwrap();
            std::fs::write(dir.join("slides/slide_002.png"), b"\x89PNG\r\n\x1a\nbad").unwrap();
        }) else {
            panic!("import failed")
        };
        failure(
            import_deck(&root, import(), |_, _| panic!("must not render")),
            "DECK_DIRECTORY_FAILED",
        );
        assert_eq!(parsed.slides[0].title, "SECOND");
        assert_eq!(parsed.slides[1].title, "FIRST");
        assert_eq!(parsed.slides[1].source_notes, "FIRST NOTES");
        assert!(!parsed.slides[0].missing_image);
        assert!(parsed.slides[1].missing_image);
        assert!(parsed.slides.iter().all(|slide| slide.has_staticized_animation));
        let dir = deck_dir(&root, "deck-test").unwrap();
        let first = BTreeSet::from([1u32]);
        let second = BTreeSet::from([2u32]);
        // Native verified static frame can be rendered even if another animated
        // page is missing or corrupt; entire course or that missing page fail.
        assert!(images::production_images(&dir, &parsed, &BTreeMap::new(), Some(&first)).is_ok());
        assert!(images::production_images(&dir, &parsed, &BTreeMap::new(), Some(&second)).unwrap_err().contains("第 2 页"));
        assert!(images::production_images(&dir, &parsed, &BTreeMap::new(), None).unwrap_err().contains("第 2 页"));
        let image = |id: u32, page: u32, b64: &str, source: &str| {
            serde_json::from_value(json!({
            "source_slug":"deck-test", "source_sha256":source, "page":page, "slide_id":id, "bytes_base64":b64
        })).unwrap()
        };
        for bad in [
            image(822, 2, STANDARD, &sha),
            image(263, 3, STANDARD, &sha),
            image(263, 2, STANDARD, "wrong"),
            image(263, 2, "iVBORw0KGgo=", &sha),
            image(263, 2, &STANDARD[..STANDARD.len() - 8], &sha),
        ] {
            assert!(images::stage(&root, bad).is_err());
        }
        let png = images::stage(&root, image(263, 2, STANDARD, &sha)).unwrap();
        assert_eq!(
            (png.page, png.slide_id, png.width, png.height),
            (2, 263, 4, 3)
        );
        assert!(png.aspect_mismatch);
        let draft: DraftCourse = serde_json::from_value(json!({
            "schema_version":1,"title":"合成课件","audience":"测试","source_sha256":sha,"page_count":2,
            "chapters":[{"id":1,"title":"章节"}],
            "core_items":[{"id":"k1","page":1,"text":"开场"},{"id":"k2","page":2,"text":"第二页"}],
            "units":[{"id":"intro","page":1,"chapter":1,"kind":"lecture","narration":"开场","core_ids":["k1"]},
                     {"id":"second","page":2,"chapter":1,"kind":"lecture","narration":"正文","core_ids":["k2"]}]
        })).unwrap();
        let project = ok(
            create_in_store(
                &store,
                request(
                    "",
                    0,
                    ProjectCreateBody {
                        title: draft.title.clone(),
                        source_sha256: sha.clone(),
                        draft,
                    },
                ),
            )
            .await
            .unwrap(),
            1,
        );
        let id = &project.id;
        let mut selected = workspace();
        selected.slide_images.insert(1, png.sha256.clone());
        failure(
            save_workspace(&store, request(id, 1, selected.clone())).await,
            "WORKSPACE_SAVE_FAILED",
        );
        selected.slide_images.clear();
        selected.slide_images.insert(2, png.sha256.clone());
        ok(
            save_workspace(&store, request(id, 1, selected.clone())).await,
            1,
        );
        // A staged but unselected image must not rewrite any saved revision.
        images::stage(&root, image(263, 2, WIDE, &sha)).unwrap();
        close_fixture_store(store).await;
        let store = StudioStore::open(&root).await.unwrap().store;
        let restored = ok(open(&store, request(id, 0, OpenBody {})).await, 1);
        assert_eq!(
            restored.workspace.unwrap().slide_images,
            selected.slide_images
        );
        let deck = restored.deck.unwrap();
        assert_eq!(
            deck.slides[0].image_data_url,
            Some(format!("data:image/png;base64,{WIDE}"))
        );
        assert_eq!(
            deck.slides[1].image_data_url,
            Some(format!("data:image/png;base64,{STANDARD}"))
        );
        assert_eq!(deck.slides[1].source_notes, "FIRST NOTES");
        assert_eq!(std::fs::read(&deck.snapshot.snapshot_path).unwrap(), src);
        let dir = deck_dir(&root, "deck-test").unwrap();
        // Production requires the native import receipt plus the exact selected
        // staged page. A replacement with another valid PNG must fail closed.
        let images = render_images(&root, &selected, &restored.draft).unwrap();
        assert_eq!(images[&1], decode_base64_std(WIDE).unwrap());
        assert_eq!(images[&2], decode_base64_std(STANDARD).unwrap());
        let only = render_selected_images(&root, &selected, &restored.draft, Some(&second)).unwrap();
        assert_eq!(only.keys().copied().collect::<Vec<_>>(), vec![2]);
        let ordinary = dir.join("slides/slide_001.png");
        std::fs::write(&ordinary, decode_base64_std(STANDARD).unwrap()).unwrap();
        assert!(render_images(&root, &selected, &restored.draft)
            .unwrap_err()
            .contains("第 1 页"));
        assert!(render_selected_images(&root, &selected, &restored.draft, Some(&second)).is_ok());
        assert!(render_selected_images(&root, &selected, &restored.draft, Some(&first)).is_err());
        std::fs::write(&ordinary, decode_base64_std(WIDE).unwrap()).unwrap();
        let asset = dir.join(format!("slides/manual_002_{}.png", png.sha256));
        std::fs::write(asset, decode_base64_std(WIDE).unwrap()).unwrap();
        assert!(render_images(&root, &selected, &restored.draft)
            .unwrap_err()
            .contains("第 2 页"));
        let damaged = ok(open(&store, request(id, 0, OpenBody {})).await, 1);
        let pages = damaged.deck.unwrap().slides;
        assert!(
            !pages[0].missing_image && pages[1].missing_image && pages[1].image_data_url.is_none()
        );
        assert_eq!(damaged.draft.units[1].narration, "正文");
        close_fixture_store(store).await;
        let verified = child(&parent, &name).unwrap();
        assert_eq!(verified, root);
        std::fs::remove_dir_all(verified).unwrap();
    }
}
