use studio_media::{reading_policy::same_reading_facts, speech::plan_course_text};

#[test]
fn scoped_facts_and_native_planner_agree() {
    let cases: Vec<(String, String, bool)> =
        serde_json::from_str(include_str!("fixtures/reading-boundaries.json")).unwrap();
    let mut failures = vec![];
    for (source, reading, allow) in cases {
        let plan = plan_course_text(&source, &reading, "", 1.);
        let facts = same_reading_facts(&source, &reading);
        println!(
            "{source:?} -> {reading:?}: expected={allow} facts={facts} accepted={}",
            plan.is_ok()
        );
        if plan.is_ok() != allow || facts != allow {
            failures.push((source, reading, allow, facts));
        }
    }
    assert!(failures.is_empty(), "{failures:?}");
}
