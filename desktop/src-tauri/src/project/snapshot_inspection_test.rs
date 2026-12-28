//! Explicit, read-only F1b snapshot inspection. Never open the historical database as a live store.
use super::*;
use crate::native_checkpoint::{self, Kind};
use studio_export::{media_bundle_sha256, MachineReview, MediaPlan};

#[derive(Deserialize)]
struct Receipt {
    plan: MediaPlan,
    dir: String,
    machine: MachineReview,
}

#[cfg(windows)]
#[test]
#[ignore = "requires an independently recovered, synthetic F1b example"]
fn independent_f1b_inspection() {
    let root = PathBuf::from(std::env::var_os("STUDIO_FIX02_INSPECTION").unwrap())
        .canonicalize()
        .unwrap();
    assert!(root.join("library.snapshot.sqlite").is_file());
    assert!(!root.join("library.sqlite").exists());
    let dir = root.join("projects/demo/versions/v0001");
    let draft: DraftCourse =
        serde_json::from_slice(&std::fs::read(dir.join("draft.json")).unwrap()).unwrap();
    validate_draft(&draft).unwrap();
    let e: WorkspaceFile =
        serde_json::from_slice(&std::fs::read(dir.join("editor.seq1.json")).unwrap()).unwrap();
    assert_eq!((e.project_id.as_str(), e.revision, e.seq), ("demo", 1, 1));
    assert_eq!(
        e.draft_sha,
        sha256_hex(&serde_json::to_vec(&draft).unwrap())
    );
    assert!(e.workspace.matches(&draft));
    let deck = restore_deck(&root, &e.workspace, &draft).unwrap();
    let missing: Vec<_> = deck.slides.iter().map(|s| s.missing_image).collect();
    assert_eq!(missing, [false, false, true, true]);
    let r: Receipt = native_checkpoint::read(&root, Kind::Production, "demo").unwrap();
    assert_eq!((r.plan.revision, r.plan.draft_seq), (1, 1));
    let files = native_checkpoint::restored_outputs(&root, "productions", &r.plan, &r.dir).unwrap();
    assert_eq!(files.len(), 4);
    assert_eq!(
        media_bundle_sha256(&r.plan, &files).unwrap(),
        r.machine.media_bundle_sha256
    );
    assert!(!r.machine.passed);
    println!("native draft, original and manual image, missing pages 3,4, DPAPI and four-file bundle independently verified; no approval");
}

/// Exercise the same paired native commands as the editor, then use the shipped backup CLI.
/// The explicit input is the already-inspected *synthetic F1b* tree, never a user's library.
#[cfg(windows)]
#[tokio::test]
#[ignore = "requires an independently recovered synthetic F1b tree and Python on PATH"]
async fn r2_02_modern_paired_save_snapshot() {
    use crate::{create_in_store, save_checked_in_store, DraftSaveBody, ProjectCreateBody};
    use std::{fs, process::Command};
    fn req<T>(id: &str, seq: u32, body: T) -> IpcRequest<T> {
        IpcRequest {
            v: IPC_PROTOCOL_VERSION,
            request_id: "r2-02-fiction".into(),
            project_id: Some(id.to_owned()),
            base_revision: Some(1),
            draft_seq: Some(seq),
            body,
        }
    }
    fn ok<T>(reply: IpcResponse<T>) -> T {
        match reply {
            IpcResponse::Ok { data, .. } => data,
            IpcResponse::Err { error, .. } => panic!("synthetic save failed: {error:?}"),
        }
    }
    let fixture = PathBuf::from(std::env::var_os("STUDIO_FIX02_INSPECTION").unwrap());
    let temp = tempfile::tempdir().unwrap();
    let src = temp.path().join("synthetic-new");
    fs::create_dir(&src).unwrap();
    let working_deck = src.join("decks/deck-demo");
    fs::create_dir_all(working_deck.join("slides")).unwrap();
    let draft_path = fixture.join("projects/demo/versions/v0001");
    let mut draft: DraftCourse =
        serde_json::from_slice(&fs::read(draft_path.join("draft.json")).unwrap()).unwrap();
    let old: WorkspaceFile =
        serde_json::from_slice(&fs::read(draft_path.join("editor.seq1.json")).unwrap()).unwrap();
    let workspace = unsigned(old.workspace);
    for name in [
        "source.index.json",
        "source.pptx",
        "native.images.json",
        "slides/slide_002.png",
    ] {
        fs::copy(
            fixture.join("decks/deck-demo").join(name),
            working_deck.join(name),
        )
        .unwrap();
    }
    let manual = images::asset_name(1, &workspace.slide_images[&1]);
    fs::copy(
        fixture.join("decks/deck-demo/slides").join(&manual),
        working_deck.join("slides").join(&manual),
    )
    .unwrap();
    let store = StudioStore::open(&src).await.unwrap().store;
    let id = ok(create_in_store(
        &store,
        req(
            "",
            0,
            ProjectCreateBody {
                title: draft.title.clone(),
                source_sha256: draft.source_sha256.clone(),
                draft: draft.clone(),
            },
        ),
    )
    .await
    .unwrap())
    .id;
    draft.audience.push_str(" R2-02");
    let seq = ok(save_checked_in_store(
        &store,
        req(
            &id,
            1,
            DraftSaveBody {
                draft: draft.clone(),
            },
        ),
        false,
        Some(workspace.clone()),
    )
    .await
    .unwrap());
    assert_eq!(seq, 2);
    let ver = format!("projects/{id}/versions/v0001");
    assert!(src.join(&ver).join("editor.recovery.slot0.json").is_file());
    let gap = ok(open(&store, req(&id, 0, OpenBody {})).await);
    assert!(gap.workspace_recovery && gap.deck.is_some());
    let cli = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/upgrade_snapshot.py");
    let snap = |cmd: &str, from: &Path, to: &Path, receipt: Option<&str>| {
        let mut cmdline = Command::new("python");
        cmdline.args(["-I","-B","-X","utf8"]).arg("-c")
            .arg("import runpy,sys; from pathlib import Path; sys.path.insert(0,str(Path(sys.argv[1]).parent)); sys.argv=sys.argv[1:]; runpy.run_path(sys.argv[0],run_name='__main__')")
            .arg(&cli).arg(cmd).arg(from).arg(to);
        if let Some(s) = receipt {
            cmdline.arg(s);
        }
        let out = cmdline.output().unwrap();
        println!(
            "CLI {cmd} exit={:?}; {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
                .lines()
                .last()
                .unwrap_or("")
        );
        out
    };
    let declined = temp.path().join("gap-copy");
    let gap_result = snap("capture", &src, &declined, None);
    assert!(String::from_utf8_lossy(&gap_result.stderr).contains("finish saving"));
    assert!(!gap_result.status.success() && !declined.exists());
    ok(save_workspace(&store, req(&id, seq, workspace)).await);
    store.pool().close().await;
    drop(store);
    let cap = temp.path().join("cap");
    let out = temp.path().join("inspection");
    let captured = snap("capture", &src, &cap, None);
    assert!(captured.status.success(), "{:?}", captured.stderr);
    let receipt = std::str::from_utf8(&captured.stdout).unwrap().trim();
    fs::rename(&src, temp.path().join("hidden")).unwrap();
    assert!(snap("inspect", &cap, &out, Some(receipt)).status.success());
    assert!(!out.join("library.sqlite").exists());
    let edited: WorkspaceFile =
        serde_json::from_slice(&fs::read(out.join(&ver).join("editor.seq2.json")).unwrap())
            .unwrap();
    let loaded: DraftCourse =
        serde_json::from_slice(&fs::read(out.join(&ver).join("draft.json")).unwrap()).unwrap();
    assert_eq!(edited.seq, 2);
    assert_eq!(edited.project_id, id);
    assert!(
        edited.workspace.reviewed_ids.is_empty()
            && edited.workspace.speaker_id.is_none()
            && edited.workspace.matches(&loaded)
    );
    let read = restore_deck(&out, &edited.workspace, &loaded).unwrap();
    assert_eq!(
        read.slides
            .iter()
            .map(|s| s.missing_image)
            .collect::<Vec<_>>(),
        [false, false, true, true]
    );
    println!("paired draft+unsigned editor recovered natively as unsigned before canonical save; backup refused gap; after finish new seq=2 source and selected page reopened without grants or signoff");
}
