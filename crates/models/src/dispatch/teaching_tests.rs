use super::*;
use serde_json::{json, Value};
fn prepared() -> Prepared {
    let mut f = super::super::tests::fixture();
    let text = [
        "虚构：工单课".into(),
        "记录负责人，建议 15 分钟内登记。".into(),
        "建议不等于承诺".into(),
    ];
    let changed = Some(super::super::digest(&text).unwrap());
    f.selected[0].text = Some(text);
    f.scope.pages[0].text_sha256 = changed;
    f.confirmed_scope_sha = f.scope.compute_scope_sha().unwrap();
    f.build().unwrap()
}
fn packet() -> Value {
    let pair = json!({"question":"“建议”能改写成“承诺”吗？","options":["A. 能","B. 不能"]});
    json!({"lesson":{"schema_version":1,"chapters":[{"key":"c1","title":"工单登记"}],
        "core_items":[{"page":1,"key":"k1","source_id":"p1_body","quote":"记录负责人，建议 15 分钟内登记。","text":"及时登记"},
                      {"page":1,"key":"k2","source_id":"p1_notes","quote":"建议不等于承诺","text":"区分措辞"}],
        "units":[{"page":1,"chapter":"c1","kind":"lecture","tone":"neutral","narration":"记录负责人，建议 15 分钟内登记。","core_keys":["k1"],
                "mark":{"target":"负责人","anchor":"记录负责人","kind":"underline"}},
                {"page":1,"chapter":"c1","kind":"question","tone":"question","pair":"q1","core_keys":["k2"],"narration":"两种说法含义相同吗？","card":pair},
                {"page":1,"chapter":"c1","kind":"answer","tone":"explanation","pair":"q1","core_keys":["k2"],"narration":"建议不等于承诺。",
                "card":{"question":pair["question"],"options":pair["options"],"answer":"B. 不能","takeaway":"保留原意。"}}],
        "gaps":[]},"boards":[{"unit_index":0,"title":"行动","items":[{"text":"负责人","anchor":"记录负责人"}]}]})
}
fn run(v: Value) -> Result<ValidatedTeaching, &'static str> {
    verify(&prepared(), &v.to_string())
}

#[test]
fn projects_reference_bound_lesson_and_paired_cards_without_producing_draft() {
    let verified = run(packet()).unwrap();
    assert_eq!(verified.pages.len(), 1);
    assert_eq!(verified.pages[0].source, "body");
    assert_eq!(verified.proposal.units.len(), 3);
    assert_eq!(verified.proposal.boards[0].items[0].text, "负责人");
    assert!(verified
        .proposal
        .review_notes
        .iter()
        .any(|n| n.code == "mark_needs_review"));
    let json = serde_json::to_value(&verified).unwrap();
    assert!(json.pointer("/proposal/units/1/card/answer").is_none());
    assert!(json.pointer("/proposal/units/0/mark/box").is_none());
    assert!(json.pointer("/proposal/reviewed").is_none());
    assert_eq!(
        serde_json::from_value::<ValidatedTeaching>(json)
            .unwrap()
            .proposal
            .core_items
            .len(),
        2
    );
}

#[test]
fn rejects_unselected_blocks_wrong_scope_truncated_or_unverbatim_quote() {
    for (path, v) in [
        ("/lesson/core_items/0/page", json!(2)),
        ("/lesson/core_items/0/source_id", json!("p2_body")),
        ("/lesson/core_items/0/source_id", json!("p1_notes")),
        ("/lesson/core_items/0/quote", json!("禁止 15 分钟内登记")),
        ("/lesson/core_items/0/quote", json!("建议 1")),
        ("/lesson/core_items/0/quote", json!("5 分钟")),
        ("/lesson/units/0/core_keys", json!(["out-of-window"])),
        ("/lesson/units/0/mark/target", json!("备注中的词")),
        ("/lesson/units/0/mark/anchor", json!("不在旁白")),
    ] {
        let mut r = packet();
        *r.pointer_mut(path).unwrap() = v;
        assert!(run(r).is_err(), "{path}");
    }
    assert!(exact_quote("第 15 项然后是 5 项", "5 项"));
    assert!(!exact_quote("需 1.50 秒", "1"));
    assert!(!exact_quote("需 1.50 秒", "50 秒"));
    assert!(!exact_quote("需 １５ 项", "５ 项"));
}

#[test]
fn rejects_invalid_shapes_board_pairing_and_answer_leaks() {
    for (path, v) in [
        ("/lesson/schema_version", json!(2)),
        ("/lesson/units/2/pair", json!("q99")),
        ("/lesson/units/2/card/answer", json!("C. 都不是")),
        ("/lesson/units/2/card/options", json!(["B. 不能", "A. 能"])),
        ("/lesson/units/1/narration", json!("正确答案是第二项。")),
        ("/lesson/units/2/tone", json!("auto-approve")),
        ("/boards/0/items/0/text", json!("原文不支持的词")),
        ("/boards/0/items/0/anchor", json!("其他段的触发词")),
        ("/boards/0/items", json!([])),
        ("/boards/0/unit_index", json!(1)),
    ] {
        let mut r = packet();
        *r.pointer_mut(path).unwrap() = v;
        assert!(run(r).is_err(), "{path}");
    }
    let mut r = packet();
    r["lesson"]["units"][1]["card"]["takeaway"] = json!("保留原意。");
    assert!(run(r).is_err());
    let mut r = packet();
    r["lesson"]["units"][0]["mark"]["box"] = json!([0, 0, 1, 1]);
    assert!(run(r).is_err());
    let mut r = packet();
    r["lesson"]["units"][0]["mark"] = Value::Null;
    assert!(run(r).is_err());
}

#[test]
fn rejects_duplicates_extra_fields_uncovered_and_oversized() {
    let p = prepared();
    assert!(verify(
        &p,
        r#"{"gaps":[{"page":1,"reason":"缺口","reason":"另一条"}]}"#
    )
    .is_err());
    assert!(verify(
        &p,
        r#"{"gaps":[{"page":1,"reason":"缺口"}],"approved":true}"#
    )
    .is_err());
    assert!(verify(&p, &"x".repeat(129000)).is_err());
    let mut r = packet();
    r["lesson"]["units"][0]["narration"] = json!("字".repeat(2001));
    assert!(run(r).is_err());
    let mut r = packet();
    r["lesson"]["chapters"]
        .as_array_mut()
        .unwrap()
        .push(json!({"key":"c2","title":"多余章节"}));
    assert!(run(r).is_err());
    let mut r = packet();
    r["lesson"]["core_items"].as_array_mut().unwrap().push(json!({"page":1,"key":"k3","source_id":"p1_notes","quote":"建议不等于承诺","text":"遗漏要点"}));
    assert!(run(r).is_err());
}

#[test]
fn gaps_cover_every_unusable_page_and_never_fabricate_quotation() {
    let mut p = prepared();
    p.input.selected.push(Page {
        page: 7,
        text: None,
        image: Some("authorized-image-fixture".into()),
    });
    assert_eq!(verify(&p, &packet().to_string()).unwrap_err(), COVERAGE);
    let mut r = packet();
    r["lesson"]["gaps"] = json!([{"page":7,"reason":"仅有图片，待人工核对"}]);
    let ok = verify(&p, &r.to_string()).unwrap();
    assert_eq!(ok.pages.len(), 1);
    assert_eq!(ok.proposal.gaps[0].page, 7);
    p.input.selected.remove(0);
    let v = verify(&p, r#"{"gaps":[{"page":7,"reason":"图中没有可核对原句"}]}"#).unwrap();
    assert!(v.proposal.units.is_empty() && v.pages.is_empty());
    assert!(verify(&p, r#"{"gaps":[{"page":1,"reason":"不在授权中"}]}"#).is_err());
}

#[test]
fn two_page_window_chapter_and_order_cannot_be_reversed() {
    let mut p = prepared();
    p.input.selected.push(Page {
        page: 4,
        text: Some(["摘要".into(), "保留原意".into(), "".into()]),
        image: None,
    });
    let mut r = packet();
    r["lesson"]["chapters"]
        .as_array_mut()
        .unwrap()
        .push(json!({"key":"c2","title":"小结"}));
    r["lesson"]["core_items"].as_array_mut().unwrap().push(
        json!({"page":4,"key":"k3","source_id":"p4_body","quote":"保留原意","text":"保留原意"}),
    );
    r["lesson"]["units"].as_array_mut().unwrap().push(json!({"page":4,"chapter":"c2","kind":"summary","tone":"closing","core_keys":["k3"],"narration":"因此要保留原意。"}));
    assert_eq!(verify(&p, &r.to_string()).unwrap().pages.len(), 2);
    r["lesson"]["units"].as_array_mut().unwrap().swap(0, 3);
    assert!(verify(&p, &r.to_string()).is_err());
}

#[test]
fn warns_on_numeric_token_substitution_and_ambiguous_mark_without_fake_boxes() {
    let mut r = packet();
    r["lesson"]["units"][0]["narration"] = json!("记录负责人，建议 150 分钟内登记。");
    let mut p = prepared();
    p.input.selected[0].text.as_mut().unwrap()[0] = "负责人".to_string();
    let ok = verify(&p, &r.to_string()).unwrap();
    assert!(ok
        .proposal
        .review_notes
        .iter()
        .any(|w| w.code == "numeric_drift"));
    assert!(ok
        .proposal
        .review_notes
        .iter()
        .any(|w| w.code == "mark_needs_review" && w.message.contains("重复")));
}
