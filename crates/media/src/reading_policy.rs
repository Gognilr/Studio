//! Exact facts, not a general pronunciation or similarity oracle.
use regex::{Captures, Regex};
use std::sync::LazyLock;
struct Policy {
    number: Regex,
    negative: Regex,
    identifier: Regex,
    clause_break: Regex,
    sentence_break: Regex,
    ordinary_clause: Regex,
    ready_clause: Regex,
    page_heading: Regex,
    section_label: Regex,
    action: Regex,
    quantity_context: Regex,
    ordinal: Regex,
    minute: Regex,
}
static POLICY: LazyLock<Policy> = LazyLock::new(|| {
    let rules: serde_json::Value =
        serde_json::from_str(include_str!("reading-policy.json")).unwrap();
    let re = |k: &str| Regex::new(rules[k].as_str().unwrap()).unwrap();
    Policy {
        number: re("number"),
        negative: re("negative"),
        identifier: re("identifier"),
        clause_break: re("clauseBreak"),
        sentence_break: re("sentenceBreak"),
        ordinary_clause: re("ordinaryClause"),
        ready_clause: re("readyClause"),
        page_heading: re("pageHeading"),
        section_label: re("sectionLabel"),
        action: re("action"),
        quantity_context: re("quantityContext"),
        ordinal: re("ordinal"),
        minute: re("minute"),
    }
});
fn digit(d: &str) -> char {
    let c = d.chars().next().unwrap();
    c.to_digit(10)
        .and_then(|n| "零一二三四五六七八九".chars().nth(n as usize))
        .unwrap_or(c)
}
fn signature(s: &str) -> [Vec<String>; 5] {
    let p = &*POLICY;
    let t = p
        .ordinal
        .replace_all(s, |c: &Captures<'_>| format!("第{}页", digit(&c[1])));
    let t = p
        .minute
        .replace_all(&t, |c: &Captures<'_>| {
            format!("{}{}分钟", &c[1], digit(&c[2]))
        })
        .replace('頁', "页")
        .replace('鐘', "钟");
    let tight = |s: &str| {
        s.chars()
            .filter(|c| !c.is_whitespace() && !"\"'“”‘’「」".contains(*c))
            .collect::<String>()
    };
    // Do not guess whether a neighbouring clause is a prerequisite. A fact
    // might depend on an arbitrary preceding or following proposition; bind
    // every ordered clause in that sentence by default. No condition lexicon.
    // For an unanchored sentence preserve the original reading workflow.
    let mut actions = Vec::new();
    let mut quantities = Vec::new();
    for sentence in p.sentence_break.split(&t) {
        let mut action_here = false;
        let mut number_here = false;
        let mut scope = Vec::new();
        for part in p.clause_break.split(sentence) {
            let clause = tight(part.trim_end_matches('.'));
            if p.action.is_match(&clause) || p.negative.is_match(&clause) {
                actions.push(clause.clone());
                action_here = true;
            }
            let numeric = p.number.is_match(&clause);
            if numeric && p.quantity_context.is_match(&clause) {
                quantities.push(clause.clone());
            }
            // A pure section/page label retains exact numeric protection,
            // but alone is not an operational quantity governing other terms.
            number_here |= p
                .number
                .find_iter(&clause)
                .any(|m| !p.section_label.is_match(&tight(m.as_str())));
            // Only complete, standalone pedagogic reading expressions may
            // apply these existing noncritical spelling equivalences. Object
            // qualifiers, an instruction change or any extra words retain
            // their exact identity. Never fuzzy-match an uncertain condition.
            let canonical = if p.ordinary_clause.is_match(&clause) {
                clause.replace("叶面", "页面").replace("首册", "手册")
            } else if p.ready_clause.is_match(&clause) {
                clause.replace("就序", "就绪")
            } else {
                // The explicit page heading pronunciation is a presentation
                // label here, not a numeric equivalence: the separate literal
                // number guard still refuses 页→夜 and only the existing narrow
                // human-review workflow may listen to that exact discrepancy.
                p.page_heading.replace(&clause, "${1}页${2}").into_owned()
            };
            scope.push(canonical);
        }
        // The delimiter preserves clause order and boundaries. Separate
        // sentences without critical anchors are not joined into this proof.
        let bound = format!("@{}", scope.join("，"));
        if action_here {
            actions.push(bound.clone());
        }
        if number_here {
            quantities.push(bound);
        }
    }
    [
        p.number.find_iter(&t).map(|m| tight(m.as_str())).collect(),
        p.negative
            .find_iter(&t)
            .map(|m| tight(m.as_str()))
            .collect(),
        p.identifier
            .find_iter(&t)
            .map(|m| m.as_str())
            .filter(|s| {
                s.bytes().any(|b| b.is_ascii_digit())
                    && s.bytes()
                        .any(|b| b.is_ascii_alphabetic() || b"_-".contains(&b))
            })
            .map(str::to_owned)
            .collect(),
        quantities,
        actions,
    ]
}
pub fn same_reading_facts(source: &str, reading: &str) -> bool {
    source == reading || signature(source) == signature(reading)
}
pub fn literal_terms_match(source: &str, reading: &str, terms: &[String]) -> bool {
    terms
        .iter()
        .filter(|t| !t.is_empty())
        .all(|t| source.matches(t).count() == reading.matches(t).count())
}
