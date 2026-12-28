//! Deterministic checks for the selected option and its current ordinal, not a keyword blacklist.
use crate::{DraftCourse, DraftUnit, QuizCard, UnitKind};
use serde::Deserialize;
use std::sync::LazyLock;
#[derive(Deserialize)]
struct Language {
    prefix: Vec<String>,
    suffix: Vec<String>,
    ordinals: Vec<String>,
    alternatives: Vec<String>,
    breaks: String,
    trim: String,
    pauses: String,
    quotation: String,
    question_heads: Vec<String>,
    question_particles: Vec<String>,
    choice_tails: Vec<String>,
    question_continuations: Vec<String>,
    frames: Vec<[String; 2]>,
}
static LANG: LazyLock<Language> = LazyLock::new(|| {
    serde_json::from_str(include_str!("quiz-language.json")).expect("quiz language")
});
fn compact(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}
pub fn reveals_answer(text: &str, options: &[String], answer: &str) -> bool {
    let key = compact(answer);
    if key.is_empty() {
        return false;
    }
    let mut names = vec![key.clone()];
    if let Some(i) = options.iter().position(|x| x == answer) {
        if let Some(o) = LANG.ordinals.get(i) {
            names.extend([
                format!("第{o}项"),
                format!("第{}项", i + 1),
                format!("选项{}", (b'a' + i as u8) as char),
            ]);
            let letter = (b'a' + i as u8) as char;
            if let Some(rest) = key
                .strip_prefix(letter)
                .and_then(|r| r.strip_prefix(['.', '．', '、', ':', '：']))
            {
                names.push(letter.to_string());
                if !rest.is_empty() {
                    names.push(rest.to_owned())
                }
            }
        }
    }
    let options: Vec<_> = options.iter().map(|o| compact(o)).collect();
    // Remove quotation, not syntactic boundaries. One pause is permitted *between*
    // cue and option; never concatenate arbitrary clauses or unrelated words.
    let full: String = compact(&text.replace(['\r', '\n'], "。"))
        .chars()
        .filter(|c| !LANG.quotation.contains(*c))
        .collect();
    let enumerated = options.len() >= 2 && options.iter().all(|o| full.contains(o));
    let mut prior = "";
    for sentence in full
        .split(|c| LANG.breaks.contains(c))
        .filter(|s| !s.is_empty())
    {
        let s = sentence.trim_matches(|c| LANG.trim.contains(c));
        if !enumerated && names.iter().any(|n| n == s) {
            return true;
        }
        let says = |left: &str, right: &str, reverse: bool| {
            let complete = |head: &str, rhs: &str| {
                let rhs = rhs.trim_start_matches(|c| LANG.pauses.contains(c));
                let Some(tail) = rhs.strip_prefix(right) else {
                    return false;
                };
                // For nested option names, evidence for the longer distractor is not
                // evidence for the selected shorter name.
                if !reverse
                    && options.iter().any(|o| {
                        o != &key
                            && o.len() > right.len()
                            && o.starts_with(right)
                            && rhs.starts_with(o)
                    })
                {
                    return false;
                }
                if reverse
                    && options.iter().any(|o| {
                        o != &key
                            && o.len() > left.len()
                            && o.strip_suffix(left)
                                .is_some_and(|prefix| head.ends_with(prefix))
                    })
                {
                    return false;
                }
                if LANG.question_heads.iter().any(|p| head.ends_with(p))
                    || (reverse && LANG.alternatives.iter().any(|p| head.ends_with(p)))
                {
                    return false;
                }
                let rest = tail.trim_start_matches(|c| LANG.pauses.contains(c));
                // "乙项，正确答案是哪项？" starts a new question, not "乙项正确".
                if reverse && right == "正确" && rest.starts_with("答案") {
                    return false;
                }
                if LANG.question_particles.iter().any(|p| rest.starts_with(p))
                    || LANG
                        .question_continuations
                        .iter()
                        .any(|p| tail.starts_with(p))
                {
                    return false;
                }
                if LANG.alternatives.iter().any(|alt| {
                    rest.strip_prefix(alt)
                        .is_some_and(|after| options.iter().any(|o| after.starts_with(o)))
                }) {
                    return false;
                }
                // Recognize an actual list with another named option immediately after a
                // separator, not a declaration followed by a separate clause.
                !(tail.starts_with(|c| LANG.pauses.contains(c))
                    && options.iter().any(|o| {
                        o != &key
                            && rest.strip_prefix(o).is_some_and(|after| {
                                LANG.choice_tails.iter().any(|p| {
                                    after
                                        .trim_start_matches(|c| LANG.pauses.contains(c))
                                        .starts_with(p)
                                })
                            })
                    }))
            };
            s.match_indices(left)
                .any(|(i, hit)| complete(&s[..i], &s[i + hit.len()..]))
                || (!prior.is_empty()
                    && prior
                        .strip_suffix(left)
                        .is_some_and(|head| complete(head, s)))
        };
        for n in &names {
            if LANG.prefix.iter().any(|p| says(p, n, false))
                || LANG.suffix.iter().any(|p| says(n, p, true))
                || LANG.frames.iter().any(|[v, end]| {
                    says(v, &format!("{n}{end}"), false) || says(&format!("{v}{n}"), end, false)
                })
            {
                return true;
            }
        }
        // Carry across a hard stop only for an explicit unfinished cue ("答案是。乙项"),
        // not an option from a finished sentence, or a closed question.
        prior = if LANG.prefix.iter().any(|p| s.ends_with(p)) {
            s
        } else {
            ""
        };
    }
    false
}

pub fn answer_card<'a>(d: &'a DraftCourse, q: &DraftUnit) -> Option<&'a QuizCard> {
    if q.kind != UnitKind::Question {
        return None;
    }
    let id = q.question_id.as_deref()?;
    d.units
        .iter()
        .find(|a| a.kind == UnitKind::Answer && a.question_id.as_deref() == Some(id))?
        .card
        .as_ref()
}
pub fn leaking_question(d: &DraftCourse, q: &DraftUnit) -> bool {
    let (Some(a), Some(card)) = (
        answer_card(d, q).and_then(|a| a.answer.as_deref()),
        q.card.as_ref(),
    ) else {
        return false;
    };
    [
        card.question.as_str(),
        q.narration.as_str(),
        q.tts_input.as_deref().unwrap_or(""),
    ]
    .iter()
    .any(|s| reveals_answer(s, &card.options, a))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Deserialize)]
    struct Examples {
        options: Vec<String>,
        answer: String,
        cases: Vec<(String, bool)>,
    }
    #[test]
    fn r204_shared_quiz_disclosure_examples() {
        let groups: Vec<Examples> =
            serde_json::from_str(include_str!("../tests/fixtures/quiz-disclosure.json")).unwrap();
        let mut failures = Vec::new();
        for group in groups {
            for (text, leak) in group.cases {
                if reveals_answer(&text, &group.options, &group.answer) != leak {
                    failures.push((text, leak));
                }
            }
        }
        assert!(failures.is_empty(), "{failures:?}");
    }
}
