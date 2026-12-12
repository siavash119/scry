//! Toolkit-free 1D vertical scroll-clamping geometry, stream geometry cache keying,
//! and shared middle-click autoscroll threshold constants.

use std::hash::{Hash, Hasher};

use crate::profile::FocusScrollAlignment;
use crate::virtual_stream::CardWidthMode;

/// Default vertical viewport padding inset (`12.0`px) used when clamping cards into view.
pub const DEFAULT_SCROLL_INSET: f32 = 12.0;

/// Minimum pointer drag distance (`6.0`px) that upgrades a middle-button press into hold-to-drag
/// autoscroll rather than click-to-toggle autoscroll.
pub const AUTOSCROLL_HOLD_DRAG_PX: f32 = 6.0;

/// Hold duration (`220`ms) after which releasing the middle button exits autoscroll instead of
/// latching click-to-toggle autoscroll.
pub const AUTOSCROLL_HOLD_DURATION_MS: u64 = 220;

/// Hold duration in seconds matching [`AUTOSCROLL_HOLD_DURATION_MS`].
pub const AUTOSCROLL_HOLD_DURATION_SECS: f64 = 0.22;

/// 1D vertical screen-space interval `[top, bottom]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct VerticalSpan {
    pub top: f32,
    pub bottom: f32,
}

impl VerticalSpan {
    #[inline]
    pub const fn new(top: f32, bottom: f32) -> Self {
        Self { top, bottom }
    }

    #[inline]
    pub const fn from_top_height(top: f32, height: f32) -> Self {
        Self {
            top,
            bottom: top + height,
        }
    }

    #[inline]
    pub fn height(self) -> f32 {
        (self.bottom - self.top).max(0.0)
    }

    #[inline]
    pub fn center(self) -> f32 {
        0.5 * (self.top + self.bottom)
    }
}

/// Alignment rule applied when resolving a widget's vertical span against the active scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAlignmentMode {
    /// Step-wise focus navigation (`is_down == true` when moving forward, `false` when moving backward).
    FocusStep { is_down: bool },
    /// Explicit edge alignment (`align_top == true` aligns top edge, `false` aligns bottom edge).
    AlignEdge { align_top: bool },
    /// Inline media expansion visibility check.
    ExpandedMedia,
    /// Card expansion visibility check (expanding overflow text or nested child cards).
    ExpandedCard,
    /// Card collapse visibility check (collapsing overflow text or nested child cards).
    CollapsedCard,
}

/// Computes the signed vertical scroll delta (`+` = scroll down, `-` = scroll up) required to
/// satisfy `mode` with `inset` (clamped to `>= 0.0`) and `focus_alignment`, returning `None`
/// when already aligned.
pub fn compute_vertical_scroll_delta(
    card: VerticalSpan,
    viewport: VerticalSpan,
    mode: ScrollAlignmentMode,
    inset: f32,
    focus_alignment: FocusScrollAlignment,
) -> Option<f32> {
    let eff_inset = inset.max(0.0);
    let card_top = card.top;
    let card_bottom = card.bottom;
    let card_height = card.height();
    let win_top = viewport.top + eff_inset;
    let win_bottom = viewport.bottom - eff_inset;
    let win_height = (win_bottom - win_top).max(0.0);

    match mode {
        ScrollAlignmentMode::FocusStep { is_down } => match focus_alignment {
            FocusScrollAlignment::AlwaysTop => {
                let d = card_top - win_top;
                (d.abs() > 1.0).then_some(d)
            }
            FocusScrollAlignment::TopWhenScrolling => {
                if card_height > win_height || card_top < win_top || card_bottom > win_bottom {
                    let d = card_top - win_top;
                    (d.abs() > 1.0).then_some(d)
                } else {
                    None
                }
            }
            FocusScrollAlignment::NearestEdge => {
                if is_down {
                    if card_height > win_height {
                        let d = card_top - win_top;
                        (d.abs() > 1.0).then_some(d)
                    } else if card_bottom > win_bottom {
                        Some(card_bottom - win_bottom)
                    } else if card_top < win_top {
                        Some(card_top - win_top)
                    } else {
                        None
                    }
                } else if card_height > win_height {
                    let d = card_bottom - win_bottom;
                    (d.abs() > 1.0).then_some(d)
                } else if card_top < win_top {
                    Some(card_top - win_top)
                } else if card_bottom > win_bottom {
                    Some(card_bottom - win_bottom)
                } else {
                    None
                }
            }
        },
        ScrollAlignmentMode::AlignEdge { align_top } => {
            let d = if align_top {
                card_top - win_top
            } else {
                card_bottom - win_bottom
            };
            (d.abs() > 0.5).then_some(d)
        }
        ScrollAlignmentMode::ExpandedMedia => {
            let d = if card_height >= win_height || card_top < win_top {
                card_top - win_top
            } else if card_bottom > win_bottom {
                card_bottom - win_bottom
            } else {
                0.0
            };
            (d.abs() > 1.0).then_some(d)
        }
        ScrollAlignmentMode::ExpandedCard => {
            let d = if card_bottom > win_bottom {
                if card_height <= win_height {
                    card_bottom - win_bottom
                } else {
                    card_top - win_top
                }
            } else {
                0.0
            };
            (d.abs() > 1.0).then_some(d)
        }
        ScrollAlignmentMode::CollapsedCard => {
            let d = if card_top < win_top {
                card_top - win_top
            } else if card_bottom > win_bottom {
                if card_height <= win_height {
                    card_bottom - win_bottom
                } else {
                    card_top - win_top
                }
            } else {
                0.0
            };
            (d.abs() > 1.0).then_some(d)
        }
    }
}

/// Computes the vertical scroll adjustment after inline media expansion or collapse using a
/// caller-specified vertical `inset`.
pub fn compute_expanded_media_vertical_scroll_delta(
    media: VerticalSpan,
    post: Option<VerticalSpan>,
    viewport: VerticalSpan,
    is_expanded: bool,
    is_selected_post: bool,
    inset: f32,
) -> Option<f32> {
    let eff_inset = inset.max(0.0);
    let media_top = media.top;
    let media_bottom = media.bottom;
    let media_height = media.height();
    let win_top = viewport.top + eff_inset;
    let win_bottom = viewport.bottom - eff_inset;
    let win_height = (win_bottom - win_top).max(0.0);

    if !is_expanded {
        let top = post.map_or(media_top, |post_span| post_span.top.min(media_top));
        let d = if top < win_top { top - win_top } else { 0.0 };
        return (d.abs() > 1.0).then_some(d);
    }

    let d = if media_height >= win_height || media_top < win_top {
        media_top - win_top
    } else if is_selected_post
        && let Some(post_span) = post
        && post_span.bottom > win_bottom
        && {
            let post_delta = post_span.bottom - win_bottom;
            (media_top - post_delta) >= win_top - 0.5
                && (media_bottom - post_delta) <= win_bottom + 0.5
        }
    {
        post_span.bottom - win_bottom
    } else if media_bottom > win_bottom {
        media_bottom - win_bottom
    } else {
        0.0
    };
    (d.abs() > 1.0).then_some(d)
}

/// Returns `true` when `span` overlaps `viewport` vertically by at least half of
/// `min(span.height(), viewport.height() * 0.5)`.
pub fn is_span_substantially_visible(span: VerticalSpan, viewport: VerticalSpan) -> bool {
    let vp_h = viewport.height().max(1.0);
    let h = span.height().max(1.0);
    let ov = (span.bottom.min(viewport.bottom) - span.top.max(viewport.top)).max(0.0);
    ov >= h.min(vp_h * 0.5) * 0.5
}

/// Resolves the clamped focused index across rendered `(index, span)` pairs, preserving
/// `current_focused_idx` whenever its span remains substantially visible in `viewport` and
/// otherwise picking the substantially visible item closest to the viewport's vertical center.
pub fn resolve_clamped_focus_by_spans(
    current_focused_idx: Option<usize>,
    viewport: VerticalSpan,
    items: &[(usize, VerticalSpan)],
) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    if let Some(cur) = current_focused_idx
        && let Some(&(_, cur_span)) = items.iter().find(|&&(idx, _)| idx == cur)
        && is_span_substantially_visible(cur_span, viewport)
    {
        return Some(cur);
    }

    let vp_center_y = viewport.center();
    let mut best: Option<(usize, f32)> = None;
    for &(idx, span) in items {
        if is_span_substantially_visible(span, viewport) {
            let dy = (span.center() - vp_center_y).abs();
            if best.is_none_or(|(_, prev_dy)| dy < prev_dy) {
                best = Some((idx, dy));
            }
        }
    }
    best.map(|(idx, _)| idx)
}

/// Computes a `u64` geometry cache key incorporating viewport width, optional viewport height,
/// font scale, [`CardWidthMode`], max card width, and caller-provided state hash.
pub fn compute_stream_geometry_key(
    viewport_width: f32,
    viewport_height: f32,
    font_scale: f32,
    width_mode: CardWidthMode,
    max_card_width: f32,
    state_hash: u64,
    include_viewport_height: bool,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (viewport_width.max(1.0).round() as u32).hash(&mut hasher);
    if include_viewport_height {
        (viewport_height.max(1.0).round() as u32).hash(&mut hasher);
    }
    ((font_scale.clamp(0.5, 3.0) * 1000.0).round() as u32).hash(&mut hasher);
    width_mode.hash(&mut hasher);
    (max_card_width.max(0.0).round() as u32).hash(&mut hasher);
    state_hash.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_scroll_delta_covers_all_focus_alignment_modes_and_edges() {
        let vp = VerticalSpan::new(100.0, 500.0); // win_top=112, win_bottom=488, win_h=376

        // Already visible normal card
        let vis = VerticalSpan::new(180.0, 260.0);
        assert_eq!(
            compute_vertical_scroll_delta(
                vis,
                vp,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::NearestEdge,
            ),
            None
        );
        assert_eq!(
            compute_vertical_scroll_delta(
                vis,
                vp,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::TopWhenScrolling,
            ),
            None
        );
        assert_eq!(
            compute_vertical_scroll_delta(
                vis,
                vp,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::AlwaysTop,
            ),
            Some(68.0)
        );

        // Tall card stepping upward (`k`): NearestEdge aligns bottom, TopWhenScrolling aligns top
        let tall = VerticalSpan::new(50.0, 650.0);
        assert_eq!(
            compute_vertical_scroll_delta(
                tall,
                vp,
                ScrollAlignmentMode::FocusStep { is_down: false },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::NearestEdge,
            ),
            Some(650.0 - 488.0)
        );
        assert_eq!(
            compute_vertical_scroll_delta(
                tall,
                vp,
                ScrollAlignmentMode::FocusStep { is_down: false },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::TopWhenScrolling,
            ),
            Some(50.0 - 112.0)
        );
    }

    #[test]
    fn expanded_media_scroll_delta_prefers_showing_selected_post_tail_when_media_stays_in_view() {
        let vp = VerticalSpan::new(0.0, 500.0); // win_top=12, win_bottom=488
        let media = VerticalSpan::new(200.0, 420.0);
        let post = VerticalSpan::new(180.0, 540.0); // extends 52px past win_bottom; media stays >= 148 >= 12
        assert_eq!(
            compute_expanded_media_vertical_scroll_delta(
                media,
                Some(post),
                vp,
                true,
                true,
                DEFAULT_SCROLL_INSET,
            ),
            Some(540.0 - 488.0)
        );
        // Collapse scrolls back up if post header is above win_top
        let off_top = VerticalSpan::new(-40.0, 100.0);
        assert_eq!(
            compute_expanded_media_vertical_scroll_delta(
                VerticalSpan::new(10.0, 80.0),
                Some(off_top),
                vp,
                false,
                true,
                DEFAULT_SCROLL_INSET,
            ),
            Some(-40.0 - 12.0)
        );
    }

    #[test]
    fn resolve_clamped_focus_preserves_visible_current_and_picks_center_otherwise() {
        let vp = VerticalSpan::new(0.0, 400.0);
        let items = [
            (0, VerticalSpan::new(-300.0, -50.0)),
            (1, VerticalSpan::new(150.0, 260.0)),
            (2, VerticalSpan::new(300.0, 390.0)),
        ];
        assert_eq!(resolve_clamped_focus_by_spans(Some(2), vp, &items), Some(2));
        assert_eq!(resolve_clamped_focus_by_spans(Some(0), vp, &items), Some(1));
    }

    #[test]
    fn stream_geometry_key_is_deterministic_and_sensitive_to_dimensions() {
        let k1 = compute_stream_geometry_key(960.0, 720.0, 1.0, CardWidthMode::Tight, 800.0, 7, false);
        let k2 = compute_stream_geometry_key(960.0, 900.0, 1.0, CardWidthMode::Tight, 800.0, 7, false);
        let k3 = compute_stream_geometry_key(960.0, 900.0, 1.0, CardWidthMode::Tight, 800.0, 7, true);
        let k4 = compute_stream_geometry_key(800.0, 720.0, 1.0, CardWidthMode::Tight, 800.0, 7, false);
        assert_eq!(k1, k2);
        assert_ne!(k2, k3);
        assert_ne!(k1, k4);
    }
}
