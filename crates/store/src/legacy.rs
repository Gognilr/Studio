//! Legacy course & V3 structure whitelist metadata import (ZK-25).
//! Never executes legacy profiles or fabricates lossless migration.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LegacyImportStatus {
    ImportedReadOnlyCopy,
    ReadOnlyLossyWarning,
    Unrecognized,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyProjectInspection {
    pub format: String,
    pub title: String,
    pub status: LegacyImportStatus,
    pub review_bound: bool,
    pub explanation: String,
}

/// Inspects a legacy course directory using strict metadata whitelist (never executes old scripts/profiles).
pub fn inspect_legacy_project(dir: &Path) -> LegacyProjectInspection {
    let course_json = dir.join("course.json");
    let v3_manifest = dir.join("v3_course_plan.json");

    if course_json.exists() {
        if let Ok(raw) = fs::read_to_string(&course_json) {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
                let title = val
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("未命名旧课程")
                    .to_string();
                let has_unknown_custom_effects = val.get("custom_macros").is_some();
                return LegacyProjectInspection {
                    format: "legacy_course".to_string(),
                    title,
                    status: if has_unknown_custom_effects {
                        LegacyImportStatus::ReadOnlyLossyWarning
                    } else {
                        LegacyImportStatus::ImportedReadOnlyCopy
                    },
                    review_bound: false,
                    explanation: if has_unknown_custom_effects {
                        "包含旧版自定义宏动作，无法无损转换，已按只读模式展示".to_string()
                    } else {
                        "已按只读副本导入元数据，审阅记录未绑定，进入新流程前需重新核验".to_string()
                    },
                };
            }
        }
    }

    if v3_manifest.exists() {
        return LegacyProjectInspection {
            format: "legacy_v3".to_string(),
            title: dir
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("V3 旧课程")
                .to_string(),
            status: LegacyImportStatus::ImportedReadOnlyCopy,
            review_bound: false,
            explanation: "已识别 V3 目录结构，未执行旧版 profile，需重绑本机讲师与资源后重新核验"
                .to_string(),
        };
    }

    LegacyProjectInspection {
        format: "unknown".to_string(),
        title: "无法识别目录".to_string(),
        status: LegacyImportStatus::Unrecognized,
        review_bound: false,
        explanation: "未找到受支持的 course.json 或 v3_course_plan.json".to_string(),
    }
}
