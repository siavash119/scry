//! Domain-neutral `QuoteHoverPreview` data model and viewport-clamped floating popup layout math.
//!
//! `QuoteHoverPreview` renders a transient, read-only floating card overlay anchored near the
//! pointer when hovering an outgoing quote/parent link or incoming reply backlink pill inside a
//! `VirtualStream`, without mutating stream layout or expanding an `InlineReplyTree` node.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::rich_text::RichTextSpan;

/// Maximum logical width of a floating `QuoteHoverPreview` card.
pub const QUOTE_HOVER_PREVIEW_MAX_WIDTH: f32 = 560.0;
/// Maximum logical height of a floating `QuoteHoverPreview` card.
pub const QUOTE_HOVER_PREVIEW_MAX_HEIGHT: f32 = 420.0;
/// Horizontal pointer offset (in logical pixels) to keep the popup clear of the hovered link.
pub const QUOTE_HOVER_PREVIEW_OFFSET_X: f32 = 14.0;
/// Vertical pointer offset (in logical pixels) to keep the popup clear of the hovered link.
pub const QUOTE_HOVER_PREVIEW_OFFSET_Y: f32 = 12.0;
/// Minimum margin (in logical pixels) between the popup and the window viewport edges.
pub const QUOTE_HOVER_PREVIEW_EDGE_MARGIN: f32 = 8.0;
/// Debounce duration (ms) before initiating an async network cross-thread fetch on hover.
pub const QUOTE_HOVER_PREVIEW_NETWORK_DEBOUNCE_MS: u64 = 150;
/// Maximum thumbnail box dimension (in logical pixels) inside a `QuoteHoverPreview` card.
pub const QUOTE_HOVER_PREVIEW_THUMB_BOX: f32 = 96.0;

/// Readiness state of a [`QuoteHoverPreviewCard`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum QuoteHoverPreviewStatus {
    /// Post content is resolved and ready to render.
    #[default]
    Ready,
    /// Post is being fetched asynchronously (e.g. Chan cross-thread lookup).
    Loading(String),
    /// Referenced post is unavailable, 404, or not yet loaded in the current session.
    Unavailable(String),
}

/// Toolkit-independent projection of a floating `QuoteHoverPreview` card.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct QuoteHoverPreviewCard {
    /// Primary author / display name / handle shown in the header.
    pub author: String,
    /// Secondary header metadata chips (post `#`, timestamp, poster ID, site/board).
    pub header_meta: Vec<String>,
    /// Whether the previewed post belongs to the user (`(You)` badge).
    pub is_you: bool,
    /// Whether the previewed post is the thread OP (`OP` badge).
    pub is_op: bool,
    /// Optional subject or title line.
    pub title: Option<String>,
    /// Optional locally cached thumbnail file path (strictly non-blocking lookup).
    pub thumbnail_path: Option<PathBuf>,
    /// Optional thumbnail URL key for in-memory `MediaStore` cache lookup.
    pub thumbnail_url: Option<String>,
    /// Styled rich-text body spans (greentext, quote links, formatting, URLs).
    pub body_spans: Vec<RichTextSpan<()>>,
    /// Readiness status (`Ready`, `Loading`, or `Unavailable`).
    pub status: QuoteHoverPreviewStatus,
}

impl QuoteHoverPreviewCard {
    /// Builds a compact loading stub card for an in-flight async fetch.
    pub fn loading(label: impl Into<String>) -> Self {
        Self {
            status: QuoteHoverPreviewStatus::Loading(label.into()),
            ..Self::default()
        }
    }

    /// Builds a compact status card for an unloaded or 404 target.
    pub fn unavailable(label: impl Into<String>) -> Self {
        Self {
            status: QuoteHoverPreviewStatus::Unavailable(label.into()),
            ..Self::default()
        }
    }

    /// Returns a copy of this preview card with any body span whose `hover_preview_key` matches
    /// `origin_key` marked as a `ParentQuoteReference` (`is_parent_ref = true`).
    pub fn with_parent_origin_key(&self, origin_key: Option<&str>) -> Self {
        match origin_key.filter(|k| !k.is_empty()) {
            Some(k) => self.with_parent_origin_keys(&[k.to_string()]),
            None => self.clone(),
        }
    }

    /// Returns a copy of this preview card with any body span whose `hover_preview_key` matches
    /// any key in `origin_keys` marked as a `ParentQuoteReference` (`is_parent_ref = true`).
    pub fn with_parent_origin_keys(&self, origin_keys: &[String]) -> Self {
        let mut out = self.clone();
        if !origin_keys.is_empty() {
            for span in &mut out.body_spans {
                if let Some(ref hk) = span.hover_preview_key
                    && !hk.is_empty()
                    && origin_keys.iter().any(|ok| ok == hk)
                {
                    span.is_parent_ref = true;
                }
            }
        }
        out
    }
}

/// Computes the maximum `[width, height]` logical bounds for a floating `QuoteHoverPreview`
/// card inside `viewport`, keeping `QUOTE_HOVER_PREVIEW_EDGE_MARGIN` on each side.
pub fn compute_quote_hover_preview_max_size(viewport: [f32; 2]) -> [f32; 2] {
    let vp_w = if viewport[0].is_finite() {
        viewport[0].max(0.0)
    } else {
        0.0
    };
    let vp_h = if viewport[1].is_finite() {
        viewport[1].max(0.0)
    } else {
        0.0
    };
    let margin_both = 2.0 * QUOTE_HOVER_PREVIEW_EDGE_MARGIN;
    let max_w = QUOTE_HOVER_PREVIEW_MAX_WIDTH.min((vp_w - margin_both).max(160.0));
    let max_h = QUOTE_HOVER_PREVIEW_MAX_HEIGHT.min((vp_h - margin_both).max(100.0));
    [max_w, max_h]
}

/// Computes the top-left `[x, y]` logical coordinates for a floating `QuoteHoverPreview` popup
/// of `popup_size` inside `viewport`, anchored near `pointer`:
///
/// 1. Prefers `pointer + (+OFFSET_X, +OFFSET_Y)` (below-right of the pointer).
/// 2. Automatically flips left of the pointer when overflowing the right viewport edge.
/// 3. Automatically flips above the pointer when overflowing the bottom viewport edge.
/// 4. Clamps strictly within `[EDGE_MARGIN, viewport - popup - EDGE_MARGIN]` (falling back to
///    `EDGE_MARGIN` when the viewport is narrower/shorter than the popup).
pub fn compute_quote_hover_preview_pos(
    pointer: [f32; 2],
    popup_size: [f32; 2],
    viewport: [f32; 2],
) -> [f32; 2] {
    let margin = QUOTE_HOVER_PREVIEW_EDGE_MARGIN;
    let vp_w = if viewport[0].is_finite() {
        viewport[0].max(0.0)
    } else {
        0.0
    };
    let vp_h = if viewport[1].is_finite() {
        viewport[1].max(0.0)
    } else {
        0.0
    };
    let pw = if popup_size[0].is_finite() {
        popup_size[0].clamp(0.0, QUOTE_HOVER_PREVIEW_MAX_WIDTH)
    } else {
        0.0
    };
    let ph = if popup_size[1].is_finite() {
        popup_size[1].clamp(0.0, QUOTE_HOVER_PREVIEW_MAX_HEIGHT)
    } else {
        0.0
    };
    let px = if pointer[0].is_finite() {
        pointer[0]
    } else {
        margin
    };
    let py = if pointer[1].is_finite() {
        pointer[1]
    } else {
        margin
    };

    let max_x = (vp_w - margin - pw).max(margin);
    let max_y = (vp_h - margin - ph).max(margin);

    let right_x = px + QUOTE_HOVER_PREVIEW_OFFSET_X;
    let left_x = px - QUOTE_HOVER_PREVIEW_OFFSET_X - pw;
    let x = if right_x + pw <= vp_w - margin {
        right_x.clamp(margin, max_x)
    } else if left_x >= margin || px > vp_w * 0.5 {
        left_x.clamp(margin, max_x)
    } else {
        right_x.clamp(margin, max_x)
    };

    let below_y = py + QUOTE_HOVER_PREVIEW_OFFSET_Y;
    let above_y = py - QUOTE_HOVER_PREVIEW_OFFSET_Y - ph;
    let y = if below_y + ph <= vp_h - margin {
        below_y.clamp(margin, max_y)
    } else if above_y >= margin || py > vp_h * 0.5 {
        above_y.clamp(margin, max_y)
    } else {
        below_y.clamp(margin, max_y)
    };

    [x, y]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quote_hover_preview_pos_prefers_below_right_and_flips_at_edges() {
        let vp = [1280.0, 800.0];
        let sz = [360.0, 200.0];

        // Open space: below-right of pointer.
        let p_open = compute_quote_hover_preview_pos([100.0, 100.0], sz, vp);
        assert_eq!(
            p_open,
            [
                100.0 + QUOTE_HOVER_PREVIEW_OFFSET_X,
                100.0 + QUOTE_HOVER_PREVIEW_OFFSET_Y
            ]
        );

        // Near right edge: flips left of pointer without overlapping pointer X.
        let p_right = compute_quote_hover_preview_pos([1100.0, 100.0], sz, vp);
        assert!(p_right[0] + sz[0] <= 1100.0);
        assert!(p_right[0] >= QUOTE_HOVER_PREVIEW_EDGE_MARGIN);
        assert_eq!(p_right[1], 100.0 + QUOTE_HOVER_PREVIEW_OFFSET_Y);

        // Near bottom edge: flips above pointer without overlapping pointer Y.
        let p_bottom = compute_quote_hover_preview_pos([100.0, 720.0], sz, vp);
        assert_eq!(p_bottom[0], 100.0 + QUOTE_HOVER_PREVIEW_OFFSET_X);
        assert!(p_bottom[1] + sz[1] <= 720.0);
        assert!(p_bottom[1] >= QUOTE_HOVER_PREVIEW_EDGE_MARGIN);

        // Near bottom-right corner: flips both left and above.
        let p_corner = compute_quote_hover_preview_pos([1200.0, 760.0], sz, vp);
        assert!(p_corner[0] + sz[0] <= 1200.0);
        assert!(p_corner[1] + sz[1] <= 760.0);

        // Tiny viewport & non-finite inputs clamp cleanly without NaN or negative coords.
        let p_tiny = compute_quote_hover_preview_pos([f32::NAN, f32::INFINITY], sz, [200.0, 100.0]);
        assert_eq!(p_tiny, [QUOTE_HOVER_PREVIEW_EDGE_MARGIN, QUOTE_HOVER_PREVIEW_EDGE_MARGIN]);
    }

    #[test]
    fn quote_hover_preview_setting_defaults_true_and_roundtrips_serde() {
        let def = crate::ShellSettings::default();
        assert!(def.quote_hover_preview);
        let legacy: crate::ShellSettings = serde_json::from_str("{}").expect("legacy json");
        assert!(legacy.quote_hover_preview);
        let disabled = crate::ShellSettings {
            quote_hover_preview: false,
            ..crate::ShellSettings::default()
        };
        let raw = serde_json::to_string(&disabled).expect("serialize");
        let parsed: crate::ShellSettings = serde_json::from_str(&raw).expect("deserialize");
        assert!(!parsed.quote_hover_preview);
    }
}
