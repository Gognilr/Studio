//! Native course input boundary: saved project snapshot, reviewed unit set,
//! content-addressed source page images and the currently authorized local voice.
use crate::{project, AppState};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use studio_domain::{sha256_hex, DraftCourse, UnitKind, VoiceTone};
use studio_engine::voice::{
    production_media_tools, production_quiz_tools, synthesize_course_unit, CourseVoiceControls,
    VoiceMode, VoiceOutput, VoiceRequest,
};
use studio_media::motion::{render_motion, MotionBoard, MotionBoardItem, MotionMark, MotionScene};
use studio_media::native_render::{RelativeCue, RenderScene};
use studio_media::quiz_card::{render_quiz_card, QuizCard, QuizStage};

pub(crate) struct PreparedCourse {
    pub draft: DraftCourse,
    pub scenes: Vec<RenderScene>,
    pub ffmpeg: PathBuf,
    pub ffprobe: PathBuf,
    pub plan_sha: String,
}

pub(crate) struct Inputs {
    pub(crate) draft: DraftCourse,
    images: BTreeMap<u32, Vec<u8>>,
    motion: BTreeMap<String, MotionSpec>,
    pub(crate) speaker_id: String,
    pub(crate) speaker_rev: u32,
    pub(crate) snapshot_sha: String,
    pub(crate) plan_sha: String,
}

// Use the same expansion as synthesis (including glossary rules), before starting any worker.
fn check_question_speech(
    d: &DraftCourse,
    u: &studio_domain::DraftUnit,
    glossary: &str,
) -> Result<(), String> {
    let pair = studio_domain::quiz::answer_card(d, u).zip(u.card.as_ref());
    let check_quiz_text = |text: &str| -> Result<(), String> {
        let Some((paired, card)) = pair else {
            return Ok(());
        };
        let answer = paired.answer.as_deref().ok_or("讲评缺少正确选项")?;
        studio_media::validate_quiz_pair(&studio_media::QuizPairCheck {
            question_narration: text.to_owned(),
            question_options: card.options.clone(),
            answer_options: paired.options.clone(),
            answer_key: answer.to_owned(),
        })
        .map_err(|_| format!("第 {} 页语段 {} 提前揭示答案，请分到讲评段。", u.page, u.id))
    };
    let reading = u.tts_input.as_deref().unwrap_or(&u.narration);
    if let Some((_, card)) = pair {
        check_quiz_text(&card.question)?;
        check_quiz_text(&u.narration)?;
        if reading != u.narration {
            check_quiz_text(reading)?;
        }
    }
    // Preserve the independent source/reading facts guard. Then inspect the
    // exact post-glossary voice text, not just the author's unexpanded field.
    let plan = studio_media::speech::plan_course_text(&u.narration, reading, glossary, u.speed)
        .map_err(|e| format!("第 {} 页语段 {}：{e}", u.page, u.id))?;
    if pair.is_some() {
        let spoken = plan
            .units
            .iter()
            .map(|s| s.tts_input.as_str())
            .collect::<String>();
        if spoken != reading {
            check_quiz_text(&spoken)?;
        }
    }
    Ok(())
}

fn support(draft: &DraftCourse) -> Result<(), String> {
    let pages: BTreeSet<_> = draft
        .units
        .iter()
        .filter(|u| !matches!(u.kind, UnitKind::Question | UnitKind::Answer))
        .map(|u| u.page)
        .collect();
    if pages != (1..=draft.page_count).collect() {
        return Err("存在没有普通讲稿语段的课件页，问答卡不能取代整页原始内容；请补齐讲稿".into());
    }
    let gaps = studio_director::outline::verify_outline_coverage(draft);
    if !gaps.is_empty() {
        return Err(format!(
            "第 {} 页核心要点未覆盖：{}",
            gaps[0].page, gaps[0].core_id
        ));
    }
    for u in &draft.units {
        let quiz = matches!(u.kind, UnitKind::Question | UnitKind::Answer);
        if quiz != u.card.is_some() {
            return Err(format!(
                "第 {} 页语段 {} 问答卡与段类型不一致",
                u.page, u.id
            ));
        }
        if u.visual.as_ref().is_some_and(|v| v.image.is_some()) {
            return Err(format!(
                "第 {} 页语段 {} 的替换图不是已授权的课件页图，未渲染",
                u.page, u.id
            ));
        }
        if quiz
            && u.visual
                .as_ref()
                .is_some_and(|v| !v.marks.is_empty() || v.board.is_some())
        {
            return Err(format!(
                "第 {} 页语段 {} 问答卡与原课件标注/板书不能混用，请拆为独立语段",
                u.page, u.id
            ));
        }
        if u.reference != VoiceTone::Neutral {
            return Err(format!(
                "第 {} 页语段 {} 的语气没有对应的本机授权录音，未渲染",
                u.page, u.id
            ));
        }
        check_question_speech(draft, u, "")?;
    }
    Ok(())
}

struct MotionSpec {
    marks: Vec<MotionMark>,
    board: Option<MotionBoard>,
    manual_mark_offset: usize,
}
impl MotionSpec {
    fn has_motion(&self) -> bool {
        !self.marks.is_empty() || self.board.is_some()
    }
}

fn validate_anchor(
    narration: &str,
    anchor: Option<&str>,
    start_ms: Option<u32>,
) -> Result<(), String> {
    if let Some(a) = anchor {
        if a.trim().is_empty() {
            return Err("标注触发词不能为空".into());
        }
        let count = narration
            .char_indices()
            .filter(|(i, _)| narration[*i..].starts_with(a))
            .count();
        if count == 0 {
            return Err(format!("触发词「{a}」不在当前讲稿中"));
        }
        if count > 1 && start_ms.is_none() {
            return Err(format!("触发词「{a}」出现多次，请改用唯一语句或明确时间"));
        }
    } else if start_ms.is_none() {
        return Err("标注或板书缺少实际触发词/开始时间".into());
    }
    Ok(())
}

fn motion_spec(
    u: &studio_domain::DraftUnit,
    annotations: &[project::Annotation],
) -> Result<MotionSpec, String> {
    let mut marks = Vec::new();
    let mut board = None;
    if let Some(v) = &u.visual {
        for m in &v.marks {
            validate_anchor(&u.narration, m.anchor.as_deref(), m.start_ms)?;
            let [x, y, w, h] = m.r#box;
            marks.push(MotionMark {
                kind: m.kind.as_str().to_owned(),
                color: m.color.clone(),
                box_norm: [x / 1920.0, y / 1080.0, w / 1920.0, h / 1080.0],
                anchor: m.anchor.clone(),
                start_ms: m.start_ms,
                draw_ms: m.draw_ms,
                end_ms: m.end_ms,
            });
        }
        if let Some(b) = &v.board {
            let mut items = Vec::new();
            for item in &b.items {
                validate_anchor(&u.narration, item.anchor.as_deref(), item.start_ms)?;
                items.push(MotionBoardItem {
                    text: item.text.clone(),
                    anchor: item.anchor.clone(),
                    start_ms: item.start_ms,
                    draw_ms: item.draw_ms,
                    end_ms: item.end_ms,
                });
            }
            board = Some(MotionBoard {
                title: b.title.clone(),
                flow: b.flow,
                items,
            });
        }
    }
    let manual_mark_offset = marks.len();
    for a in annotations.iter().filter(|a| a.unit_id == u.id) {
        if a.page != u.page
            || a.w <= 0.0
            || a.h <= 0.0
            || a.x < 0.0
            || a.y < 0.0
            || a.x + a.w > 1.0 + 1e-8
            || a.y + a.h > 1.0 + 1e-8
        {
            return Err(format!("编排标注 {} 不在当前页可见区域", a.label));
        }
        // Legacy saved annotations without kind are rendered as circle by
        // PreviewPlayer; preserve that documented display behavior.
        let kind = a.kind.clone().unwrap_or_else(|| "circle".into());
        if !matches!(
            kind.as_str(),
            "circle" | "underline" | "highlight" | "arrow"
        ) {
            return Err(format!("编排标注 {} 类型不支持", a.label));
        }
        // Deliberately empty workspace trigger means the beginning of this
        // segment, not a made-up textual match. AI-authored visual actions
        // above retain their strict anchor/time contract.
        let trigger = a.trigger_word.trim();
        let (anchor, start_ms) = if trigger.is_empty() {
            (None, Some(0))
        } else {
            (Some(trigger.to_owned()), None)
        };
        validate_anchor(&u.narration, anchor.as_deref(), start_ms)?;
        let color = match kind.as_str() {
            "highlight" => "d97706",
            "arrow" => "16794b",
            _ => "c96442",
        };
        marks.push(MotionMark {
            kind,
            color: color.into(),
            box_norm: [a.x, a.y, a.w, a.h],
            anchor,
            start_ms,
            draw_ms: 1000,
            end_ms: None,
        });
    }
    if matches!(u.kind, UnitKind::Question | UnitKind::Answer)
        && (!marks.is_empty() || board.is_some())
    {
        return Err("问答卡与原页标注或板书不能混用，请拆分语段".into());
    }
    Ok(MotionSpec {
        marks,
        board,
        manual_mark_offset,
    })
}

/// Workspace marks have no editable draw duration. A default segment-head
/// mark must fit even a short narration; use genuine ASR times rather than a
/// fabricated anchor or silently dropping a mark. Explicit model-authored
/// durations remain untouched and subject to the renderer's strict checks.
fn fit_manual_marks(
    spec: &mut MotionSpec,
    narration: &str,
    times: &[u64],
    total: u64,
) -> Result<(), String> {
    for mark in &mut spec.marks[spec.manual_mark_offset..] {
        let start = match mark.start_ms {
            Some(ms) => u64::from(ms),
            None => {
                let anchor = mark.anchor.as_deref().ok_or("标注缺少起点")?;
                let byte = narration.find(anchor).ok_or("标注词不在当前语段")?;
                *times
                    .get(narration[..byte].chars().count())
                    .ok_or("标注词缺少实际对齐")?
            }
        };
        // course.scene caps retention at duration - 0.1s and requires the
        // pen to finish strictly before that end. Finish by the last actual
        // 25fps frame inside the interval, so even after ASS timestamp
        // rounding there is a complete visible mark, not just a valid sum.
        // Integer milliseconds avoid floating-point equality at the cutoff.
        const SCENE_TAIL_MS: u64 = 100;
        const FRAME_MS: u64 = 40;
        let exclusive_end = total.saturating_sub(SCENE_TAIL_MS);
        let last_frame = (exclusive_end.saturating_sub(1) / FRAME_MS) * FRAME_MS;
        let remaining = last_frame.saturating_sub(start);
        if remaining < FRAME_MS {
            return Err("标注起点后不足一个绘制帧（另需保留场景尾部100毫秒），请选择更靠前的触发词或延长停顿".into());
        }
        mark.draw_ms = u64::from(mark.draw_ms).min(remaining) as u32;
    }
    Ok(())
}

fn voice_hash(state: &AppState, id: &str, rev: u32, playback_only: bool) -> Result<String, String> {
    let reg = state.speakers.lock().map_err(|_| "讲师授权不可用")?;
    let active = reg.verify_use(
        id,
        rev,
        if playback_only {
            studio_engine::speaker::LocalUse::Audition
        } else {
            studio_engine::speaker::LocalUse::Production
        },
    );
    if playback_only
        && matches!(
            active,
            Err(studio_engine::SpeakerAuthorizationError::NotFound(_))
        )
    {
        return super::native_checkpoint::remembered_voice(state, id, rev)
            .ok_or("当前用户没有此版本成片的回放许可；请重新授权或重新制作".into());
    }
    let profile =
        active.map_err(|_| "当前版本的讲师已撤销或没有授权，请重新导入并选择已授权的讲师")?;
    Ok(super::native_checkpoint::voice_fingerprint(profile))
}

fn source_plan_digest<T: serde::Serialize>(
    binding: &T,
    selected: Option<&BTreeSet<String>>,
) -> Result<String, String> {
    // Keep the established full-course digest unchanged. A representative
    // artifact is bound both to its exact subset and the full saved revision.
    let bytes = if let Some(ids) = selected {
        serde_json::to_vec(&("representative-source/v1", ids, binding))
    } else {
        serde_json::to_vec(binding)
    }
    .map_err(|e| e.to_string())?;
    Ok(sha256_hex(&bytes))
}

pub(crate) async fn inputs(
    state: &AppState,
    id: &str,
    rev: u32,
    seq: u32,
    playback_only: bool,
    selected: Option<&BTreeSet<String>>,
) -> Result<Inputs, String> {
    let (draft, workspace, snapshot_sha) =
        project::render_snapshot(&state.store, id, rev, seq).await?;
    support(&draft)?;
    let chosen = chosen_units(&draft, selected)?;
    let pages: BTreeSet<_> = chosen.iter().map(|u| u.page).collect();
    let motion = chosen
        .iter()
        .map(|u| {
            motion_spec(u, &workspace.annotations)
                .map(|m| (u.id.clone(), m))
                .map_err(|e| format!("第 {} 页语段 {}：{e}", u.page, u.id))
        })
        .collect::<Result<BTreeMap<_, _>, _>>()?;
    let speaker_id = workspace
        .speaker_id
        .clone()
        .ok_or("请先导入、选择已授权讲师并保存当前课程")?;
    let speaker_rev = workspace
        .speaker_rev
        .ok_or("讲师授权版本缺失，请重新选择并保存")?;
    let voice = voice_hash(state, &speaker_id, speaker_rev, playback_only)?;
    let images = project::render_selected_images(
        &state.data_dir,
        &workspace,
        &draft,
        selected.map(|_| &pages),
    )?;
    let hashes: BTreeMap<_, _> = images.iter().map(|(&p, b)| (p, sha256_hex(b))).collect();
    let binding = (
        id,
        rev,
        seq,
        &snapshot_sha,
        &speaker_id,
        speaker_rev,
        voice,
        hashes,
    );
    let plan_sha = source_plan_digest(&binding, selected)?;
    Ok(Inputs {
        draft,
        images,
        motion,
        speaker_id,
        speaker_rev,
        snapshot_sha,
        plan_sha,
    })
}

/// Revalidate all project, workspace, source, image and voice bindings. In
/// particular, a same-sequence workspace replacement cannot authorize a
/// different candidate. No private reference audio leaves the registry.
pub(crate) async fn validate_source(
    state: &AppState,
    id: &str,
    rev: u32,
    seq: u32,
    plan_sha: &str,
) -> Result<(), String> {
    if inputs(state, id, rev, seq, false, None).await?.plan_sha != plan_sha {
        return Err("当前课程、页图、审稿或讲师绑定已变化，请重新制作".into());
    }
    Ok(())
}

pub(crate) async fn validate_playback_source(
    state: &AppState,
    id: &str,
    rev: u32,
    seq: u32,
    plan_sha: &str,
) -> Result<(), String> {
    if inputs(state, id, rev, seq, true, None).await?.plan_sha != plan_sha {
        return Err("原片来源或回放许可已失效".into());
    }
    Ok(())
}
/// Every representative lifecycle operation revalidates the exact stored
/// scene set; it must not fall back to full-course *requirements*. For old
/// completed samples only, accept their original full-source digest if it
/// still verifies exactly. New sample creation never uses that fallback.
pub(crate) async fn validate_sample_source(
    state: &AppState,
    id: &str,
    rev: u32,
    seq: u32,
    plan_sha: &str,
    scene_ids: &[String],
    playback_only: bool,
) -> Result<(String, u32), String> {
    let selected: BTreeSet<_> = scene_ids.iter().cloned().collect();
    if selected.is_empty() || selected.len() != scene_ids.len() {
        return Err("代表片语段范围无效".into());
    }
    let actual = inputs(state, id, rev, seq, playback_only, Some(&selected)).await?;
    if actual.plan_sha == plan_sha {
        return Ok((actual.speaker_id, actual.speaker_rev));
    }
    if playback_only {
        let legacy = inputs(state, id, rev, seq, true, None).await?;
        if legacy.plan_sha == plan_sha {
            return Ok((legacy.speaker_id, legacy.speaker_rev));
        }
    }
    Err("代表片来源、选中页图或回放许可已失效".into())
}

/// Cheap check during a single short in-memory streaming lease. The first and
/// final calls also hash every required source page and exact clean course revision.
pub(crate) async fn playback_stamp(
    state: &AppState,
    id: &str,
    rev: u32,
    seq: u32,
) -> Result<String, String> {
    let (_, w, sha) = project::render_snapshot(&state.store, id, rev, seq).await?;
    let i = w.speaker_id.ok_or("缺少音色绑定")?;
    let r = w.speaker_rev.ok_or("缺少音色版本")?;
    let h = voice_hash(state, &i, r, true)?;
    Ok(sha256_hex(
        &serde_json::to_vec(&(id, rev, seq, sha, i, r, h)).map_err(|_| "回放版本无效")?,
    ))
}
pub(crate) async fn prepare(
    state: &AppState,
    resources: &Path,
    id: &str,
    rev: u32,
    seq: u32,
    job_dir: &Path,
    on_boundary: impl FnMut(usize, Option<String>) -> Result<(), String>,
) -> Result<PreparedCourse, String> {
    prepare_selected(state, resources, (id, rev, seq), job_dir, None, on_boundary).await
}

fn chosen_units(
    draft: &DraftCourse,
    selected: Option<&BTreeSet<String>>,
) -> Result<Vec<studio_domain::DraftUnit>, String> {
    if let Some(ids) = selected {
        if ids.is_empty() || ids.iter().any(|id| id.trim().is_empty()) {
            return Err("代表片语段不能为空".into());
        }
        let result: Vec<_> = draft
            .units
            .iter()
            .filter(|u| ids.contains(&u.id))
            .cloned()
            .collect();
        if result.len() != ids.len() {
            return Err("代表片包含当前已保存讲稿不存在的语段".into());
        }
        // A representative sample must never show an answer without its
        // matching question, or leave a selected question without an answer.
        for u in &result {
            if matches!(u.kind, UnitKind::Question | UnitKind::Answer) {
                let pair_count = result
                    .iter()
                    .filter(|v| {
                        matches!(v.kind, UnitKind::Question | UnitKind::Answer)
                            && v.question_id == u.question_id
                    })
                    .count();
                if pair_count != 2 {
                    return Err("代表片问答语段必须成对选择".into());
                }
            }
        }
        Ok(result)
    } else {
        Ok(draft.units.clone())
    }
}

/// Representative preview uses the exact same trusted full snapshot binding
/// but does not generate speech or copy page images for unselected units.
#[allow(clippy::too_many_arguments)] // Explicit native identity and revision binding.
pub(crate) fn speech_binding(
    state: &AppState,
    id: &str,
    rev: u32,
    seq: u32,
    source_sha: &str,
    snapshot_sha: &str,
    plan_sha: &str,
    u: &studio_domain::DraftUnit,
    speaker_id: &str,
    speaker_rev: u32,
) -> Result<
    (
        studio_engine::voice::voice_review::ReviewBinding,
        studio_engine::VerifiedSpeakerProfile,
    ),
    String,
> {
    let reg = state.speakers.lock().map_err(|_| "讲师授权不可用")?;
    let profile = reg
        .verify_active_for_job(speaker_id, speaker_rev)
        .map_err(|_| "当前讲师没有授权")?
        .clone();
    let epoch = super::native_checkpoint::review_epoch(state, &profile)?;
    Ok((
        studio_engine::voice::voice_review::ReviewBinding {
            project_id: id.into(),
            revision: rev,
            draft_seq: seq,
            source_sha: source_sha.into(),
            snapshot_sha: snapshot_sha.into(),
            plan_sha: plan_sha.into(),
            unit_id: u.id.clone(),
            page: u.page,
            unit_sha: sha256_hex(&serde_json::to_vec(u).map_err(|_| "语段绑定失败")?),
            consent_epoch: epoch,
        },
        profile,
    ))
}

pub(crate) async fn prepare_selected(
    state: &AppState,
    resources: &Path,
    version: (&str, u32, u32),
    job_dir: &Path,
    selected: Option<&BTreeSet<String>>,
    mut on_boundary: impl FnMut(usize, Option<String>) -> Result<(), String>,
) -> Result<PreparedCourse, String> {
    let (id, rev, seq) = version;
    let input = inputs(state, id, rev, seq, false, selected).await?;
    let Inputs {
        draft,
        images,
        mut motion,
        speaker_id,
        speaker_rev,
        snapshot_sha,
        plan_sha,
    } = input;
    let chosen = chosen_units(&draft, selected)?;
    let chosen_pages: BTreeSet<_> = chosen.iter().map(|u| u.page).collect();
    // Trusted resource directory only, never PATH, CWD or a webview setting.
    let resources_owned = resources.to_path_buf();
    let (ffmpeg, ffprobe) =
        tokio::task::spawn_blocking(move || production_media_tools(&resources_owned))
            .await
            .map_err(|_| "无法检查离线媒体组件")??;
    let quiz_tools = if chosen
        .iter()
        .any(|u| u.card.is_some() || motion.get(&u.id).is_some_and(MotionSpec::has_motion))
    {
        let owned = resources.to_path_buf();
        Some(
            tokio::task::spawn_blocking(move || production_quiz_tools(&owned))
                .await
                .map_err(|_| "无法检查问答卡本机组件")??,
        )
    } else {
        None
    };
    let root = job_dir.canonicalize().map_err(|e| e.to_string())?;
    let work = root.join("native-inputs");
    fs::create_dir(&work).map_err(|e| e.to_string())?; // cannot reuse stale artifacts
    let result = async {
        for (page, bytes) in images {
            if !chosen_pages.contains(&page) {
                continue;
            }
            studio_store::atomic_write(&work.join(format!("page-{page:04}.png")), &bytes)
                .map_err(|e| e.to_string())?;
        }
        let mut scenes = Vec::with_capacity(chosen.len());
        for (i, u) in chosen.into_iter().enumerate() {
            on_boundary(i, Some(u.id.clone()))?;
            let (_, _, current_sha) = project::render_snapshot(&state.store, id, rev, seq).await?;
            if current_sha != snapshot_sha {
                return Err("制作中的项目编排或审稿已变化".into());
            }
            voice_hash(state, &speaker_id, speaker_rev, false)?;
            let image = if let Some(card) = u.card.as_ref() {
                let (python, font, bold) = quiz_tools.as_ref().ok_or("问答卡组件不可用")?.clone();
                let input = QuizCard {
                    stage: if u.kind == UnitKind::Question {
                        QuizStage::Question
                    } else {
                        QuizStage::Answer
                    },
                    question_id: u.question_id.clone().ok_or("问答卡缺少配对身份")?,
                    question: card.question.clone(),
                    options: card.options.clone(),
                    answer: card.answer.clone(),
                    takeaway: card.takeaway.clone(),
                };
                let image = work.join(format!("quiz-{i:04}.png"));
                let dst = image.clone();
                tokio::task::spawn_blocking(move || {
                    render_quiz_card(&python, &font, &bold, &dst, &input)
                })
                .await
                .map_err(|_| "问答卡生成任务异常退出")?
                .map_err(|e| format!("第 {} 页语段 {} 问答卡：{e}", u.page, u.id))?;
                image
            } else {
                work.join(format!("page-{:04}.png", u.page))
            };
            // Only reuse machine-passed speech within the same source/project/unit.
            // The engine separately binds original+sent text, ASR policy/keywords,
            // speed, seed, model, voice reference and grant. Human decisions keep
            // the full original binding and are never promoted to machine passes.
            let voice_cache_scope = if std::env::var_os("STUDIO_S12_VOICE_LAYERS").as_deref()
                == Some(std::ffi::OsStr::new("1"))
            {
                sha256_hex(
                    &serde_json::to_vec(&(
                        "project-source-voice-unit/v3",
                        id,
                        &draft.source_sha256,
                        &u.id,
                        &u.reference,
                        &u.kind,
                    ))
                    .map_err(|e| e.to_string())?,
                )
            } else {
                sha256_hex(
                    &serde_json::to_vec(&("project-source-unit/v2", id, &draft.source_sha256, &u))
                        .map_err(|e| e.to_string())?,
                )
            };
            let review_binding = if selected.is_none() {
                Some(
                    speech_binding(
                        state,
                        id,
                        rev,
                        seq,
                        &draft.source_sha256,
                        &snapshot_sha,
                        &plan_sha,
                        &u,
                        &speaker_id,
                        speaker_rev,
                    )?
                    .0,
                )
            } else {
                None
            };
            let rendered = synthesize_course_unit(
                resources,
                &state.data_dir,
                &state.speakers,
                VoiceRequest {
                    speaker_id: &speaker_id,
                    speaker_rev,
                    script: u.tts_input.as_deref().unwrap_or(&u.narration),
                    glossary: "",
                    speed: u.speed,
                    mode: VoiceMode::Preview,
                },
                CourseVoiceControls {
                    cache_scope: &voice_cache_scope,
                    subtitle_text: &u.narration,
                    temperature: u.temperature,
                    seed: u.seed,
                    critical_phrases: &draft.critical_phrases,
                    protected_terms: &draft.protected_terms,
                    review_binding: review_binding.as_ref(),
                },
            )
            .await
            .map_err(|e| format!("第 {} 页语段 {}：{e}", u.page, u.id))?;
            let VoiceOutput::Course {
                wav,
                wav_sha256,
                cues,
                char_times_ms,
                duration_ms,
                review_id,
            } = rendered
            else {
                return Err(format!(
                    "第 {} 页语段 {} 配音或转写需人工核对，不能进入正式生产",
                    u.page, u.id
                ));
            };
            if let Some(ref review_id) = review_id {
                let record = serde_json::to_vec(&(
                    review_binding.as_ref().ok_or("疑音复核绑定缺失")?,
                    review_id,
                    &wav_sha256,
                    "human-reviewed-not-machine-passed",
                ))
                .map_err(|_| "疑音复核回执无法编码")?;
                let bytes = studio_media::protected_cache::seal(
                    b"studio/v1/formal-speech-review-job-link",
                    &record,
                )
                .ok_or("无法保护疑音复核回执")?;
                studio_store::atomic_write(
                    &work.join(format!("speech-review-{i:04}.dpapi")),
                    &bytes,
                )
                .map_err(|e| e.to_string())?;
            }
            if sha256_hex(&wav) != wav_sha256 {
                return Err(format!(
                    "第 {} 页语段 {} 的 ASR 回执对应音频已变化",
                    u.page, u.id
                ));
            }
            let path = work.join(format!("unit-{i:04}.wav"));
            studio_store::atomic_write(&path, &wav).map_err(|e| e.to_string())?;
            let mut spec = motion.remove(&u.id).ok_or("动态编排绑定缺失")?;
            let mut review_points = match u.kind {
                UnitKind::Question | UnitKind::Answer => {
                    vec![studio_media::native_render::ReviewPoint {
                        label: if matches!(u.kind, UnitKind::Question) {
                            "问题卡"
                        } else {
                            "讲评卡"
                        }
                        .into(),
                        time_ms: duration_ms / 2,
                    }]
                }
                _ => Vec::new(),
            };
            let motion_video = if spec.has_motion() {
                if char_times_ms.len() != u.narration.chars().count() + 1
                    || char_times_ms.last().is_none_or(|t| *t > duration_ms)
                {
                    return Err(format!(
                        "第 {} 页语段 {} 缺少与原稿一致的 ASR 字符对齐",
                        u.page, u.id
                    ));
                }
                let (python, font, bold) = quiz_tools.as_ref().ok_or("动态媒体组件不可用")?.clone();
                let total = (duration_ms + u.pause_after_ms as u64 + u.thinking_ms as u64)
                    .div_ceil(40)
                    * 40;
                fit_manual_marks(&mut spec, &u.narration, &char_times_ms, total)?;
                let source = image.clone();
                let output = work.join(format!("motion-{i:04}.mp4"));
                let dst = output.clone();
                let ffmpeg = ffmpeg.clone();
                let motion_scene = MotionScene {
                    unit_id: u.id.clone(),
                    narration: u.narration.clone(),
                    char_times_ms,
                    speech_ms: duration_ms,
                    pause_ms: u.pause_after_ms,
                    thinking_ms: u.thinking_ms,
                    duration_ms: total,
                    marks: spec.marks,
                    board: spec.board,
                };
                review_points = studio_media::motion::review_points(&motion_scene)?;
                tokio::task::spawn_blocking(move || {
                    render_motion(&python, &font, &bold, &ffmpeg, &source, &dst, &motion_scene)
                })
                .await
                .map_err(|_| "动态课件视觉任务异常退出")?
                .map_err(|e| format!("第 {} 页语段 {} 动态标注/板书：{e}", u.page, u.id))?;
                Some(output)
            } else {
                None
            };
            scenes.push(RenderScene {
                id: u.id.clone(),
                chapter: u.chapter,
                image,
                motion_video,
                review_points,
                wav: path,
                narration: u.narration.clone(),
                pause_ms: u.pause_after_ms,
                thinking_ms: u.thinking_ms,
                cues: cues
                    .into_iter()
                    .map(|c| RelativeCue {
                        start_ms: c.start_ms,
                        end_ms: c.end_ms,
                        text: c.text,
                    })
                    .collect(),
            });
        }
        on_boundary(scenes.len(), None)?;
        if let Some(ids) = selected {
            let ids = ids.iter().cloned().collect::<Vec<_>>();
            validate_sample_source(state, id, rev, seq, &plan_sha, &ids, false).await?;
        } else {
            validate_source(state, id, rev, seq, &plan_sha).await?;
        }
        Ok(PreparedCourse {
            draft,
            scenes,
            ffmpeg,
            ffprobe,
            plan_sha,
        })
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_dir_all(&work);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn draft() -> DraftCourse {
        serde_json::from_value(json!({"schema_version":1,"title":"测试","audience":"测试","source_sha256":"a".repeat(64),"page_count":1,
          "chapters":[{"id":1,"title":"测试"}],"core_items":[{"id":"k","page":1,"text":"讲稿"}],
          "units":[{"id":"u","page":1,"chapter":1,"kind":"lecture","narration":"讲稿","core_ids":["k"]}]})).unwrap()
    }
    #[test]
    fn representative_binding_cannot_be_reused_as_full_or_different_scene_set() {
        let images = BTreeMap::from([(1u32, "verified-page-one")]);
        let binding = (
            "id",
            1u32,
            3u32,
            "saved-snapshot",
            "speaker",
            1u32,
            "voice",
            images,
        );
        let legacy = sha256_hex(&serde_json::to_vec(&binding).unwrap());
        assert_eq!(source_plan_digest(&binding, None).unwrap(), legacy);
        let first = BTreeSet::from(["u1".to_owned()]);
        let other = BTreeSet::from(["u2".to_owned()]);
        let digest = source_plan_digest(&binding, Some(&first)).unwrap();
        assert_ne!(digest, legacy);
        assert_ne!(digest, source_plan_digest(&binding, Some(&other)).unwrap());
        let mut altered = binding.clone();
        altered.3 = "changed-workspace";
        assert_ne!(digest, source_plan_digest(&altered, Some(&first)).unwrap());
        altered.3 = binding.3;
        altered.7.insert(1, "changed-page");
        assert_ne!(digest, source_plan_digest(&altered, Some(&first)).unwrap());
    }
    #[test]
    fn representative_selection_only_uses_existing_ids_in_saved_order() {
        let mut d = draft();
        let mut second = d.units[0].clone();
        second.id = "a".into();
        d.units.push(second);
        let picked = BTreeSet::from(["a".to_string(), "u".to_string()]);
        assert_eq!(
            chosen_units(&d, Some(&picked))
                .unwrap()
                .iter()
                .map(|u| u.id.as_str())
                .collect::<Vec<_>>(),
            vec!["u", "a"]
        );
        assert!(chosen_units(&d, Some(&BTreeSet::new())).is_err());
        assert!(chosen_units(&d, Some(&BTreeSet::from(["missing".to_owned()]))).is_err());
    }
    #[test]
    fn fix07_blocks_early_answer_in_draft_and_production_preflight() {
        let mut d = draft();
        let mut q = d.units[0].clone();
        q.kind = UnitKind::Question;
        q.id = "q".into();
        q.question_id = Some("pair".into());
        q.card = Some(
            serde_json::from_value(json!({"question":"本节选哪项？","options":["甲项","乙项"]}))
                .unwrap(),
        );
        let mut a = q.clone();
        a.id = "a".into();
        a.kind = UnitKind::Answer;
        a.card.as_mut().unwrap().answer = Some("乙项".into());
        a.narration = "正确答案是乙项。".into();
        q.thinking_ms = 6000;
        q.narration = "甲项、乙项，哪项符合条件？".into();
        d.units.extend([q, a]);
        studio_domain::validate_draft(&d).unwrap();
        support(&d).unwrap();
        // No glossary from intake in this course path; test the real expansion function, not a fabricated spoken string.
        d.units[1].narration = "代词。".into();
        assert!(
            check_question_speech(&d, &d.units[1], "代词 => 正确答案是乙项")
                .unwrap_err()
                .contains("提前揭示")
        );
        assert!(check_question_speech(&d, &d.units[1], "代词 => 请作答").is_ok());
        for tts in [false, true] {
            if tts {
                d.units[1].narration = "请作答。".into();
                d.units[1].tts_input = Some("正确答案是乙项。".into());
            } else {
                d.units[1].narration = "正确答案是乙项。".into();
            }
            let domain = studio_domain::validate_draft(&d);
            let production = support(&d);
            println!("R09 tts={tts} question={} thinking={} answer={} domain={domain:?} production={production:?}",d.units[1].id,d.units[1].thinking_ms,d.units[2].id);
            assert!(domain.is_err() && production.is_err());
        }
    }
    #[test]
    fn r204_quiz_domain_and_actual_media_inputs() {
        let base: DraftCourse = serde_json::from_value(json!({
            "schema_version":1,"title":"题组","audience":"虚构","source_sha256":"a".repeat(64),"page_count":1,
            "chapters":[{"id":1,"title":"测试"}],"core_items":[{"id":"k","page":1,"text":"讲稿"}],
            "units":[{"id":"u","page":1,"chapter":1,"kind":"lecture","core_ids":["k"],"narration":"讲稿"},
            {"id":"q","page":1,"chapter":1,"kind":"question","core_ids":["k"],"question_id":"pair","thinking_ms":6000,"narration":"请选出符合条件的一项。","card":{"question":"本节选哪项？","options":["甲项","乙项"]}},
            {"id":"a","page":1,"chapter":1,"kind":"answer","core_ids":["k"],"question_id":"pair","narration":"乙项符合条件。","card":{"question":"本节选哪项？","options":["甲项","乙项"],"answer":"乙项"}}]
        })).unwrap();
        let mut wrong = Vec::new();
        for (input, allowed) in [
            ("正确答案是乙项。", false),
            ("正确答案是，乙项。", false),
            ("本题选乙项。", false),
            ("乙项就是正确答案。", false),
            ("甲项还是乙项？", true),
            ("答案是乙项吗？", true),
        ] {
            for field in ["正文", "读法", "题面"] {
                let mut d = base.clone();
                match field {
                    "正文" => d.units[1].narration = input.into(),
                    "读法" => d.units[1].tts_input = Some(input.into()),
                    _ => {
                        for u in &mut d.units[1..] {
                            u.card.as_mut().unwrap().question = input.into();
                        }
                    }
                }
                let q = &d.units[1];
                let r = studio_domain::validate_draft(&d);
                let m = support(&d);
                let plan = studio_media::speech::plan_course_text(
                    &q.narration,
                    q.tts_input.as_deref().unwrap_or(&q.narration),
                    "",
                    q.speed,
                );
                let caption_and_voice = plan.as_ref().map(|p| {
                    (
                        p.units
                            .iter()
                            .map(|s| s.narration.as_str())
                            .collect::<String>(),
                        p.units
                            .iter()
                            .map(|s| s.tts_input.as_str())
                            .collect::<String>(),
                    )
                });
                if let Ok((subtitle, reading)) = &caption_and_voice {
                    assert_eq!(subtitle, &q.narration);
                    assert_eq!(reading, q.tts_input.as_deref().unwrap_or(&q.narration));
                } else {
                    // Replacing “一项” with an entirely new alternate script drops an
                    // existing fact. Remediation 03 independently rejects it; no subtitle is produced.
                    assert_eq!(field, "读法");
                    assert!(plan.as_ref().err().unwrap().contains("数字、单位或否定"));
                }
                let layout = studio_media::validate_quiz_pair(&studio_media::QuizPairCheck {
                    question_narration: input.into(),
                    question_options: q.card.as_ref().unwrap().options.clone(),
                    answer_options: d.units[2].card.as_ref().unwrap().options.clone(),
                    answer_key: "乙项".into(),
                });
                println!("quiz {field} {input}: draft={r:?} layout={layout:?} production={m:?} caption/reading plan={caption_and_voice:?} thinking={} reveal={}",q.thinking_ms,d.units[2].narration);
                assert_eq!(q.thinking_ms, 6000);
                assert!(check_question_speech(&d, &d.units[2], "").is_ok());
                if r.is_ok() != allowed
                    || layout.is_ok() != allowed
                    || m.is_ok() != (allowed && plan.is_ok())
                    || (!allowed && !m.as_ref().err().is_some_and(|e| e.contains("提前揭示")))
                {
                    wrong.push((field, input));
                }
                // Same literal alternate reading on a neutral source: legitimate
                // questions pass, leaks fail for the quiz reason alone.
                if field == "读法" {
                    d.units[1].narration = "请作答。".into();
                    let alt = support(&d);
                    println!("neutral source + {input}: production={alt:?}");
                    if alt.is_ok() != allowed {
                        wrong.push(("中性原稿替读", input));
                    }
                }
            }
            let mut d = base.clone();
            d.units[1].narration = "提示词".into();
            let rule = format!("提示词 => {input}");
            let plan =
                studio_media::speech::plan_course_text("提示词", "提示词", &rule, 1.0).unwrap();
            assert_eq!(plan.units[0].narration, "提示词");
            assert_eq!(plan.units[0].tts_input, input);
            let m = check_question_speech(&d, &d.units[1], &rule);
            println!(
                "quiz 词表 {input} subtitle=提示词 expanded={} media={m:?}",
                plan.units[0].tts_input
            );
            if m.is_ok() != allowed {
                wrong.push(("词表", input));
            }
        }
        assert!(wrong.is_empty(), "wrong decisions {wrong:?}");
    }
    #[test]
    fn quiz_pairs_preserve_original_page_and_do_not_sample_answer_alone() {
        let mut d = draft();
        let mut q = d.units[0].clone();
        q.id = "quiz-q".into();
        q.kind = UnitKind::Question;
        q.question_id = Some("pair-1".into());
        q.card =
            Some(serde_json::from_value(json!({"question":"问题","options":["甲","乙"]})).unwrap());
        let mut a = q.clone();
        a.id = "quiz-a".into();
        a.kind = UnitKind::Answer;
        a.card.as_mut().unwrap().answer = Some("甲".into());
        d.units.extend([q, a]);
        assert!(support(&d).is_ok());
        assert!(chosen_units(&d, Some(&BTreeSet::from(["quiz-a".into()]))).is_err());
        assert_eq!(
            chosen_units(
                &d,
                Some(&BTreeSet::from(["quiz-q".into(), "quiz-a".into()]))
            )
            .unwrap()
            .len(),
            2
        );
        d.units.remove(0);
        assert!(support(&d).unwrap_err().contains("原始内容"));
    }
    #[test]
    fn workspace_annotations_use_exact_trigger_type_and_source_geometry() {
        let mut d = draft();
        d.units[0].narration = "先看重点再看答案".into();
        let mut ann = project::Annotation {
            id: "annotation1".into(),
            kind: Some("highlight".into()),
            page: 1,
            unit_id: "u".into(),
            label: "重点高亮".into(),
            trigger_word: "重点".into(),
            coordinate_space: Some("image-v1".into()),
            x: 0.2,
            y: 0.3,
            w: 0.4,
            h: 0.1,
        };
        let spec = motion_spec(&d.units[0], &[ann.clone()]).unwrap();
        assert_eq!(spec.marks[0].kind, "highlight");
        assert_eq!(spec.marks[0].color, "d97706");
        assert_eq!(spec.marks[0].box_norm, [0.2, 0.3, 0.4, 0.1]);
        ann.trigger_word = "   ".into();
        let mut start = motion_spec(&d.units[0], &[ann.clone()]).unwrap();
        assert_eq!(start.marks[0].start_ms, Some(0));
        assert_eq!(start.marks[0].anchor, None);
        fit_manual_marks(&mut start, &d.units[0].narration, &[], 360).unwrap();
        assert_eq!(start.marks[0].draw_ms, 240);
        assert!(u64::from(start.marks[0].draw_ms) < 360 - 100);
        start.marks[0].start_ms = Some(200);
        start.marks[0].draw_ms = 1000;
        fit_manual_marks(&mut start, &d.units[0].narration, &[], 360).unwrap();
        assert_eq!(start.marks[0].draw_ms, 40);
        start.marks[0].start_ms = Some(201);
        assert!(
            fit_manual_marks(&mut start, &d.units[0].narration, &[], 360)
                .unwrap_err()
                .contains("不足一个绘制帧")
        );
        start.marks[0].start_ms = Some(0);
        assert!(fit_manual_marks(&mut start, &d.units[0].narration, &[], 140).is_err());
        ann.trigger_word = "不存在".into();
        assert!(motion_spec(&d.units[0], &[ann.clone()]).is_err());
        ann.trigger_word = "重点".into();
        d.units[0].narration = "重点再看重点".into();
        assert!(motion_spec(&d.units[0], &[ann.clone()]).is_err());
        ann.trigger_word = "再看重点".into();
        assert!(motion_spec(&d.units[0], &[ann.clone()]).is_ok());
        ann.w = 0.95;
        assert!(motion_spec(&d.units[0], &[ann]).is_err());
    }
    #[test]
    #[ignore = "requires real offline Python/Pillow/NumPy, libass, FFmpeg and FFprobe; no model or audio"]
    fn manual_mark_short_scene_runs_real_motion_adapter() {
        use std::process::Command;
        fn tool(name: &str) -> PathBuf {
            PathBuf::from(std::env::var_os(name).unwrap_or_else(|| panic!("{name} required")))
                .canonicalize()
                .unwrap()
        }
        let python = tool("STUDIO_TEST_PYTHON");
        let ffmpeg = tool("STUDIO_TEST_FFMPEG");
        let ffprobe = tool("STUDIO_TEST_FFPROBE");
        let font = tool("STUDIO_TEST_FONT");
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let source = dir.join("source.png");
        // A fictional 4:3 RGB page, no real teaching material or voice source.
        let png = crate::decode_base64_std("iVBORw0KGgoAAAANSUhEUgAAAAQAAAADCAIAAAA7ljmRAAAADElEQVR4nGNgIAoAAAAnAAHKRxGqAAAAAElFTkSuQmCC").unwrap();
        fs::write(&source, png).unwrap();

        let mut d = draft();
        d.units[0].narration = "ABCD".into();
        let ann = project::Annotation {
            id: "test-mark".into(),
            kind: Some("circle".into()),
            page: 1,
            unit_id: "u".into(),
            label: "虚构标注".into(),
            trigger_word: String::new(),
            coordinate_space: Some("image-v1".into()),
            x: 0.1,
            y: 0.3,
            w: 0.2,
            h: 0.1,
        };
        let mut spec = motion_spec(&d.units[0], &[ann]).unwrap();
        let times = vec![0, 80, 160, 200, 320];
        let total = 360;
        fit_manual_marks(&mut spec, &d.units[0].narration, &times, total).unwrap();
        assert_eq!(spec.marks[0].draw_ms, 240);
        let scene = MotionScene {
            unit_id: "u".into(),
            narration: d.units[0].narration.clone(),
            char_times_ms: times,
            speech_ms: 320,
            pause_ms: 40,
            thinking_ms: 0,
            duration_ms: total,
            marks: spec.marks,
            board: spec.board,
        };
        let actual = dir.join("actual.mp4");
        // Calls the REAL embedded motion_adapter.py / course.scene / pen.py
        // and installed FFmpeg; nothing in the rendering path is mocked.
        render_motion(&python, &font, &font, &ffmpeg, &source, &actual, &scene).unwrap();
        let probe = Command::new(ffprobe)
            .args([
                "-v",
                "error",
                "-select_streams",
                "v:0",
                "-count_frames",
                "-show_entries",
                "stream=width,height,nb_read_frames:format=duration",
                "-of",
                "json",
            ])
            .arg(&actual)
            .output()
            .unwrap();
        assert!(probe.status.success());
        let json: serde_json::Value = serde_json::from_slice(&probe.stdout).unwrap();
        assert_eq!(json["streams"][0]["width"], 1920);
        assert_eq!(json["streams"][0]["height"], 1080);
        assert_eq!(json["streams"][0]["nb_read_frames"], "9");
        let duration: f64 = json["format"]["duration"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        if let Some(dir) = std::env::var_os("STUDIO_S02_EVIDENCE") {
            let dir = std::path::PathBuf::from(dir).join("manual-short");
            std::fs::create_dir(&dir).unwrap();
            std::fs::copy(&actual, dir.join("motion.mp4")).unwrap();
        }
        assert!((duration - 0.36).abs() < 0.001, "{duration}");
        // Old cap passed the Rust input gate but was rejected by course.scene.
        let mut old = scene.clone();
        old.marks[0].draw_ms = 359;
        let old_out = dir.join("old-invalid.mp4");
        assert!(render_motion(&python, &font, &font, &ffmpeg, &source, &old_out, &old).is_err());
        assert!(!old_out.exists());
        // Preserve the actual historic single-pen rule for simultaneous starts.
        let mut overlap = scene;
        overlap.marks.push(overlap.marks[0].clone());
        let overlap_out = dir.join("overlap-invalid.mp4");
        assert!(render_motion(
            &python,
            &font,
            &font,
            &ffmpeg,
            &source,
            &overlap_out,
            &overlap
        )
        .unwrap_err()
        .contains("时间重叠"));
        assert!(!overlap_out.exists());
    }

    #[test]
    fn supported_default_and_explicit_rejection_of_omissions() {
        let mut d = draft();
        assert!(support(&d).is_ok());
        d.page_count = 2;
        assert!(support(&d).unwrap_err().contains("课件页"));
        d.page_count = 1;
        d.units[0].reference = VoiceTone::Question;
        assert!(support(&d).unwrap_err().contains("语气"));
        d.units[0].reference = VoiceTone::Neutral;
        d.units[0].visual = Some(
            serde_json::from_value(json!({"board":{"title":"要点","items":[{"text":"板书"}]}}))
                .unwrap(),
        );
        assert!(support(&d).is_ok());
        assert!(motion_spec(&d.units[0], &[]).is_err()); // no anchor/time
        d.units[0]
            .visual
            .as_mut()
            .unwrap()
            .board
            .as_mut()
            .unwrap()
            .items[0]
            .anchor = Some("讲稿".into());
        assert!(motion_spec(&d.units[0], &[]).unwrap().has_motion());
    }
}

#[cfg(all(test, windows, feature = "s02-native-f1"))]
#[path = "s02_native_fixture.rs"]
mod s02_native_fixture;

#[cfg(all(test, windows, feature = "s02-native-f1"))]
#[path = "s02_native_recovery_fixture.rs"]
mod s02_native_recovery_fixture;

#[cfg(all(test, windows, feature = "s02-native-f1"))]
#[path = "s07_native_fixture.rs"]
mod s07_native_fixture;

#[cfg(all(test, windows, feature = "s02-native-f1"))]
#[path = "s12_native_perf_fixture.rs"]
mod s12_native_perf_fixture;
