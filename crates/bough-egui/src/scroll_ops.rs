//! Domain-neutral viewport scroll-clamping geometry shared across `bough-egui` stream surfaces.

use bough_runtime::{ScrollAlignMode, ScrollOp};
use egui::Rect;

/// Default vertical viewport padding inset (`12.0`px) used when clamping cards into view.
pub const DEFAULT_SCROLL_INSET: f32 = 12.0;

/// Resolved screen-space bounds of a target card and its enclosing scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WidgetPlacement {
    pub card_screen_bounds: Rect,
    pub viewport_screen_bounds: Rect,
}

/// Screen-space bounds of an inline media element and its optional enclosing card inside a
/// scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ExpandedMediaPlacement {
    pub media_screen_bounds: Rect,
    pub post_screen_bounds: Option<Rect>,
    pub viewport_screen_bounds: Rect,
    pub content_height: Option<f32>,
}

/// Alignment rule applied when resolving a widget's screen bounds against the active scrollable viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollAlignmentMode {
    FocusStep { is_down: bool },
    AlignEdge { align_top: bool },
    ExpandedMedia,
    ExpandedCard,
    CollapsedCard,
}

impl From<ScrollAlignMode> for ScrollAlignmentMode {
    fn from(value: ScrollAlignMode) -> Self {
        match value {
            ScrollAlignMode::FocusStep { is_down } => Self::FocusStep { is_down },
            ScrollAlignMode::AlignEdge { align_top } => Self::AlignEdge { align_top },
            ScrollAlignMode::ExpandedCard => Self::ExpandedCard,
            ScrollAlignMode::CollapsedCard => Self::CollapsedCard,
            ScrollAlignMode::ExpandedMedia { .. } => Self::ExpandedMedia,
        }
    }
}

/// Computes the vertical scroll adjustment needed to satisfy `mode` inside the scrollable
/// viewport using a caller-specified vertical `inset` (clamped to `>= 0.0`).
pub fn compute_placement_scroll_delta_with_inset(
    placement: &WidgetPlacement,
    mode: ScrollAlignmentMode,
    inset: f32,
) -> Option<f32> {
    let eff_inset = inset.max(0.0);
    let card_top = placement.card_screen_bounds.min.y;
    let card_bottom = placement.card_screen_bounds.max.y;
    let card_height = placement.card_screen_bounds.height();
    let win_top = placement.viewport_screen_bounds.min.y + eff_inset;
    let win_bottom = placement.viewport_screen_bounds.max.y - eff_inset;
    let win_height = (win_bottom - win_top).max(0.0);

    match mode {
        ScrollAlignmentMode::FocusStep { is_down } => {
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

/// Computes the vertical scroll adjustment needed to satisfy `mode` inside the scrollable
/// viewport using [`DEFAULT_SCROLL_INSET`] (`12.0`px).
pub fn compute_placement_scroll_delta(
    placement: &WidgetPlacement,
    mode: ScrollAlignmentMode,
) -> Option<f32> {
    compute_placement_scroll_delta_with_inset(placement, mode, DEFAULT_SCROLL_INSET)
}

/// Computes the vertical scroll adjustment after inline media expansion or collapse using a
/// caller-specified vertical `inset`.
pub fn compute_expanded_media_scroll_delta_with_inset(
    placement: &ExpandedMediaPlacement,
    is_expanded: bool,
    is_selected_post: bool,
    inset: f32,
) -> Option<f32> {
    let eff_inset = inset.max(0.0);
    let media_top = placement.media_screen_bounds.min.y;
    let media_bottom = placement.media_screen_bounds.max.y;
    let media_height = placement.media_screen_bounds.height();
    let win_top = placement.viewport_screen_bounds.min.y + eff_inset;
    let win_bottom = placement.viewport_screen_bounds.max.y - eff_inset;
    let win_height = (win_bottom - win_top).max(0.0);

    if !is_expanded {
        let top = placement
            .post_screen_bounds
            .map_or(media_top, |post_bounds| post_bounds.min.y.min(media_top));
        let d = if top < win_top { top - win_top } else { 0.0 };
        return (d.abs() > 1.0).then_some(d);
    }

    let d = if media_height >= win_height || media_top < win_top {
        media_top - win_top
    } else if is_selected_post
        && let Some(post_bounds) = placement.post_screen_bounds
        && post_bounds.max.y > win_bottom
        && {
            let post_delta = post_bounds.max.y - win_bottom;
            (media_top - post_delta) >= win_top - 0.5
                && (media_bottom - post_delta) <= win_bottom + 0.5
        }
    {
        post_bounds.max.y - win_bottom
    } else if media_bottom > win_bottom {
        media_bottom - win_bottom
    } else {
        0.0
    };
    (d.abs() > 1.0).then_some(d)
}

/// Computes the vertical scroll adjustment after inline media expansion or collapse using
/// [`DEFAULT_SCROLL_INSET`] (`12.0`px).
pub fn compute_expanded_media_scroll_delta(
    placement: &ExpandedMediaPlacement,
    is_expanded: bool,
    is_selected_post: bool,
) -> Option<f32> {
    compute_expanded_media_scroll_delta_with_inset(
        placement,
        is_expanded,
        is_selected_post,
        DEFAULT_SCROLL_INSET,
    )
}

/// Returns `true` when `rect` overlaps `viewport_rect` vertically by at least half of
/// `min(rect.height(), viewport_rect.height() * 0.5)`.
pub fn is_rect_substantially_visible_in_viewport(rect: Rect, viewport_rect: Rect) -> bool {
    let vp_top = viewport_rect.min.y;
    let vp_bottom = viewport_rect.max.y;
    let vp_h = (vp_bottom - vp_top).max(1.0);
    let h = rect.height().max(1.0);
    let ov = (rect.max.y.min(vp_bottom) - rect.min.y.max(vp_top)).max(0.0);
    ov >= h.min(vp_h * 0.5) * 0.5
}

/// Resolves the clamped focused index across rendered `(index, rect)` pairs, preserving
/// `current_focused_idx` whenever its rect remains substantially visible in `viewport_rect` and
/// otherwise picking the substantially visible item closest to the viewport's vertical center.
pub fn resolve_clamped_focus_by_rects(
    current_focused_idx: Option<usize>,
    viewport_rect: Rect,
    items: &[(usize, Rect)],
) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    if let Some(cur) = current_focused_idx
        && let Some(&(_, cur_rect)) = items.iter().find(|&&(idx, _)| idx == cur)
        && is_rect_substantially_visible_in_viewport(cur_rect, viewport_rect)
    {
        return Some(cur);
    }

    let vp_center_y = 0.5 * (viewport_rect.min.y + viewport_rect.max.y);
    let mut best: Option<(usize, f32)> = None;
    for &(idx, rect) in items {
        if is_rect_substantially_visible_in_viewport(rect, viewport_rect) {
            let dy = (rect.center().y - vp_center_y).abs();
            if best.is_none_or(|(_, prev_dy)| dy < prev_dy) {
                best = Some((idx, dy));
            }
        }
    }
    best.map(|(idx, _)| idx)
}

/// Translates a non-virtual [`ScrollOp`] into either an immediate `ScrollArea::vertical_scroll_offset`
/// (`override_y`) or an animated `ui.scroll_with_delta` (`smooth_delta_y`), returning
/// `Some((item_key, sub_path))` when `op` is [`ScrollOp::AlignItem`].
pub fn apply_non_virtual_scroll_op(
    op: &ScrollOp,
    current_scroll_y: f32,
    smooth_keyboard_scrolling: bool,
    override_y: &mut Option<f32>,
    smooth_delta_y: &mut Option<f32>,
) -> Option<(u64, Option<Vec<u64>>)> {
    match op {
        ScrollOp::SnapTop => {
            if smooth_keyboard_scrolling {
                *smooth_delta_y = Some(-current_scroll_y);
            } else {
                *override_y = Some(0.0);
            }
            None
        }
        ScrollOp::SnapBottom => {
            if smooth_keyboard_scrolling {
                *smooth_delta_y = Some(1_000_000.0);
            } else {
                *override_y = Some(1_000_000.0);
            }
            None
        }
        ScrollOp::ScrollToY(y) => {
            let ty = y.max(0.0);
            if smooth_keyboard_scrolling {
                *smooth_delta_y = Some(ty - current_scroll_y);
            } else {
                *override_y = Some(ty);
            }
            None
        }
        ScrollOp::ScrollBy(dy) => {
            if smooth_keyboard_scrolling {
                *smooth_delta_y = Some(smooth_delta_y.unwrap_or(0.0) + *dy);
            } else {
                *override_y = Some((current_scroll_y + *dy).max(0.0));
            }
            None
        }
        ScrollOp::AlignItem {
            item_key, sub_path, ..
        } => Some((*item_key, sub_path.clone())),
    }
}
