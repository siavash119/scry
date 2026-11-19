//! Domain-neutral viewport scroll-clamping geometry shared across `bough-egui` stream surfaces.

use bough_runtime::ScrollAlignMode;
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
