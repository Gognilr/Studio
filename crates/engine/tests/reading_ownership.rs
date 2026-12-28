use studio_engine::voice::standalone_plan;
#[test]
fn glossary_split_never_rebinds_second_reading() {
    let t = format!("MCP{}操作完成。\n本次检查已结束。", "甲".repeat(112));
    let before = standalone_plan(&t, "", None).unwrap();
    assert_eq!(before[1].id, "u0002");
    let readings = [(
        studio_engine::voice::inspect_standalone_plan(&t, "", None).unwrap()[1]
            .source_key
            .clone(),
        "本次检察已结束。".to_string(),
    )]
    .into();
    let after = standalone_plan(&t, "MCP => M-C-P", Some(&readings)).unwrap();
    for u in &after {
        println!("{} {} => {}", u.id, u.narration, u.tts_input);
    }
    assert_eq!(after[1].tts_input, "成。");
    assert_eq!(after[2].tts_input, "本次检察已结束。");
}
#[test]
fn exact_or_pending_across_edits_duplicates_split_merge_and_undo() {
    use studio_engine::voice::inspect_standalone_plan as inspect;
    let text = "首句。\n中句。\n尾句。";
    let rows = inspect(text, "", None).unwrap();
    let inputs = [(rows[1].source_key.clone(), "中段替读。".to_string())].into();
    for t in ["新行。\n首句。\n中句。\n尾句。", "中句。\n尾句。", text] {
        assert_eq!(
            standalone_plan(t, "", Some(&inputs))
                .unwrap()
                .iter()
                .find(|s| s.narration == "中句。")
                .unwrap()
                .tts_input,
            "中段替读。"
        );
    }
    for t in [
        "首句。\n新句。\n尾句。",
        "首句。\n尾句。",
        "首句。\n中句。\n中句。",
        "首句。\n中\n句。\n尾句。",
        "首句。中句。\n尾句。",
    ] {
        assert!(standalone_plan(t, "", Some(&inputs)).is_err());
        assert!(inspect(t, "", Some(&inputs))
            .unwrap()
            .iter()
            .all(|s| s.unit.tts_input != "中段替读。"));
    }
    let dup = "甲。\n甲。";
    let d = inspect(dup, "", None).unwrap();
    assert_ne!(d[0].source_key, d[1].source_key);
    let approved = [(d[1].source_key.clone(), "乙。".into())].into();
    let actual = standalone_plan(dup, "", Some(&approved)).unwrap();
    assert_eq!(actual[0].tts_input, "甲。");
    assert_eq!(actual[1].tts_input, "乙。");
    assert!(standalone_plan("新增。\n甲。\n甲。", "", Some(&approved)).is_err());
    let legacy = [("u0002".into(), "旧读。".into())].into();
    assert!(standalone_plan(text, "", Some(&legacy)).is_err());
    assert!(inspect(text, "", Some(&legacy))
        .unwrap()
        .iter()
        .all(|s| s.unit.tts_input != "旧读。"));
}

#[test]
fn duplicate_second_occurrence_does_not_shift_with_a_prior_glossary_split() {
    use studio_engine::voice::inspect_standalone_plan as inspect;
    let s = format!("MCP{}操作完成。\n重复句。\n重复句。", "甲".repeat(112));
    let old = inspect(&s, "", None).unwrap();
    // FIX-06: keep the former literal as its own negative. It adds ordinal two.
    let changed = [(old[2].source_key.clone(), "只读第二处。".into())].into();
    assert!(standalone_plan(&s, "MCP => M-C-P", Some(&changed)).is_err());
    // The original ownership assertion uses an alternate with no new quantities.
    let map = [(old[2].source_key.clone(), "重复语句。".into())].into();
    let new = standalone_plan(&s, "MCP => M-C-P", Some(&map)).unwrap();
    assert_eq!(new[2].tts_input, "重复句。");
    assert_eq!(new[3].tts_input, "重复语句。");
}

#[test]
fn source_line_indexes_are_scoped_to_the_exact_script_not_the_unit_order() {
    use studio_engine::voice::inspect_standalone_plan;
    let split = format!("MCP{}操作完成。", "甲".repeat(112));
    let script = format!("\r\n{split}\r\n成。");
    let rows = inspect_standalone_plan(&script, "MCP => M-C-P", None).unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].source_line_index, 2);
    assert_eq!(rows[1].source_line_index, 2);
    assert_eq!(rows[2].source_line_index, 4);
    assert_eq!(rows[1].unit.narration, "成。");
    assert_eq!(rows[2].unit.narration, "成。");
    assert_ne!(rows[1].source_key, rows[2].source_key);
    let more = format!("{script}\r\n{split}");
    let next = inspect_standalone_plan(&more, "MCP => M-C-P", None).unwrap();
    assert_eq!(next[2].source_key, rows[2].source_key);
    assert!(next.iter().all(|r| r.source_key != rows[1].source_key));
}
