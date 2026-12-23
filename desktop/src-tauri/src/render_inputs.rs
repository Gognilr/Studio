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

struct Inputs {
    draft: DraftCourse,
    images: BTreeMap<u32, Vec<u8>>,
    motion: BTreeMap<String, MotionSpec>,
    speaker_id: String,
    speaker_rev: u32,
    snapshot_sha: String,
    plan_sha: String,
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
        if u.tts_input
            .as_deref()
            .unwrap_or(&u.narration)
            .trim()
            .is_empty()
        {
            return Err(format!("第 {} 页语段 {} 的配音文本为空", u.page, u.id));
        }
        if u.tts_input
            .as_deref()
            .unwrap_or(&u.narration)
            .chars()
            .count()
            > 1800
        {
            return Err(format!(
                "第 {} 页语段 {} 的配音超过 1800 字，请拆分",
                u.page, u.id
            ));
        }
    }
    Ok(())
}

struct MotionSpec {
    marks: Vec<MotionMark>,
    board: Option<MotionBoard>,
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
        validate_anchor(&u.narration, Some(&a.trigger_word), None)?;
        let color = match kind.as_str() {
            "highlight" => "d97706",
            "arrow" => "16794b",
            _ => "c96442",
        };
        marks.push(MotionMark {
            kind,
            color: color.into(),
            box_norm: [a.x, a.y, a.w, a.h],
            anchor: Some(a.trigger_word.clone()),
            start_ms: None,
            draw_ms: 1000,
            end_ms: None,
        });
    }
    if matches!(u.kind, UnitKind::Question | UnitKind::Answer)
        && (!marks.is_empty() || board.is_some())
    {
        return Err("问答卡与原页标注或板书不能混用，请拆分语段".into());
    }
    Ok(MotionSpec { marks, board })
}

fn voice_hash(state: &AppState, id: &str, rev: u32, playback_only: bool) -> Result<String, String> {
    let reg = state.speakers.lock().map_err(|_| "讲师授权不可用")?;
    let active = reg.verify_active_for_job(id, rev);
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

async fn inputs(
    state: &AppState,
    id: &str,
    rev: u32,
    seq: u32,
    playback_only: bool,
) -> Result<Inputs, String> {
    let (draft, workspace, snapshot_sha) =
        project::render_snapshot(&state.store, id, rev, seq).await?;
    support(&draft)?;
    let motion = draft
        .units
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
    let images = project::render_images(&state.data_dir, &workspace, &draft)?;
    let hashes: BTreeMap<_, _> = images.iter().map(|(&p, b)| (p, sha256_hex(b))).collect();
    let plan_sha = sha256_hex(
        &serde_json::to_vec(&(
            id,
            rev,
            seq,
            &snapshot_sha,
            &speaker_id,
            speaker_rev,
            voice,
            hashes,
        ))
        .map_err(|e| e.to_string())?,
    );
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
    if inputs(state, id, rev, seq, false).await?.plan_sha != plan_sha {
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
    if inputs(state, id, rev, seq, true).await?.plan_sha != plan_sha {
        return Err("原片来源或回放许可已失效".into());
    }
    Ok(())
}
/// Cheap check during a single short in-memory streaming lease. The first and
/// final calls also hash every source page and exact clean course revision.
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
    on_boundary: impl FnMut(usize) -> Result<(), String>,
) -> Result<PreparedCourse, String> {
    prepare_selected(state, resources, id, rev, seq, job_dir, None, on_boundary).await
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
pub(crate) async fn prepare_selected(
    state: &AppState,
    resources: &Path,
    id: &str,
    rev: u32,
    seq: u32,
    job_dir: &Path,
    selected: Option<&BTreeSet<String>>,
    mut on_boundary: impl FnMut(usize) -> Result<(), String>,
) -> Result<PreparedCourse, String> {
    let input = inputs(state, id, rev, seq, false).await?;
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
            on_boundary(i)?;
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
            let voice_cache_scope = sha256_hex(
                &serde_json::to_vec(&("project-source-unit/v2", id, &draft.source_sha256, &u))
                    .map_err(|e| e.to_string())?,
            );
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
            } = rendered
            else {
                return Err(format!(
                    "第 {} 页语段 {} 配音或转写需人工核对，不能进入正式生产",
                    u.page, u.id
                ));
            };
            if sha256_hex(&wav) != wav_sha256 {
                return Err(format!(
                    "第 {} 页语段 {} 的 ASR 回执对应音频已变化",
                    u.page, u.id
                ));
            }
            let path = work.join(format!("unit-{i:04}.wav"));
            studio_store::atomic_write(&path, &wav).map_err(|e| e.to_string())?;
            let spec = motion.remove(&u.id).ok_or("动态编排绑定缺失")?;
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
        on_boundary(scenes.len())?;
        validate_source(state, id, rev, seq, &plan_sha).await?;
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
            x: 0.2,
            y: 0.3,
            w: 0.4,
            h: 0.1,
        };
        let spec = motion_spec(&d.units[0], &[ann.clone()]).unwrap();
        assert_eq!(spec.marks[0].kind, "highlight");
        assert_eq!(spec.marks[0].color, "d97706");
        assert_eq!(spec.marks[0].box_norm, [0.2, 0.3, 0.4, 0.1]);
        d.units[0].narration = "重点再看重点".into();
        assert!(motion_spec(&d.units[0], &[ann.clone()]).is_err());
        ann.trigger_word = "再看重点".into();
        assert!(motion_spec(&d.units[0], &[ann.clone()]).is_ok());
        ann.w = 0.95;
        assert!(motion_spec(&d.units[0], &[ann]).is_err());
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
