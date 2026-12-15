use serde::{Deserialize, Serialize};

/// Normalized [0..1] box invariant across window resizes (ZK-19).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormalizedBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PixelBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ContainViewport {
    pub container_w: f64,
    pub container_h: f64,
    pub media_w: f64,
    pub media_h: f64,
}

impl ContainViewport {
    /// Computes the fitted `contain` rectangle `(offset_x, offset_y, draw_w, draw_h)`.
    pub fn fitted_rect(&self) -> (f64, f64, f64, f64) {
        if self.media_w <= 0.0 || self.media_h <= 0.0 {
            return (0.0, 0.0, self.container_w, self.container_h);
        }
        let scale = (self.container_w / self.media_w).min(self.container_h / self.media_h);
        let draw_w = self.media_w * scale;
        let draw_h = self.media_h * scale;
        let ox = (self.container_w - draw_w) / 2.0;
        let oy = (self.container_h - draw_h) / 2.0;
        (ox, oy, draw_w, draw_h)
    }
}

pub fn normalized_to_contain(box_norm: NormalizedBox, vp: ContainViewport) -> PixelBox {
    let (ox, oy, dw, dh) = vp.fitted_rect();
    PixelBox {
        x: ox + box_norm.x * dw,
        y: oy + box_norm.y * dh,
        w: box_norm.w * dw,
        h: box_norm.h * dh,
    }
}

pub fn contain_to_normalized(box_px: PixelBox, vp: ContainViewport) -> NormalizedBox {
    let (ox, oy, dw, dh) = vp.fitted_rect();
    let safe_w = dw.max(1.0);
    let safe_h = dh.max(1.0);
    NormalizedBox {
        x: ((box_px.x - ox) / safe_w).clamp(0.0, 1.0),
        y: ((box_px.y - oy) / safe_h).clamp(0.0, 1.0),
        w: (box_px.w / safe_w).clamp(0.01, 1.0),
        h: (box_px.h / safe_h).clamp(0.01, 1.0),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MarkCandidate {
    pub target: String,
    pub confidence: f64,
    pub duplicate_matches: usize,
    pub proposed_box: Option<NormalizedBox>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum VisionResolution {
    Accepted {
        box_norm: NormalizedBox,
        in_subtitle_safe_zone: bool,
    },
    NeedsManualSelection {
        reason: String,
    },
}

/// Never guesses coordinates for low-confidence or ambiguous duplicate matches (ZK-19).
pub fn resolve_vision_candidate(candidate: &MarkCandidate) -> VisionResolution {
    if candidate.duplicate_matches > 1 {
        return VisionResolution::NeedsManualSelection {
            reason: format!(
                "「{}」在当前页出现 {} 处，请手动框选目标位置",
                candidate.target, candidate.duplicate_matches
            ),
        };
    }
    if candidate.confidence < 0.75 {
        return VisionResolution::NeedsManualSelection {
            reason: format!(
                "识别置信度偏低（{:.2}），请手动框选确认",
                candidate.confidence
            ),
        };
    }
    let Some(b) = candidate.proposed_box else {
        return VisionResolution::NeedsManualSelection {
            reason: "未返回有效区域坐标，请手动框选".to_string(),
        };
    };
    // Bottom 14% of the 16:9 frame is reserved for subtitles
    let in_safe_zone = (b.y + b.h) <= 0.86;
    VisionResolution::Accepted {
        box_norm: b,
        in_subtitle_safe_zone: in_safe_zone,
    }
}
