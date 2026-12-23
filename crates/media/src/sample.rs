use serde::{Deserialize, Serialize};
use studio_domain::{DraftCourse, UnitKind, VoiceTone};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SampleManifest {
    pub course_title: String,
    pub selected_unit_ids: Vec<String>,
    pub includes_opening: bool,
    pub includes_hard_terms: bool,
    pub includes_qa_pair: bool,
}

/// Auto-selects representative sample units: opening, typical lecture, hard terms, and Q&A pair (ZK-14).
pub fn select_representative_units(course: &DraftCourse, extra_ids: &[String]) -> SampleManifest {
    let mut selected: Vec<String> = Vec::new();
    fn push_unique(selected: &mut Vec<String>, id: &str) {
        if !selected.iter().any(|x| x == id) {
            selected.push(id.to_string());
        }
    }

    let mut includes_opening = false;
    if let Some(first) = course.units.first() {
        push_unique(&mut selected, &first.id);
        includes_opening = true;
    }

    let mut includes_hard_terms = false;
    if let Some(term_unit) = course
        .units
        .iter()
        .find(|u| u.reference == VoiceTone::Terms || u.tts_input.is_some())
    {
        push_unique(&mut selected, &term_unit.id);
        includes_hard_terms = true;
    }

    let mut includes_qa_pair = false;
    if let Some(q) = course.units.iter().find(|u| u.kind == UnitKind::Question) {
        push_unique(&mut selected, &q.id);
        if let Some(a) = course.units.iter().find(|u| {
            u.kind == UnitKind::Answer
                && u.question_id
                    .as_deref()
                    .is_some_and(|pair| Some(pair) == q.question_id.as_deref() || pair == q.id)
        }) {
            push_unique(&mut selected, &a.id);
            includes_qa_pair = true;
        }
    }

    // Add a typical middle unit if we still have fewer than 3 units
    if selected.len() < 3 && course.units.len() > 2 {
        push_unique(&mut selected, &course.units[course.units.len() / 2].id);
    }

    for extra in extra_ids {
        if course.units.iter().any(|u| &u.id == extra) {
            push_unique(&mut selected, extra);
        }
    }

    // If the operator explicitly adds either half of another question, include
    // the matching other half. Production draft IDs and question-pair IDs differ.
    for q in course.units.iter().filter(|u| u.kind == UnitKind::Question) {
        if let Some(a) = course.units.iter().find(|a| {
            a.kind == UnitKind::Answer
                && a.question_id
                    .as_deref()
                    .is_some_and(|pair| Some(pair) == q.question_id.as_deref() || pair == q.id)
        }) {
            if selected.contains(&q.id) || selected.contains(&a.id) {
                push_unique(&mut selected, &q.id);
                push_unique(&mut selected, &a.id);
                includes_qa_pair = true;
            }
        }
    }
    let selected = course
        .units
        .iter()
        .filter(|u| selected.contains(&u.id))
        .map(|u| u.id.clone())
        .collect();
    SampleManifest {
        course_title: course.title.clone(),
        selected_unit_ids: selected,
        includes_opening,
        includes_hard_terms,
        includes_qa_pair,
    }
}
