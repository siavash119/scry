//! Domain-neutral viewport scroll-clamping geometry shared across `scry-egui` stream surfaces.

use scry_runtime::{ScrollAlignMode, ScrollOp, ScrollSlot};
use egui::{Context, Id, Rect};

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
    compute_placement_scroll_delta_with_options(
        placement,
        mode,
        inset,
        scry_core::FocusScrollAlignment::NearestEdge,
    )
}

/// Computes the signed vertical scroll delta (`+` = scroll down, `-` = scroll up) required to
/// satisfy `mode` with `inset` and `focus_alignment`, returning `None` when already aligned.
pub fn compute_placement_scroll_delta_with_options(
    placement: &WidgetPlacement,
    mode: ScrollAlignmentMode,
    inset: f32,
    focus_alignment: scry_core::FocusScrollAlignment,
) -> Option<f32> {
    let eff_inset = inset.max(0.0);
    let card_top = placement.card_screen_bounds.min.y;
    let card_bottom = placement.card_screen_bounds.max.y;
    let card_height = placement.card_screen_bounds.height();
    let win_top = placement.viewport_screen_bounds.min.y + eff_inset;
    let win_bottom = placement.viewport_screen_bounds.max.y - eff_inset;
    let win_height = (win_bottom - win_top).max(0.0);

    match mode {
        ScrollAlignmentMode::FocusStep { is_down } => match focus_alignment {
            scry_core::FocusScrollAlignment::AlwaysTop => {
                let d = card_top - win_top;
                (d.abs() > 1.0).then_some(d)
            }
            scry_core::FocusScrollAlignment::TopWhenScrolling => {
                if card_height > win_height || card_top < win_top || card_bottom > win_bottom {
                    let d = card_top - win_top;
                    (d.abs() > 1.0).then_some(d)
                } else {
                    None
                }
            }
            scry_core::FocusScrollAlignment::NearestEdge => {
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

/// Loads the last measured `max_scroll_y = (content_height - viewport_height).max(0.0)` for a
/// non-virtual [`egui::ScrollArea`] identified by `scroll_id`.
pub fn load_known_max_scroll_y(ctx: &Context, scroll_id: Id) -> Option<f32> {
    ctx.data(|d| d.get_temp::<f32>(scroll_id.with("scry_max_scroll_y")))
}

/// Records the exact `max_scroll_y = (content_height - viewport_height).max(0.0)` from a completed
/// [`egui::ScrollArea`] pass and returns it.
pub fn store_known_max_scroll_y(
    ctx: &Context,
    scroll_id: Id,
    content_height: f32,
    viewport_height: f32,
) -> f32 {
    let max_y = (content_height - viewport_height).max(0.0);
    ctx.data_mut(|d| d.insert_temp(scroll_id.with("scry_max_scroll_y"), max_y));
    max_y
}

/// Immediate-mode scroll planner for non-virtual [`egui::ScrollArea`] surfaces (`Catalog`,
/// `Gallery`, `Board` index, and `Notes`).
///
/// `egui::ScrollArea::begin` positions `content_max_rect` at `inner_rect.min - state.offset`
/// *before* clamping `state.offset` to `0.0..=max_offset`. Passing an unbounded sentinel (such as
/// `1_000_000.0`) to `vertical_scroll_offset` or `scroll_with_delta` therefore places all content
/// ~1,000,000px above `clip_rect` for a frame (flashing an empty background) before `ScrollArea::end`
/// clamps it on the next frame. [`NonVirtualScrollPlan`] clamps pre-pass offsets against
/// `known_max_scroll_y` and resolves `SnapBottom`, `AlignItem`, and smooth deltas at [`Self::end_content`]
/// against the current frame's exact laid-out `content_height` so `state.offset.y` never overshoots
/// `[0.0..=max_scroll_y]`.
#[derive(Debug, Clone)]
pub struct NonVirtualScrollPlan {
    current_scroll_y: f32,
    known_max_scroll_y: Option<f32>,
    pub override_y: Option<f32>,
    pub smooth_delta_y: Option<f32>,
    pub snap_bottom: bool,
    pub has_programmatic_target: bool,
    pub focus_scroll_alignment: scry_core::FocusScrollAlignment,
    align_item: Option<(u64, Option<Vec<u64>>, ScrollSlot, ScrollAlignMode)>,
    viewport_rect: Option<Rect>,
    pending_align_dy: Option<f32>,
}

impl NonVirtualScrollPlan {
    pub fn new(
        current_scroll_y: f32,
        known_max_scroll_y: Option<f32>,
        initial_override_y: Option<f32>,
    ) -> Self {
        let clamped_init = initial_override_y.map(|y| {
            let non_neg = y.max(0.0);
            known_max_scroll_y.map_or(non_neg, |max_y| non_neg.min(max_y))
        });
        Self {
            current_scroll_y: current_scroll_y.max(0.0),
            known_max_scroll_y,
            override_y: clamped_init,
            smooth_delta_y: None,
            snap_bottom: false,
            has_programmatic_target: false,
            focus_scroll_alignment: scry_core::FocusScrollAlignment::NearestEdge,
            align_item: None,
            viewport_rect: None,
            pending_align_dy: None,
        }
    }

    pub fn effective_base_scroll_y(&self) -> f32 {
        self.override_y.unwrap_or(self.current_scroll_y)
    }

    pub fn apply_op(&mut self, op: &ScrollOp, smooth_keyboard_scrolling: bool) {
        self.has_programmatic_target = true;
        match op {
            ScrollOp::SnapTop => {
                self.snap_bottom = false;
                self.align_item = None;
                self.pending_align_dy = None;
                if smooth_keyboard_scrolling {
                    self.override_y = None;
                    if self.current_scroll_y > 0.5 {
                        self.smooth_delta_y = Some(-self.current_scroll_y);
                    } else {
                        self.smooth_delta_y = None;
                    }
                } else {
                    self.smooth_delta_y = None;
                    if self.current_scroll_y > 0.5 {
                        self.override_y = Some(0.0);
                    } else {
                        self.override_y = None;
                    }
                }
            }
            ScrollOp::SnapBottom => {
                self.snap_bottom = true;
                self.align_item = None;
                self.pending_align_dy = None;
                self.smooth_delta_y = None;
                if !smooth_keyboard_scrolling {
                    if let Some(max_y) = self.known_max_scroll_y {
                        if (max_y - self.current_scroll_y).abs() > 0.5 {
                            self.override_y = Some(max_y);
                        } else {
                            self.override_y = None;
                        }
                    } else {
                        self.override_y = None;
                    }
                } else {
                    self.override_y = None;
                }
            }
            ScrollOp::ScrollToY(y) => {
                self.snap_bottom = false;
                self.align_item = None;
                self.pending_align_dy = None;
                let raw_ty = y.max(0.0);
                let ty = self
                    .known_max_scroll_y
                    .map_or(raw_ty, |max_y| raw_ty.min(max_y));
                if smooth_keyboard_scrolling {
                    self.override_y = None;
                    let dy = ty - self.current_scroll_y;
                    self.smooth_delta_y = (dy.abs() > 0.5).then_some(dy);
                } else {
                    self.smooth_delta_y = None;
                    self.override_y = Some(ty);
                }
            }
            ScrollOp::ScrollBy(dy) => {
                self.snap_bottom = false;
                self.align_item = None;
                self.pending_align_dy = None;
                if smooth_keyboard_scrolling {
                    let next_dy = self.smooth_delta_y.unwrap_or(0.0) + *dy;
                    self.smooth_delta_y = (next_dy.abs() > 0.5).then_some(next_dy);
                } else {
                    let base = self.effective_base_scroll_y();
                    let raw_ty = (base + *dy).max(0.0);
                    let ty = self
                        .known_max_scroll_y
                        .map_or(raw_ty, |max_y| raw_ty.min(max_y));
                    self.override_y = Some(ty);
                }
            }
            ScrollOp::AlignItem {
                item_key,
                sub_path,
                slot,
                mode,
            } => {
                self.snap_bottom = false;
                self.smooth_delta_y = None;
                self.align_item = Some((*item_key, sub_path.clone(), *slot, *mode));
            }
        }
    }

    /// Captures the `ScrollArea` viewport clip rect at the start of `ScrollArea::show`.
    pub fn begin_content(&mut self, ui: &egui::Ui) {
        self.viewport_rect = Some(ui.clip_rect());
    }

    /// Returns `Some(&sub_path)` when `item_key` is the target of a pending [`ScrollOp::AlignItem`].
    pub fn target_sub_path(&self, item_key: u64) -> Option<&Option<Vec<u64>>> {
        self.align_item
            .as_ref()
            .and_then(|(k, sub, _, _)| (*k == item_key).then_some(sub))
    }

    /// Records the laid-out screen-space bounds of the target item so [`Self::end_content`] can
    /// clamp and apply the exact scroll delta.
    pub fn record_aligned_rect(&mut self, rect: Rect) {
        self.record_aligned_slots(rect, rect, None);
    }

    /// Records laid-out `(card_rect, body_rect, media_rect)` slots for the target item, using
    /// [`compute_expanded_media_scroll_delta`] when aligning expanded/collapsed inline media.
    pub fn record_aligned_slots(
        &mut self,
        card_rect: Rect,
        body_rect: Rect,
        media_rect: Option<Rect>,
    ) {
        if let (Some((_, _, slot, mode)), Some(vp_rect)) = (&self.align_item, self.viewport_rect) {
            self.pending_align_dy = match *mode {
                ScrollAlignMode::ExpandedMedia {
                    is_expanded,
                    is_selected,
                } => compute_expanded_media_scroll_delta(
                    &ExpandedMediaPlacement {
                        media_screen_bounds: media_rect.unwrap_or(card_rect),
                        post_screen_bounds: Some(card_rect),
                        viewport_screen_bounds: vp_rect,
                        content_height: None,
                    },
                    is_expanded,
                    is_selected,
                ),
                other => {
                    let target_bounds = match slot {
                        ScrollSlot::Card => card_rect,
                        ScrollSlot::Body => body_rect,
                        ScrollSlot::Media | ScrollSlot::MediaAttachment(_) => {
                            media_rect.unwrap_or(card_rect)
                        }
                    };
                    compute_placement_scroll_delta_with_options(
                        &WidgetPlacement {
                            card_screen_bounds: target_bounds,
                            viewport_screen_bounds: vp_rect,
                        },
                        other.into(),
                        DEFAULT_SCROLL_INSET,
                        self.focus_scroll_alignment,
                    )
                }
            };
        }
    }

    /// Returns the targeted 0-based media attachment index when aligning inline media (`0` otherwise).
    pub fn target_media_attachment_index(&self) -> usize {
        self.align_item
            .as_ref()
            .map_or(0, |(_, _, slot, _)| slot.media_attachment_index())
    }

    /// Applies any pending `SnapBottom`, `AlignItem`, or smooth scroll delta clamped strictly to
    /// `0.0..=this_frame_max_scroll_y`. Returns `true` if a non-zero scroll adjustment was issued.
    pub fn end_content(&self, ui: &mut egui::Ui, smooth_keyboard_scrolling: bool) -> bool {
        let Some(vp_rect) = self.viewport_rect else {
            return false;
        };
        let content_h = ui.min_size().y.max(0.0);
        let max_scroll_y = (content_h - vp_rect.height()).max(0.0);
        let base_y = self.effective_base_scroll_y().clamp(0.0, max_scroll_y);

        let desired_y = if self.snap_bottom {
            Some(max_scroll_y)
        } else if let Some(dy) = self.pending_align_dy {
            Some((base_y + dy).clamp(0.0, max_scroll_y))
        } else {
            self.smooth_delta_y
                .map(|dy| (base_y + dy).clamp(0.0, max_scroll_y))
        };

        let Some(target_y) = desired_y else {
            return false;
        };
        let clamped_dy = target_y - base_y;
        if clamped_dy.abs() <= 0.5 {
            if smooth_keyboard_scrolling && self.has_programmatic_target {
                let cancel_eps = if target_y <= 0.5 { 1e-4 } else { -1e-4 };
                ui.scroll_with_delta_animation(
                    egui::vec2(0.0, cancel_eps),
                    egui::style::ScrollAnimation::none(),
                );
            }
            return false;
        }
        let has_physical_wheel = ui.input(|i| {
            i.events.iter().any(|ev| {
                matches!(
                    ev,
                    egui::Event::MouseWheel { delta, .. } if (delta.x.abs() + delta.y.abs()) > 0.0
                )
            })
        });
        if !has_physical_wheel {
            ui.ctx().input_mut(|i| i.smooth_scroll_delta.y = 0.0);
        }
        let anim = if smooth_keyboard_scrolling {
            egui::style::ScrollAnimation::default()
        } else {
            egui::style::ScrollAnimation::none()
        };
        ui.scroll_with_delta_animation(egui::vec2(0.0, -clamped_dy), anim);
        true
    }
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
                if current_scroll_y > 0.5 {
                    *smooth_delta_y = Some(-current_scroll_y);
                }
            } else if current_scroll_y > 0.5 {
                *override_y = Some(0.0);
            }
            None
        }
        ScrollOp::SnapBottom => {
            // Never emit an unbounded sentinel into `override_y` or `smooth_delta_y`; callers
            // should prefer `NonVirtualScrollPlan` so `SnapBottom` clamps to `max_scroll_y`.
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

/// Renders a 2D uniform-column grid inside an `egui::ScrollArea::show_viewport` closure using
/// [`scry_core::UniformGridLayout`] binary-searched row windowing ($O(\log R + \text{visible rows})$)
/// and synthesizing exact screen-space rectangles for unmounted [`ScrollOp::AlignItem`] targets.
#[allow(clippy::too_many_arguments)]
pub fn show_virtual_uniform_grid_rows(
    ui: &mut egui::Ui,
    rel_viewport: Rect,
    v_padding: f32,
    fallback_vp_h: f32,
    avail_w: f32,
    layout: &scry_core::UniformGridLayout,
    unvirtualized_row_threshold: usize,
    scroll_plan: &mut NonVirtualScrollPlan,
    key_at_index: impl Fn(usize) -> u64,
    height_at_index: impl Fn(usize) -> f32,
    mut render_item: impl FnMut(&mut egui::Ui, usize) -> Rect,
) -> Vec<(usize, Rect)> {
    let row_count = layout.row_count();
    if row_count == 0 || layout.item_count == 0 {
        return Vec::new();
    }

    ui.spacing_mut().item_spacing = egui::vec2(layout.h_gap, layout.v_gap);
    let mut rendered: Vec<(usize, Rect)> = Vec::with_capacity(32);

    if row_count <= unvirtualized_row_threshold {
        for r in 0..row_count {
            let range = layout.row_item_range(r);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = layout.h_gap;
                for flat_idx in range {
                    let rect = render_item(ui, flat_idx);
                    rendered.push((flat_idx, rect));
                    if scroll_plan.target_sub_path(key_at_index(flat_idx)).is_some() {
                        scroll_plan.record_aligned_rect(rect);
                    }
                }
            });
        }
        return rendered;
    }

    let list_top = ui.cursor().min;
    let pad = v_padding.max(0.0);
    let vis_top = if rel_viewport.min.y.is_finite() {
        (rel_viewport.min.y - pad).max(0.0)
    } else {
        0.0
    };
    let vis_bottom = if rel_viewport.max.y.is_finite() {
        (rel_viewport.max.y - pad).max(vis_top + 1.0)
    } else {
        vis_top + fallback_vp_h.max(200.0)
    };
    let row_range =
        layout.visible_row_range(vis_top, vis_bottom, scry_core::DEFAULT_GRID_OVERSCAN_PX);

    let slice_top = egui::pos2(list_top.x, list_top.y + layout.row_y[row_range.start]);
    let mut slice_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(Rect::from_min_size(
                slice_top,
                egui::vec2(avail_w, layout.total_height + 10_000.0),
            ))
            .layout(*ui.layout()),
    );
    slice_ui.spacing_mut().item_spacing = egui::vec2(layout.h_gap, layout.v_gap);

    for row_idx in row_range.clone() {
        let range = layout.row_item_range(row_idx);
        slice_ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = layout.h_gap;
            for flat_idx in range {
                let rect = render_item(ui, flat_idx);
                rendered.push((flat_idx, rect));
                if scroll_plan.target_sub_path(key_at_index(flat_idx)).is_some() {
                    scroll_plan.record_aligned_rect(rect);
                }
            }
        });
    }

    if scroll_plan.align_item.is_some() {
        for flat_idx in 0..layout.item_count {
            let r = flat_idx / layout.cols.max(1);
            if !row_range.contains(&r)
                && scroll_plan.target_sub_path(key_at_index(flat_idx)).is_some()
            {
                let (rx, ry) = layout.item_rel_origin(flat_idx);
                let ch = height_at_index(flat_idx);
                let synth_rect = Rect::from_min_size(
                    egui::pos2(list_top.x + rx, list_top.y + ry),
                    egui::vec2(layout.card_outer_width, ch),
                );
                scroll_plan.record_aligned_rect(synth_rect);
                break;
            }
        }
    }

    ui.advance_cursor_after_rect(Rect::from_min_size(
        list_top,
        egui::vec2(avail_w, layout.total_height),
    ));
    rendered
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::FocusScrollAlignment;

    fn placement(card_y: f32, card_h: f32, vp_y: f32, vp_h: f32) -> WidgetPlacement {
        WidgetPlacement {
            card_screen_bounds: Rect::from_min_size(egui::pos2(0.0, card_y), egui::vec2(600.0, card_h)),
            viewport_screen_bounds: Rect::from_min_size(egui::pos2(0.0, vp_y), egui::vec2(800.0, vp_h)),
        }
    }

    #[test]
    fn focus_scroll_alignment_modes_cover_visible_offscreen_and_tall_cards() {
        // Viewport [100..500], inset 12 -> win_top = 112, win_bottom = 488, win_height = 376.
        let visible_short = placement(200.0, 80.0, 100.0, 400.0);
        let below_short = placement(460.0, 80.0, 100.0, 400.0);
        let tall = placement(80.0, 500.0, 100.0, 400.0);

        // 1. NearestEdge (default)
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &visible_short,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::NearestEdge,
            ),
            None
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &below_short,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::NearestEdge,
            ),
            Some(52.0) // 540 - 488
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &tall,
                ScrollAlignmentMode::FocusStep { is_down: false },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::NearestEdge,
            ),
            Some(92.0) // 580 - 488 (bottom edge)
        );

        // 2. TopWhenScrolling: no scroll if already visible; top-align if offscreen OR tall
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &visible_short,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::TopWhenScrolling,
            ),
            None
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &below_short,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::TopWhenScrolling,
            ),
            Some(348.0) // 460 - 112 (top edge)
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &tall,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::TopWhenScrolling,
            ),
            Some(-32.0) // 80 - 112 (top edge on downward j)
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &tall,
                ScrollAlignmentMode::FocusStep { is_down: false },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::TopWhenScrolling,
            ),
            Some(-32.0) // 80 - 112 (top edge, even on upward k)
        );

        // 3. AlwaysTop: always aligns card top to win_top, even if short & already visible
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &visible_short,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::AlwaysTop,
            ),
            Some(88.0) // 200 - 112
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &tall,
                ScrollAlignmentMode::FocusStep { is_down: true },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::AlwaysTop,
            ),
            Some(-32.0) // 80 - 112
        );
        assert_eq!(
            compute_placement_scroll_delta_with_options(
                &tall,
                ScrollAlignmentMode::FocusStep { is_down: false },
                DEFAULT_SCROLL_INSET,
                FocusScrollAlignment::AlwaysTop,
            ),
            Some(-32.0) // 80 - 112
        );
    }
}
