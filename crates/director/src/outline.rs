use serde::{Deserialize, Serialize};
use studio_domain::DraftCourse;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutlineWindow {
    pub start_page: u32,
    pub end_page: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CoverageIssue {
    pub page: u32,
    pub core_id: String,
    pub reason: String,
}

/// Splits long courses into contiguous page windows for incremental outline generation (ZK-17).
pub fn plan_windows(total_pages: u32, window_size: u32) -> Vec<OutlineWindow> {
    let size = window_size.max(1);
    let mut out = Vec::new();
    let mut start = 1;
    while start <= total_pages {
        let end = (start + size - 1).min(total_pages);
        out.push(OutlineWindow {
            start_page: start,
            end_page: end,
        });
        start = end + 1;
    }
    out
}

/// Verifies every `core_item` is referenced by at least one unit on the exact same page (ZK-17).
pub fn verify_outline_coverage(course: &DraftCourse) -> Vec<CoverageIssue> {
    let mut issues = Vec::new();
    for core in &course.core_items {
        let covered_same_page = course
            .units
            .iter()
            .any(|u| u.page == core.page && u.core_ids.iter().any(|id| id == &core.id));
        if !covered_same_page {
            issues.push(CoverageIssue {
                page: core.page,
                core_id: core.id.clone(),
                reason: "核心要点未被同页语段覆盖".to_string(),
            });
        }
    }
    issues
}

/// Highlights high-risk negations, units, deadlines, and qualifiers for human review (ZK-17).
pub fn detect_sensitive_tokens(text: &str) -> Vec<String> {
    let markers = [
        "不得", "严禁", "禁止", "不能", "必须", "仅限", "MPa", "kV", "℃", "小时", "分钟", "秒",
    ];
    markers
        .iter()
        .filter(|m| text.contains(**m))
        .map(|m| (*m).to_string())
        .collect()
}
