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
pub mod page_pack;
#[cfg(all(test, windows))]
mod snapshot_inspection_test;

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
    // Evidence of the exact source/reading reviewed; the ID alone is not evidence.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    review_bindings: BTreeMap<String, String>,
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
    pub workspace_recovery: bool,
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
    fn review_binding(
        &self,
        id: &str,
        rev: u32,
        seq: u32,
        draft: &DraftCourse,
        u: &studio_domain::DraftUnit,
    ) -> String {
        let mut fields = self.reading_identity(id, rev, seq, draft, u);
        if let Some(hash) = self.slide_images.get(&u.page) {
            fields
                .as_array_mut()
                .expect("identity tuple")
                .push(serde_json::json!(hash));
        }
        if let Some(pair) = u.question_id.as_ref() {
            let members: Vec<_> = draft
                .units
                .iter()
                .filter(|v| v.question_id.as_ref() == Some(pair))
                .map(|v| {
                    serde_json::json!([
                        v.id,
                        v.kind,
                        v.chapter,
                        v.thinking_ms,
                        v.card
                            .as_ref()
                            .map(|c| (&c.question, &c.options, &c.answer, &c.takeaway))
                    ])
                })
                .collect();
            fields
                .as_array_mut()
                .expect("identity tuple")
                .push(serde_json::json!(members));
        }
        fields.to_string()
    }

    fn reading_identity(
        &self,
        id: &str,
        rev: u32,
        seq: u32,
        draft: &DraftCourse,
        u: &studio_domain::DraftUnit,
    ) -> serde_json::Value {
        serde_json::json!([
            id,
            rev,
            seq,
            draft.source_sha256,
            self.source_slug,
            u.id,
            u.page,
            u.narration,
            u.tts_input
        ])
    }

    fn bound_ids(&self, id: &str, rev: u32, seq: u32, draft: &DraftCourse) -> BTreeSet<String> {
        draft
            .units
            .iter()
            .filter(|u| {
                self.review_bindings.get(&u.id)
                    == Some(&self.review_binding(id, rev, seq, draft, u))
            })
            .map(|u| u.id.clone())
            .collect()
    }

    #[cfg(test)]
    pub(crate) fn bind_test_reviews(
        mut self,
        id: &str,
        rev: u32,
        seq: u32,
        draft: &DraftCourse,
    ) -> Self {
        for u in &draft.units {
            if self.reviewed_ids.contains(&u.id) {
                self.review_bindings
                    .insert(u.id.clone(), self.review_binding(id, rev, seq, draft, u));
            }
        }
        self
    }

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
                    && a.coordinate_space
                        .as_deref()
                        .is_none_or(|v| v == "image-v1")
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
    let mut file: WorkspaceFile = serde_json::from_slice(&bytes).ok()?;
    if file.project_id != id
        || file.revision != rev
        || file.seq != seq
        || file.draft_sha != sha256_hex(&serde_json::to_vec(draft).ok()?)
        || !file.workspace.matches(draft)
    {
        return None;
    }
    let mut bound = file.workspace.bound_ids(id, rev, seq, draft);
    // Older immutable sidecars bound reading and logical page but not the selected digest.
    // Accept those only on read, at their original sequence and after verifying selected bytes.
    for u in draft
        .units
        .iter()
        .filter(|u| u.question_id.is_none() && file.workspace.slide_images.contains_key(&u.page))
    {
        if file.workspace.review_bindings.get(&u.id)
            == Some(
                &file
                    .workspace
                    .reading_identity(id, rev, seq, draft, u)
                    .to_string(),
            )
        {
            bound.insert(u.id.clone());
        }
    }
    if !bound.is_empty() && !file.workspace.slide_images.is_empty() {
        let image_dir = file
            .workspace
            .source_slug
            .as_deref()
            .and_then(|s| deck_dir(store.data_root(), s))
            .and_then(|d| child(&d, "slides"));
        for (page, hash) in &file.workspace.slide_images {
            if image_dir
                .as_deref()
                .and_then(|d| images::read_image(d, *page, Some(hash), images::PAGE_LIMIT))
                .is_none()
            {
                for u in draft.units.iter().filter(|u| u.page == *page) {
                    bound.remove(&u.id);
                }
            }
        }
    }
    for q in draft
        .units
        .iter()
        .filter(|u| studio_domain::quiz::leaking_question(draft, u))
    {
        bound.remove(&q.id);
    }
    file.workspace
        .reviewed_ids
        .retain(|unit| bound.contains(unit));
    file.workspace
        .review_bindings
        .retain(|unit, _| bound.contains(unit));
    Some(file.workspace)
}

/// Editing projection only: never carry sign-offs or speaker authority across a gap.
fn unsigned(mut w: Workspace) -> Workspace {
    w.reviewed_ids.clear();
    w.review_bindings.clear();
    w.speaker_id = None;
    w.speaker_rev = None;
    w
}

fn generation_edit(
    store: &StudioStore,
    id: &str,
    rev: u32,
    seq: u32,
    source: &str,
) -> Option<Workspace> {
    let (d, edit) = store.edit_generation(id, rev, seq)?;
    if d.source_sha256 != source {
        return None;
    }
    load_workspace(store, id, rev, seq, &d).or_else(|| {
        let w = unsigned(serde_json::from_str(&edit?).ok()?);
        w.matches(&d).then_some(w)
    })
}

/// Old clients could advance the draft without supplying edit metadata. Only an
/// exact preceding slot in this revision may contribute; intersect with current
/// units/pages, never substitute the prior draft or its sign-offs.
fn edit_fallback(
    store: &StudioStore,
    id: &str,
    rev: u32,
    seq: u32,
    draft: &DraftCourse,
) -> Option<Workspace> {
    let dir = revision_dir(store, id, rev)?;
    if !matches!(std::fs::symlink_metadata(dir.join(format!("editor.seq{seq}.json"))),Err(ref e) if e.kind()==std::io::ErrorKind::NotFound)
    {
        return None; // corrupt/foreign canonical is not a split publication
    }
    let (current, edit) = store.edit_generation(id, rev, seq)?;
    if current != *draft {
        return None;
    }
    if let Some(edit) = edit {
        let w = unsigned(serde_json::from_str(&edit).ok()?);
        return w.matches(draft).then_some(w);
    }
    let old_seq = seq.checked_sub(1)?;
    let (old, _) = store.edit_generation(id, rev, old_seq)?;
    let mut w = unsigned(generation_edit(
        store,
        id,
        rev,
        old_seq,
        &draft.source_sha256,
    )?);
    let units: BTreeMap<_, _> = draft
        .units
        .iter()
        .map(|u| (u.id.as_str(), u.page))
        .collect();
    w.annotations
        .retain(|a| units.get(a.unit_id.as_str()) == Some(&a.page));
    // Legacy model provenance and annotations refer to the previous wording.
    w.model_sources.clear();
    w.annotations.retain(|a| {
        let Some(u) = draft.units.iter().find(|u| u.id == a.unit_id) else {
            return false;
        };
        // Annotations must not attach to changed narration via a recycled ID.
        old.units
            .iter()
            .find(|v| v.id == a.unit_id)
            .is_some_and(|v| v.page == u.page && v.narration == u.narration)
    });
    w.slide_images.retain(|page, _| *page <= draft.page_count);
    if w.last_unit
        .as_deref()
        .is_some_and(|id| !units.contains_key(id))
    {
        w.last_unit = None;
    }
    w.matches(draft).then_some(w)
}

pub(super) fn prepare_edit(
    store: &StudioStore,
    id: &str,
    rev: u32,
    seq: u32,
    draft: &DraftCourse,
    w: Workspace,
) -> Result<String, String> {
    let w = unsigned(w);
    if !w.matches(draft) {
        return Err("编排内容与当前讲稿不一致，未写入".into());
    }
    // Retain a previously issued selection even while offline, but never let a
    // caller manufacture an issued digest via an unconfirmed edit snapshot.
    let prior = store
        .edit_generation(id, rev, seq)
        .filter(|(d, _)| d.source_sha256 == draft.source_sha256)
        .and_then(|(d, _)| {
            generation_edit(store, id, rev, seq, &d.source_sha256)
                .or_else(|| edit_fallback(store, id, rev, seq, &d))
        });
    let mut novel = w.clone();
    novel.slide_images.retain(|page, digest| {
        !prior.as_ref().is_some_and(|p| {
            p.source_slug == w.source_slug && p.slide_images.get(page) == Some(digest)
        })
    });
    images::verify_workspace(store.data_root(), &novel, draft, None)?;
    let json = serde_json::to_string(&w).map_err(|e| e.to_string())?;
    if json.len() as u64 > MAX_WORKSPACE {
        return Err("编排状态超出大小限制".into());
    }
    Ok(json)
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
    if current != seq || draft.source_sha256 != project.source_sha {
        return Err("已保存课程版本或来源无效".into());
    }
    validate_draft(&draft).map_err(|v| {
        v.issues()
            .first()
            .map(|i| {
                format!(
                    "第 {} 页语段 {}：{}",
                    i.page.unwrap_or(0),
                    i.unit_id.as_deref().unwrap_or(""),
                    i.message
                )
            })
            .unwrap_or_else(|| "课程无效".to_owned())
    })?;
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

#[cfg(test)]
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
    if draft.source_sha256 != project.source_sha
        || !studio_domain::validate::repairable_draft(&draft)
    {
        return IpcResponse::failure("INVALID_DRAFT", "草稿结构或来源不一致，未载入", false, None);
    }
    let read_only = match store.is_editable_revision(id, rev).await {
        Ok(editable) => !editable,
        Err(e) => return error(e),
    };
    let mut workspace = load_workspace(store, id, rev, seq, &draft);
    let workspace_recovery = workspace.is_none() && {
        workspace = edit_fallback(store, id, rev, seq, &draft);
        workspace.is_some()
    };
    // The saved cursor is view state only: never merge it into render_snapshot.
    if let (Some(w), Some(dir)) = (workspace.as_mut(), revision_dir(store, id, rev)) {
        if let Some((step, unit)) = saved_cursor(&dir, seq, &draft) {
            w.last_step = step;
            w.last_unit = unit;
        }
    }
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
            workspace_recovery,
            workspace,
            deck,
        },
        Some(rev),
        Some(seq),
    )
}

fn saved_cursor(
    dir: &std::path::Path,
    seq: u32,
    draft: &DraftCourse,
) -> Option<(String, Option<String>)> {
    let (step, unit) = serde_json::from_slice::<(String, Option<String>)>(&bounded_read(
        dir,
        &format!("cursor.seq{seq}.json"),
        1024,
    )?)
    .ok()?;
    (matches!(step.as_str(), "intake" | "script")
        && unit
            .as_ref()
            .is_none_or(|u| draft.units.iter().any(|d| d.id == *u)))
    .then_some((step, unit))
}

// The list is a navigation index, never a review or media authorization. Update it
// only for the still-active committed context, without touching its edit timestamp.
async fn index_cursor(
    store: &StudioStore,
    id: &str,
    rev: u32,
    seq: u32,
    step: &str,
    unit: Option<&str>,
) -> IpcResponse<u32> {
    let exact=sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM projects p JOIN revisions r ON p.id=r.project_id AND p.active_rev=r.rev WHERE p.id=? AND p.active_rev=? AND r.draft_seq=? AND p.archived_at IS NULL AND r.state='draft' AND p.last_step=? AND p.last_unit IS ?)").bind(id).bind(rev).bind(seq).bind(step).bind(unit).fetch_one(store.pool()).await;
    match exact {
        Ok(true) => return IpcResponse::success(seq, Some(rev), Some(seq)),
        Err(e) => {
            return IpcResponse::failure(
                "WORKSPACE_SAVE_FAILED",
                format!("项目库恢复位置未确认：{e}"),
                true,
                None,
            )
        }
        Ok(false) => (),
    }
    let indexed=sqlx::query("UPDATE projects SET last_step=?, last_unit=? WHERE id=? AND active_rev=? AND archived_at IS NULL AND EXISTS(SELECT 1 FROM revisions WHERE project_id=? AND rev=? AND draft_seq=? AND state='draft')")
        .bind(step).bind(unit).bind(id).bind(rev).bind(id).bind(rev).bind(seq).execute(store.pool()).await;
    match indexed {
        Ok(row) if row.rows_affected() == 1 => IpcResponse::success(seq, Some(rev), Some(seq)),
        Ok(_) => IpcResponse::failure(
            "REVISION_CONFLICT",
            "恢复位置对应的稿件已变化，请重新打开。",
            false,
            None,
        ),
        Err(e) => IpcResponse::failure(
            "WORKSPACE_SAVE_FAILED",
            format!("项目库恢复位置未确认：{e}"),
            true,
            None,
        ),
    }
}

// A second receipt keeps draft_save's contract intact. The editor only displays
// "saved" after BOTH acknowledgements. A crash between them reopens unreviewed.
pub async fn confirm_workspace(
    store: &StudioStore,
    req: IpcRequest<Workspace>,
) -> IpcResponse<u32> {
    let (Some(id), Some(rev), Some(seq)) =
        (req.project_id.as_deref(), req.base_revision, req.draft_seq)
    else {
        return IpcResponse::failure("MISSING_VERSION_LOCK", "缺少项目、版本或序号", false, None);
    };
    if req.v != IPC_PROTOCOL_VERSION || !valid_id(id) {
        return IpcResponse::failure("INVALID_PROJECT", "项目标识或协议无效", false, None);
    }
    match store.is_editable_revision(id, rev).await {
        Ok(true) => (),
        Ok(false) => {
            return IpcResponse::failure("READ_ONLY_STORE", "项目已冻结、归档或切换", false, None)
        }
        Err(e) => return error(e),
    }
    let (draft, current) = match store.load_verified_draft(id, rev).await {
        Ok(d) => d,
        Err(e) => return error(e),
    };
    if current != seq {
        return IpcResponse::failure("REVISION_CONFLICT", "另一窗口已保存更新的稿件", false, None);
    }
    let Some(mut stored) = load_workspace(store, id, rev, seq, &draft) else {
        return IpcResponse::failure(
            "WORKSPACE_SAVE_FAILED",
            "已存编排记录缺失或不完整，请重新打开",
            false,
            None,
        );
    };
    if !req.body.matches(&draft) {
        return IpcResponse::failure(
            "WORKSPACE_SAVE_FAILED",
            "恢复位置与当前课程不符",
            false,
            None,
        );
    }
    // A cursor is UI navigation, never media/proof input. Keep the production sidecar immutable.
    stored.last_unit = req.body.last_unit.clone();
    stored.last_step = req.body.last_step.clone();
    let mut requested = req.body;
    requested.review_bindings = stored.review_bindings.clone();
    if serde_json::to_value(&stored).ok() != serde_json::to_value(&requested).ok() {
        return IpcResponse::failure(
            "REVISION_CONFLICT",
            "本机已保存的编排与当前窗口不一致",
            false,
            None,
        );
    }
    if let Some(dir) = revision_dir(store, id, rev) {
        let name = format!("cursor.seq{seq}.json");
        let bytes =
            serde_json::to_vec(&(stored.last_step.as_str(), &stored.last_unit)).unwrap_or_default();
        if !bytes.is_empty() && bounded_read(&dir, &name, 1024).as_deref() != Some(&bytes) {
            if let Err(e) = atomic_write(&dir.join(name), &bytes) {
                return error(e);
            }
        }
    }
    index_cursor(
        store,
        id,
        rev,
        seq,
        &stored.last_step,
        stored.last_unit.as_deref(),
    )
    .await
}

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
    let cursor = (req.body.last_step.clone(), req.body.last_unit.clone());
    let write = || -> Result<(), String> {
        let reviewed: BTreeSet<_> = req.body.reviewed_ids.iter().cloned().collect();
        if draft
            .units
            .iter()
            .any(|q| reviewed.contains(&q.id) && studio_domain::quiz::leaking_question(&draft, q))
        {
            return Err("题干提前揭示答案，不可登记已核对。".into());
        }
        if reviewed.len() != req.body.reviewed_ids.len()
            || req.body.review_bindings.len() != reviewed.len()
            || req.body.bound_ids(id, rev, seq, &draft) != reviewed
        {
            return Err("本段核对记录与项目、版本、原稿或实际读法不匹配；请重新核对。".into());
        }
        if !req.body.matches(&draft) {
            return Err("编排状态与当前草稿不匹配".into());
        }
        let dir = revision_dir(store, id, rev).ok_or("项目版本目录无效")?;
        let prior = edit_fallback(store, id, rev, seq, &draft).or_else(|| {
            seq.checked_sub(1)
                .and_then(|n| generation_edit(store, id, rev, n, &draft.source_sha256))
        });
        images::verify_workspace(store.data_root(), &req.body, &draft, prior.as_ref())?;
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
        // Publish once for this seq; a slow second window cannot silently replace a newer workspace.
        use std::io::Write;
        let path = dir.join(format!("editor.seq{seq}.json"));
        let mut temp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
        temp.write_all(&bytes)
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        match temp.persist_noclobber(&path) {
            Ok(_) => Ok(()),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => {
                if bounded_read(&dir, &format!("editor.seq{seq}.json"), MAX_WORKSPACE).as_deref()
                    == Some(bytes.as_slice())
                {
                    Ok(())
                } else {
                    Err("同序号已有不同的编排记录；请重新打开项目。".into())
                }
            }
            Err(e) => Err(e.to_string()),
        }
    };
    match write() {
        Ok(()) => {
            let effective = revision_dir(store, id, rev)
                .and_then(|dir| saved_cursor(&dir, seq, &draft))
                .unwrap_or(cursor);
            index_cursor(store, id, rev, seq, &effective.0, effective.1.as_deref()).await
        }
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
    async fn fix07_saved_snapshot_rejects_leak_but_old_bad_draft_can_be_reopened_and_repaired() {
        check_early_answer_recovery("正确答案是乙项。").await;
    }
    #[tokio::test]
    async fn r204_direct_snapshot_pause() {
        check_early_answer_recovery("正确答案是，乙项。").await;
    }
    #[tokio::test]
    async fn r204_direct_snapshot_selection() {
        check_early_answer_recovery("本题选乙项。").await;
    }
    #[tokio::test]
    async fn r204_direct_snapshot_reverse() {
        check_early_answer_recovery("乙项就是正确答案。").await;
    }
    async fn check_early_answer_recovery(leak: &str) {
        let temp = tempfile::tempdir().unwrap();
        let store = StudioStore::open(temp.path()).await.unwrap().store;
        let q = "本节选哪项？";
        let opts = ["甲项", "乙项"];
        let answer = "正确答案是乙项。";
        let mut d:DraftCourse=serde_json::from_value(json!({"schema_version":1,"title":"练习","audience":"内部","source_sha256":"a".repeat(64),"page_count":1,
          "chapters":[{"id":1,"title":"练习"}],"core_items":[{"id":"k","page":1,"text":"讲稿"}],"units":[
            {"id":"intro","kind":"lecture","chapter":1,"page":1,"core_ids":["k"],"narration":"开场。"},
            {"id":"q","kind":"question","chapter":1,"page":1,"core_ids":["k"],"question_id":"pair","thinking_ms":6000,"narration":"请作答。","card":{"question":q,"options":opts}},
            {"id":"a","kind":"answer","chapter":1,"page":1,"core_ids":["k"],"question_id":"pair","narration":answer,"card":{"question":q,"options":opts,"answer":"乙项"}}]})).unwrap();
        let id = ok(
            create_in_store(
                &store,
                request(
                    "",
                    0,
                    ProjectCreateBody {
                        title: d.title.clone(),
                        source_sha256: d.source_sha256.clone(),
                        draft: d.clone(),
                    },
                ),
            )
            .await
            .unwrap(),
            1,
        )
        .id;
        d.units[1].narration = leak.to_owned();
        let make_ws = |draft: &DraftCourse, seq| {
            let mut w = workspace();
            w.annotations.clear();
            w.source_slug = None;
            w.reviewed_ids = draft.units.iter().map(|u| u.id.clone()).collect();
            w.bind_test_reviews(&id, 1, seq, draft)
        };
        let saved = save_in_store(&store, request(&id, 1, DraftSaveBody { draft: d.clone() }))
            .await
            .unwrap();
        if let IpcResponse::Ok { .. } = saved {
            ok(
                save_workspace(&store, request(&id, 2, make_ws(&d, 2))).await,
                2,
            );
            let (snap, w, _) = render_snapshot(&store, &id, 1, 2).await.unwrap();
            println!("UNSAFE baseline: saved seq=2, reviews {}/{}, production snapshot positions q={} / think={}ms / a={}",w.reviewed_ids.len(),snap.units.len(),snap.units[1].narration,snap.units[1].thinking_ms,snap.units[2].narration);
            panic!("leaking question accepted");
        }
        failure(saved, "VALIDATION_FAILED");
        // Seed historical bytes via lower storage layer, never via new product validation.
        assert_eq!(store.save_draft(&id, 1, 1, &d).await.unwrap(), 2);
        failure(
            save_workspace(&store, request(&id, 2, make_ws(&d, 2))).await,
            "WORKSPACE_SAVE_FAILED",
        );
        let old = ok(open(&store, request(&id, 2, OpenBody {})).await, 2);
        assert!(!old.read_only);
        assert_eq!(old.draft.units[1].narration, leak);
        assert!(render_snapshot(&store, &id, 1, 2)
            .await
            .err()
            .unwrap()
            .contains("提前揭示"));
        d.units[1].narration = "请比较甲项、乙项。".to_owned();
        ok(
            save_in_store(&store, request(&id, 2, DraftSaveBody { draft: d.clone() }))
                .await
                .unwrap(),
            3,
        );
        ok(
            save_workspace(&store, request(&id, 3, make_ws(&d, 3))).await,
            3,
        );
        let (snap, w, _) = render_snapshot(&store, &id, 1, 3).await.unwrap();
        assert_eq!(w.reviewed_ids.len(), 3);
        assert_eq!(snap.units[1].thinking_ms, 6000);
        assert_eq!(snap.units[2].narration, answer);
        let old_bind = make_ws(&d, 3).review_bindings;
        d.units[2].card.as_mut().unwrap().answer = Some("甲项".into());
        let changed = make_ws(&d, 3);
        assert_ne!(old_bind["q"], changed.review_bindings["q"]);
        d.units[1].card.as_mut().unwrap().options.reverse();
        d.units[2].card.as_mut().unwrap().options.reverse();
        assert_ne!(
            changed.review_bindings["q"],
            make_ws(&d, 3).review_bindings["q"]
        );
        println!("safe: rejected bad direct save, reviewed sidecar and snapshot; old seq2 reopened verbatim; repaired seq3 3/3 reviewed: q -> 6000ms -> a; paired review proof changed on answer/reorder");
        close_fixture_store(store).await;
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
        // Neither a raw historical ID, a wrong unit/source, nor a former revision/seq is proof.
        for invalid_proof in [
            workspace(),
            workspace().bind_test_reviews("another-project", 1, 2, &draft),
            workspace().bind_test_reviews(id, 2, 2, &draft),
            workspace().bind_test_reviews(id, 1, 1, &draft),
        ] {
            failure(
                save_workspace(&store, request(id, 2, invalid_proof)).await,
                "WORKSPACE_SAVE_FAILED",
            );
        }
        let mut wrong_reading = draft.clone();
        wrong_reading.units[0].tts_input = Some("错误读法".to_string());
        failure(
            save_workspace(
                &store,
                request(
                    id,
                    2,
                    workspace().bind_test_reviews(id, 1, 2, &wrong_reading),
                ),
            )
            .await,
            "WORKSPACE_SAVE_FAILED",
        );
        let mut invalid = workspace();
        invalid.reviewed_ids.push("another-course".into());
        failure(
            save_workspace(&store, request(id, 2, invalid)).await,
            "WORKSPACE_SAVE_FAILED",
        );
        assert_eq!(
            ok(
                save_workspace(
                    &store,
                    request(id, 2, workspace().bind_test_reviews(id, 1, 2, &draft))
                )
                .await,
                2
            ),
            2
        );
        let listed = store.list_projects(false).await.unwrap().pop().unwrap();
        assert_eq!(listed.last_step, workspace().last_step);
        assert_eq!(listed.last_unit, workspace().last_unit);
        let receipt_path = revision_dir(&store, id, 1)
            .unwrap()
            .join("editor.seq2.json");
        let original = std::fs::read(&receipt_path).unwrap();
        let (_, _, media_before) = render_snapshot(&store, id, 1, 2).await.unwrap();
        for _ in 0..3 {
            assert_eq!(
                ok(
                    confirm_workspace(&store, request(id, 2, workspace())).await,
                    2
                ),
                2
            );
        }
        let mut cursor = workspace();
        cursor.last_unit = None;
        cursor.last_step = "intake".into();
        assert_eq!(
            ok(confirm_workspace(&store, request(id, 2, cursor)).await, 2),
            2
        );
        let indexed = store.list_projects(false).await.unwrap().pop().unwrap();
        assert_eq!(indexed.last_step, "intake");
        assert_eq!(indexed.last_unit, None);
        assert_eq!(indexed.updated_at, listed.updated_at);
        let resumed = ok(open(&store, request(id, 0, OpenBody {})).await, 2);
        assert_eq!(resumed.project.last_step, "intake");
        assert_eq!(resumed.project.last_unit, None);
        assert_eq!(
            render_snapshot(&store, id, 1, 2).await.unwrap().2,
            media_before
        );
        assert_eq!(std::fs::read(&receipt_path).unwrap(), original);
        failure(
            confirm_workspace(&store, request(id, 1, workspace())).await,
            "REVISION_CONFLICT",
        );
        // The first native write may have succeeded before the caller received its ack.
        assert_eq!(
            ok(
                save_workspace(
                    &store,
                    request(id, 2, workspace().bind_test_reviews(id, 1, 2, &draft))
                )
                .await,
                2
            ),
            2
        );
        assert_eq!(std::fs::read(&receipt_path).unwrap(), original);
        let repeated = store.list_projects(false).await.unwrap().pop().unwrap();
        assert_eq!(
            (repeated.last_step, repeated.last_unit),
            ("intake".into(), None)
        );
        // A legacy receipt may supply placement, but not stale proof or eligibility.
        let mut legacy: serde_json::Value = serde_json::from_slice(&original).unwrap();
        legacy["workspace"]
            .as_object_mut()
            .unwrap()
            .remove("review_bindings");
        std::fs::write(&receipt_path, serde_json::to_vec(&legacy).unwrap()).unwrap();
        let old = ok(open(&store, request(id, 0, OpenBody {})).await, 2);
        assert!(old.deck.is_some() && old.workspace.unwrap().reviewed_ids.is_empty());
        assert!(render_snapshot(&store, id, 1, 2).await.is_err());
        std::fs::write(&receipt_path, &original).unwrap();
        assert_eq!(
            ok(
                confirm_workspace(&store, request(id, 2, workspace())).await,
                2
            ),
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
        reordered_manual(None).await;
    }
    #[tokio::test]
    async fn reordered_deck_manual_png_fork_rejects_damage_without_switching() {
        reordered_manual(Some(Scenario::Fork)).await;
    }
    #[tokio::test]
    async fn r2_01_reopens_after_rejected_review() {
        reordered_manual(Some(Scenario::LegacyGap)).await;
    }
    #[tokio::test]
    async fn r2_01_reopens_with_slides_directory_unavailable() {
        reordered_manual(Some(Scenario::MissingDir)).await;
    }
    #[tokio::test]
    async fn r2_01_exact_two_phase_input() {
        reordered_manual(Some(Scenario::Modern)).await;
    }
    #[derive(Copy, Clone, Eq, PartialEq)]
    enum Scenario {
        Fork,
        LegacyGap,
        MissingDir,
        Modern,
    }
    async fn reordered_manual(scenario: Option<Scenario>) {
        let test_fork = scenario == Some(Scenario::Fork);
        use crate::{decode_base64_std, encode_base64_std, import_deck, DeckImportBytesBody};
        const WIDE: &str = "iVBORw0KGgoAAAANSUhEUgAAABAAAAAJCAIAAAC0SDtlAAAADklEQVR4nGNgGAVDEgAAAbkAAftY4pIAAAAASUVORK5CYII=";
        const STANDARD: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAADCAIAAAA7ljmRAAAADElEQVR4nGNgIAoAAAAnAAHKRxGqAAAAAElFTkSuQmCC";
        let parent = std::env::temp_dir().canonicalize().unwrap();
        let name = format!(
            "studio-images-{}-{}",
            std::process::id(),
            uuid::Uuid::new_v4()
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
        assert!(parsed
            .slides
            .iter()
            .all(|slide| slide.has_staticized_animation));
        let dir = deck_dir(&root, "deck-test").unwrap();
        let first = BTreeSet::from([1u32]);
        let second = BTreeSet::from([2u32]);
        // Native verified static frame can be rendered even if another animated
        // page is missing or corrupt; entire course or that missing page fail.
        assert!(images::production_images(&dir, &parsed, &BTreeMap::new(), Some(&first)).is_ok());
        assert!(
            images::production_images(&dir, &parsed, &BTreeMap::new(), Some(&second))
                .unwrap_err()
                .contains("第 2 页")
        );
        assert!(
            images::production_images(&dir, &parsed, &BTreeMap::new(), None)
                .unwrap_err()
                .contains("第 2 页")
        );
        // An intact PNG is not proof that it belongs to this logical slide.
        let original = dir.join("slides/slide_001.png");
        std::fs::write(&original, decode_base64_std(STANDARD).unwrap()).unwrap();
        let mut reopened = checked_deck(&dir, &sha).unwrap();
        images::attach(&dir, &mut reopened, &BTreeMap::new());
        assert!(reopened.slides[0].missing_image);
        assert!(reopened.slides[0].image_data_url.is_none());
        assert!(images::production_images(&dir, &parsed, &BTreeMap::new(), Some(&first)).is_err());
        std::fs::write(&original, decode_base64_std(WIDE).unwrap()).unwrap();
        images::attach(&dir, &mut reopened, &BTreeMap::new());
        assert!(!reopened.slides[0].missing_image);
        #[cfg(windows)]
        {
            // Stamp proof during a second, complete synthetic COM import. Do not
            // mint proof for the reopened first import or manually chosen images.
            let full = |slug: &str| {
                request(
                    "",
                    0,
                    DeckImportBytesBody {
                        file_name: "虚构.pptx".into(),
                        project_slug: slug.to_owned(),
                        bytes_base64: encode_base64_std(&src),
                    },
                )
            };
            let IpcResponse::Ok { .. } = import_deck(&root, full("deck-full"), |dir, _| {
                std::fs::create_dir(dir.join("slides")).unwrap();
                for (name, data) in [("slide_001.png", WIDE), ("slide_002.png", STANDARD)] {
                    std::fs::write(
                        dir.join("slides").join(name),
                        decode_base64_std(data).unwrap(),
                    )
                    .unwrap();
                }
            }) else {
                panic!("full synthetic import failed");
            };
            let query = |slug: &str| {
                serde_json::from_value(json!({"source_slug":slug,"source_sha256":sha})).unwrap()
            };
            let rawpack = page_pack::export(&root, query("deck-full")).unwrap();
            assert!(page_pack::export(&root, query("deck-test")).is_err());
            let import_pack = |pack: &str, digest: &str| {
                page_pack::import(
                    &root,
                    serde_json::from_value(
                        json!({"pack":pack,"source_slug":"deck-test","source_sha256":digest}),
                    )
                    .unwrap(),
                )
            };
            assert!(import_pack(&rawpack, &"0".repeat(64)).is_err());
            let mut tampered = decode_base64_std(&rawpack).unwrap();
            *tampered.last_mut().unwrap() ^= 1;
            assert!(import_pack(&encode_base64_std(&tampered), &sha).is_err());
            let a = import_pack(&rawpack, &sha).unwrap();
            assert_eq!(a.len(), 2);
            assert_eq!((a[0].page, a[0].slide_id), (1, 822));
            assert_eq!((a[1].page, a[1].slide_id), (2, 263));
            let restored: BTreeMap<_, _> = a.iter().map(|a| (a.page, a.sha.clone())).collect();
            assert!(images::production_images(&dir, &parsed, &restored, None).is_ok());
            assert!(images::production_images(&dir, &parsed, &BTreeMap::new(), None).is_err());
        }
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
                        draft: draft.clone(),
                    },
                ),
            )
            .await
            .unwrap(),
            1,
        );
        let id = &project.id;
        let mut selected = workspace().bind_test_reviews(id, 1, 1, &draft);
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
        let only =
            render_selected_images(&root, &selected, &restored.draft, Some(&second)).unwrap();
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
        std::fs::write(&asset, decode_base64_std(WIDE).unwrap()).unwrap();
        assert!(render_images(&root, &selected, &restored.draft)
            .unwrap_err()
            .contains("第 2 页"));
        let damaged = ok(open(&store, request(id, 0, OpenBody {})).await, 1);
        let pages = damaged.deck.unwrap().slides;
        assert!(
            !pages[0].missing_image && pages[1].missing_image && pages[1].image_data_url.is_none()
        );
        assert_eq!(damaged.draft.units[1].narration, "正文");
        // FIX-01: page 1 has a valid native render AND a different selected manual PNG.
        std::fs::write(&asset, decode_base64_std(STANDARD).unwrap()).unwrap();
        let manual = images::stage(&root, image(822, 1, STANDARD, &sha)).unwrap();
        let mut base = draft.clone();
        let mut seq = 1;
        while seq < 9 {
            base.audience = format!("synthetic {seq}");
            seq = store.save_draft(id, 1, seq, &base).await.unwrap();
        }
        selected.slide_images.insert(1, manual.sha256.clone());
        selected = selected.bind_test_reviews(id, 1, seq, &base);
        ok(
            save_workspace(&store, request(id, seq, selected.clone())).await,
            seq,
        );
        if test_fork {
            // An earlier release's issued review remains valid for identical verified bytes,
            // but its reading-only proof cannot certify a newly written manual selection.
            let old_proof = selected
                .reading_identity(id, 1, seq, &base, &base.units[0])
                .to_string();
            assert_ne!(selected.review_bindings["intro"], old_proof);
            let mut legacy = selected.clone();
            legacy.review_bindings.insert("intro".into(), old_proof);
            failure(
                save_workspace(&store, request(id, seq, legacy.clone())).await,
                "WORKSPACE_SAVE_FAILED",
            );
            let path = revision_dir(&store, id, 1)
                .unwrap()
                .join("editor.seq9.json");
            let mut old: WorkspaceFile =
                serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
            old.workspace = legacy;
            atomic_write(&path, &serde_json::to_vec(&old).unwrap()).unwrap();
            let intact = ok(open(&store, request(id, 0, OpenBody {})).await, 9);
            assert_eq!(intact.workspace.unwrap().reviewed_ids, ["intro"]);
        }
        std::fs::write(
            dir.join(format!("slides/manual_001_{}.png", manual.sha256)),
            b"broken fixture",
        )
        .unwrap();
        let damaged = ok(open(&store, request(id, 0, OpenBody {})).await, seq);
        assert!(damaged.deck.unwrap().slides[0].missing_image);
        if test_fork {
            let result = migration::fork(&store, request(id, 9, migration::ForkBody {})).await;
            assert!(matches!(result, IpcResponse::Err { .. }));
            close_fixture_store(store).await;
            let reopened = StudioStore::open(&root).await.unwrap().store;
            let old = ok(open(&reopened, request(id, 0, OpenBody {})).await, 9);
            assert!(
                old.workspace.unwrap().reviewed_ids.is_empty()
                    && old.deck.unwrap().slides[0].missing_image
            );
            std::fs::write(
                dir.join(format!("slides/manual_001_{}.png", manual.sha256)),
                decode_base64_std(STANDARD).unwrap(),
            )
            .unwrap();
            let copy = migration::fork(&reopened, request(id, 9, migration::ForkBody {})).await;
            let IpcResponse::Ok {
                data,
                revision: Some(2),
                draft_seq: Some(1),
                ..
            } = copy
            else {
                panic!("repaired source must fork to v2")
            };
            let w = data.workspace.unwrap();
            assert!(
                w.reviewed_ids.is_empty() && w.review_bindings.is_empty() && w.speaker_id.is_none()
            );
            assert_eq!(w.slide_images[&1], manual.sha256);
            assert!(!data.workspace_recovery && !data.deck.unwrap().slides[0].missing_image);
            println!("R02 same v1/seq9: broken=refused stayed v1; repaired=v2/seq1 selected={} reviews=0 deck=present",manual.sha256);
            close_fixture_store(reopened).await;
            std::fs::remove_dir_all(child(&parent, &name).unwrap()).unwrap();
            return;
        }
        if scenario == Some(Scenario::Modern) {
            let mut w = damaged.workspace.unwrap();
            w.reviewed_ids = vec!["intro".into()];
            assert_eq!(
                ok(
                    crate::save_checked_in_store(
                        &store,
                        request(
                            id,
                            9,
                            DraftSaveBody {
                                draft: base.clone()
                            }
                        ),
                        true,
                        Some(w.clone())
                    )
                    .await
                    .unwrap(),
                    10
                ),
                10
            );
            let rejected = w.clone().bind_test_reviews(id, 1, 10, &base);
            failure(
                save_workspace(&store, request(id, 10, rejected.clone())).await,
                "WORKSPACE_SAVE_FAILED",
            );
            let gap = ok(open(&store, request(id, 0, OpenBody {})).await, 10);
            assert!(
                gap.workspace_recovery
                    && gap.workspace.unwrap().reviewed_ids.is_empty()
                    && gap.deck.unwrap().slides[0].missing_image
            );
            base.audience = "新班次".into();
            w.reviewed_ids.clear();
            w.review_bindings.clear();
            assert_eq!(
                ok(
                    crate::save_checked_in_store(
                        &store,
                        request(
                            id,
                            10,
                            DraftSaveBody {
                                draft: base.clone()
                            }
                        ),
                        false,
                        Some(w.clone())
                    )
                    .await
                    .unwrap(),
                    11
                ),
                11
            );
            ok(save_workspace(&store, request(id, 11, w.clone())).await, 11);
            failure(
                save_workspace(&store, request(id, 10, rejected)).await,
                "REVISION_CONFLICT",
            );
            close_fixture_store(store).await;
            let db = StudioStore::open(&root).await.unwrap().store;
            let actual = ok(open(&db, request(id, 0, OpenBody {})).await, 11);
            let got = actual.workspace.unwrap();
            assert_eq!(actual.draft.audience, "新班次");
            assert!(
                !actual.workspace_recovery
                    && actual.deck.unwrap().slides[0].missing_image
                    && got.reviewed_ids.is_empty()
            );
            assert_eq!(got.slide_images[&1], manual.sha256);
            assert!(
                render_snapshot(&db, id, 1, 11).await.is_err()
                    && render_images(&root, &got, &base).is_err()
            );
            println!("current full IPC payload readback: v1 [seq10 reviewed intro: rejected] [seq11 audience=新班次 selected={} reviewed=0 missing=true] late seq10 refused",manual.sha256);
            close_fixture_store(db).await;
            std::fs::remove_dir_all(child(&parent, &name).unwrap()).unwrap();
            return;
        }
        if matches!(scenario, Some(Scenario::LegacyGap | Scenario::MissingDir)) {
            let missing_dir = scenario == Some(Scenario::MissingDir);
            let mut w = damaged.workspace.unwrap();
            if missing_dir {
                std::fs::rename(dir.join("slides"), dir.join("offline-slides")).unwrap();
            } else {
                w.reviewed_ids = vec!["intro".into()];
            }
            base.audience = "新班次".into();
            // Replay a legacy split publication: no current canonical sidecar.
            let next = store.save_draft(id, 1, seq, &base).await.unwrap();
            w = w.bind_test_reviews(id, 1, next, &base);
            for _ in 0..2 {
                failure(
                    save_workspace(&store, request(id, next, w.clone())).await,
                    "WORKSPACE_SAVE_FAILED",
                );
            }
            close_fixture_store(store).await;
            let db = StudioStore::open(&root).await.unwrap().store;
            let opened = ok(open(&db, request(id, 0, OpenBody {})).await, next);
            println!(
                "after reopen: v{} seq={next} audience={} workspace={} deck={}",
                opened.project.active_rev,
                opened.draft.audience,
                opened.workspace.is_some(),
                opened.deck.is_some()
            );
            assert_eq!(opened.draft.audience, "新班次");
            assert!(opened.workspace_recovery);
            let recovered = opened
                .workspace
                .expect("editable workspace must remain recoverable");
            assert_eq!(recovered.slide_images.get(&1), Some(&manual.sha256));
            assert!(recovered.reviewed_ids.is_empty() && recovered.review_bindings.is_empty());
            assert!(opened.deck.unwrap().slides[0].missing_image);
            assert!(render_snapshot(&db, id, 1, next).await.is_err());
            if missing_dir {
                std::fs::rename(dir.join("offline-slides"), dir.join("slides")).unwrap();
            }
            ok(
                save_workspace(&db, request(id, next, recovered.clone())).await,
                next,
            );
            assert!(render_images(&root, &recovered, &base).is_err());
            println!(
                "legacy recovery: v1 seq={next} selected={} reviews={:?} missing=true",
                manual.sha256, recovered.reviewed_ids
            );

            // The real two-call client sends new edits with its draft, then the
            // process is interrupted before sending the canonical workspace.
            let mut edit = recovered;
            edit.teaching_style = "concise".into();
            edit.annotations[0].label = "本轮新标注".into();
            edit.reviewed_ids = vec!["intro".into()]; // untrusted pre-confirmation claim
            edit.speaker_id = Some("unconfirmed-speaker".into());
            edit.speaker_rev = Some(1);
            let newseq = next + 1;
            assert_eq!(
                ok(
                    crate::save_checked_in_store(
                        &db,
                        request(
                            id,
                            next,
                            DraftSaveBody {
                                draft: base.clone()
                            }
                        ),
                        true,
                        Some(edit.clone())
                    )
                    .await
                    .unwrap(),
                    newseq
                ),
                newseq
            );
            close_fixture_store(db).await;
            let db = StudioStore::open(&root).await.unwrap().store;
            let resumed = ok(open(&db, request(id, 0, OpenBody {})).await, newseq);
            assert!(resumed.workspace_recovery && resumed.deck.unwrap().slides[0].missing_image);
            let mut latest = resumed.workspace.unwrap();
            assert_eq!(latest.annotations[0].label, "本轮新标注");
            assert_eq!(latest.teaching_style, "concise");
            assert_eq!(latest.slide_images[&1], manual.sha256);
            assert!(latest.reviewed_ids.is_empty() && latest.speaker_id.is_none());
            failure(
                save_workspace(&db, request(id, next, latest.clone())).await,
                "REVISION_CONFLICT",
            );
            let false_review = edit.bind_test_reviews(id, 1, newseq, &base);
            failure(
                save_workspace(&db, request(id, newseq, false_review)).await,
                "WORKSPACE_SAVE_FAILED",
            );
            let mut forgery = latest.clone();
            forgery.slide_images.insert(1, "b".repeat(64));
            failure(
                crate::save_checked_in_store(
                    &db,
                    request(
                        id,
                        newseq,
                        DraftSaveBody {
                            draft: base.clone(),
                        },
                    ),
                    true,
                    Some(forgery),
                )
                .await
                .unwrap(),
                "WORKSPACE_SAVE_FAILED",
            );
            latest.last_step = "script".into();
            for _ in 0..2 {
                ok(
                    save_workspace(&db, request(id, newseq, latest.clone())).await,
                    newseq,
                );
            }
            let confirmed = ok(open(&db, request(id, 0, OpenBody {})).await, newseq);
            assert!(
                !confirmed.workspace_recovery && confirmed.deck.unwrap().slides[0].missing_image
            );
            assert!(render_snapshot(&db, id, 1, newseq).await.is_err());
            println!("journal and repeated ack: v1 seq={newseq} selected={} latestAnnotation={} reviewed=0 speaker=none late=refused source=present missing=true",manual.sha256,latest.annotations[0].label);
            close_fixture_store(db).await;
            std::fs::remove_dir_all(child(&parent, &name).unwrap()).unwrap();
            return;
        }
        let mut w = damaged.workspace.unwrap();
        let reviewed = w.reviewed_ids.clone();
        base.audience = "新学员".into();
        let next = store.save_draft(id, 1, seq, &base).await.unwrap();
        assert_eq!(next, 10);
        w.reviewed_ids.clear();
        w.review_bindings.clear();
        let save = save_workspace(&store, request(id, next, w.clone())).await;
        // Even a rejected copy must leave the original, complete revision active.
        let f = migration::fork(&store, request(id, next, migration::ForkBody {})).await;
        let reopened = open(&store, request(id, 0, OpenBody {})).await;
        eprintln!(
            "FIX01 reviewed={reviewed:?}, save={:?}, fork={:?}, reopened={:?}",
            matches!(save, IpcResponse::Ok { .. }),
            matches!(f, IpcResponse::Ok { .. }),
            match &reopened {
                IpcResponse::Ok { revision, data, .. } => (revision, data.workspace.is_some()),
                _ => (&None, false),
            }
        );
        assert!(reviewed.is_empty());
        ok(save, next);
        assert!(matches!(f, IpcResponse::Err { .. }));
        let restored = ok(reopened, next);
        assert_eq!(restored.draft.audience, "新学员");
        assert_eq!(restored.workspace.unwrap().slide_images[&1], manual.sha256);
        assert!(restored.deck.unwrap().slides[0].missing_image);
        assert!(render_images(&root, &w, &base).is_err());
        close_fixture_store(store).await;
        let verified = child(&parent, &name).unwrap();
        assert_eq!(verified, root);
        std::fs::remove_dir_all(verified).unwrap();
    }
}
