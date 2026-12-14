//! Domain-neutral viewport scroll-clamping geometry shared across `scry-egui` stream surfaces.

use egui::{Context, Id, Rect};
pub use scry_core::{DEFAULT_SCROLL_INSET, ScrollAlignmentMode};
use scry_core::{
    VerticalSpan, compute_expanded_media_vertical_scroll_delta, compute_vertical_scroll_delta,
    is_span_substantially_visible, resolve_clamped_focus_by_spans,
};
use scry_runtime::{ScrollAlignMode, ScrollOp, ScrollSlot};

#[inline]
fn rect_to_span(r: Rect) -> VerticalSpan {
    VerticalSpan::new(r.min.y, r.max.y)
}

/// Temporarily disables floating overlay scrollbars (`spacing.scroll.floating = false`) for the
/// duration of `add_contents` and unconditionally restores the previous setting on return, so
/// vertical scrollbars reserve dedicated gutter space instead of covering right-aligned controls.
pub fn with_solid_vertical_scrollbar<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let prev = ui.style().spacing.scroll.floating;
    ui.style_mut().spacing.scroll.floating = false;
    let out = add_contents(ui);
    ui.style_mut().spacing.scroll.floating = prev;
    out
}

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
    compute_vertical_scroll_delta(
        rect_to_span(placement.card_screen_bounds),
        rect_to_span(placement.viewport_screen_bounds),
        mode,
        inset,
        focus_alignment,
    )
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
    compute_expanded_media_vertical_scroll_delta(
        rect_to_span(placement.media_screen_bounds),
        placement.post_screen_bounds.map(rect_to_span),
        rect_to_span(placement.viewport_screen_bounds),
        is_expanded,
        is_selected_post,
        inset,
    )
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

/// Computes an optional forced vertical scroll offset for uniform-row modal lists
/// (`QuickSwitcher`, `OpenTabsSearch`) so keyboard selection changes automatically keep
/// `selected_idx` within `[0, list_max_height]`.
///
/// Returns `(scroll_y_mem_id, forced_scroll_y)` so the caller can persist
/// `scroll_out.state.clamped_offset().y` back under `scroll_y_mem_id`.
#[allow(clippy::too_many_arguments)]
pub fn compute_modal_list_scroll_offset(
    ctx: &egui::Context,
    last_sel_key: &'static str,
    scroll_y_key: &'static str,
    selected_idx: usize,
    selection_rev: u64,
    item_count: usize,
    row_height: f32,
    list_max_height: f32,
) -> (egui::Id, Option<f32>) {
    let last_sel_id = egui::Id::unique(last_sel_key);
    let last_sel: Option<(usize, u64)> = ctx.data_mut(|d| d.get_temp(last_sel_id));
    let cur_sel = (selected_idx, selection_rev);
    let selection_changed = last_sel != Some(cur_sel);
    if selection_changed {
        ctx.data_mut(|d| d.insert_temp(last_sel_id, cur_sel));
    }

    let scroll_y_mem_id = egui::Id::unique(scroll_y_key);
    let prev_scroll_y: f32 = ctx
        .data_mut(|d| d.get_temp::<f32>(scroll_y_mem_id))
        .unwrap_or(0.0);
    let mut forced_scroll_y: Option<f32> = None;
    if selection_changed && item_count > 0 {
        let idx = selected_idx.min(item_count - 1);
        let row_top = (idx as f32) * row_height;
        let row_bottom = row_top + row_height;
        if row_top < prev_scroll_y {
            forced_scroll_y = Some(row_top);
        } else if row_bottom > prev_scroll_y + list_max_height {
            forced_scroll_y = Some((row_bottom - list_max_height).max(0.0));
        }
    }
    (scroll_y_mem_id, forced_scroll_y)
}

/// Returns `true` when `rect` overlaps `viewport_rect` vertically by at least half of
/// `min(rect.height(), viewport_rect.height() * 0.5)`.
pub fn is_rect_substantially_visible_in_viewport(rect: Rect, viewport_rect: Rect) -> bool {
    is_span_substantially_visible(rect_to_span(rect), rect_to_span(viewport_rect))
}

/// Resolves the clamped focused index across rendered `(index, rect)` pairs, preserving
/// `current_focused_idx` whenever its rect remains substantially visible in `viewport_rect` and
/// otherwise picking the substantially visible item closest to the viewport's vertical center.
pub fn resolve_clamped_focus_by_rects(
    current_focused_idx: Option<usize>,
    viewport_rect: Rect,
    items: &[(usize, Rect)],
) -> Option<usize> {
    let spans: Vec<(usize, VerticalSpan)> = items
        .iter()
        .map(|&(idx, r)| (idx, rect_to_span(r)))
        .collect();
    resolve_clamped_focus_by_spans(current_focused_idx, rect_to_span(viewport_rect), &spans)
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

/// Stateful scroll-surface coordinator for non-virtual and 2D [`scry_core::UniformGridLayout`]
/// `egui::ScrollArea` views (`Catalog`, `Gallery`, `Board` index, `Notes`, and `RSS` articles).
///
/// Encapsulates `max_scroll_y` caching, [`crate::virtual_stream::MiddleClickAutoScroll`],
/// [`NonVirtualScrollPlan`] op draining, [`scry_core::FocusScrollAlignment`], deferred settle
/// repaints, and scroll-offset clamping behind a single surface.
#[derive(Debug, Default)]
pub struct EguiScrollSurface {
    pub scroll_y: f32,
    pub autoscroll: crate::virtual_stream::MiddleClickAutoScroll,
    pub pending_ops: Vec<ScrollOp>,
}

/// Completed frame metrics returned by [`EguiScrollSurface::show`] and
/// [`EguiScrollSurface::show_viewport`].
pub struct EguiScrollSurfaceOutput<R> {
    pub inner: R,
    pub scroll_y: f32,
    pub prev_scroll_y: f32,
    pub viewport_rect: Rect,
    pub content_height: f32,
    pub max_scroll_y: f32,
    pub has_programmatic_target: bool,
    pub deferred_scroll_issued: bool,
    pub autoscroll_active: bool,
}

impl EguiScrollSurface {
    pub fn push_op(&mut self, op: ScrollOp) {
        self.autoscroll.cancel();
        self.pending_ops.push(op);
    }

    pub fn clear_pending_ops(&mut self) {
        self.pending_ops.clear();
    }

    pub fn cancel_autoscroll(&mut self) {
        self.autoscroll.cancel();
    }

    /// Renders a scrollable viewport-aware surface (such as a 2D `VirtualGrid`), handling
    /// pre-pass autoscroll, `NonVirtualScrollPlan` op draining, `ScrollArea` clamping, settle
    /// repaints, and post-pass autoscroll overlay automatically.
    pub fn show_viewport<R>(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: impl egui::AsIdSalt,
        smooth_keyboard_scrolling: bool,
        focus_alignment: scry_core::FocusScrollAlignment,
        palette: &crate::theme::AppPalette,
        add_contents: impl FnOnce(&mut egui::Ui, Rect, &mut NonVirtualScrollPlan) -> R,
    ) -> EguiScrollSurfaceOutput<R> {
        let scroll_id = ui.make_persistent_id(&id_salt);
        let known_max_y = load_known_max_scroll_y(ui.ctx(), scroll_id);
        let prev_scroll_y = self.scroll_y;
        crate::universal_card::reset_card_interaction_flags(ui.ctx());
        let auto_override_y = self.autoscroll.pre_scroll_step(ui.ctx(), self.scroll_y);

        let mut plan = NonVirtualScrollPlan::new(self.scroll_y, known_max_y, auto_override_y);
        plan.focus_scroll_alignment = focus_alignment;
        for op in self.pending_ops.drain(..) {
            plan.apply_op(&op, smooth_keyboard_scrolling);
        }

        let mut sa = egui::ScrollArea::vertical()
            .id_salt(id_salt)
            .animated(smooth_keyboard_scrolling)
            .auto_shrink([false, false]);
        if let Some(y) = plan.override_y {
            sa = sa.vertical_scroll_offset(y);
        }

        let mut deferred_scroll_issued = false;
        let sa_out = sa.show_viewport(ui, |ui, rel_viewport| {
            plan.begin_content(ui);
            let inner = add_contents(ui, rel_viewport, &mut plan);
            deferred_scroll_issued = plan.end_content(ui, smooth_keyboard_scrolling);
            inner
        });

        if deferred_scroll_issued {
            ui.ctx().request_repaint();
        }

        let viewport_rect = sa_out.inner_rect;
        let content_height = sa_out.content_size.y.max(viewport_rect.height());
        let max_scroll_y =
            store_known_max_scroll_y(ui.ctx(), sa_out.id, sa_out.content_size.y, viewport_rect.height());
        let scroll_y = sa_out.state.clamped_offset().y.max(0.0);
        self.scroll_y = scroll_y;
        self.autoscroll.set_max_scroll_y(max_scroll_y);
        self.autoscroll.post_scroll_area(ui, viewport_rect, palette);

        EguiScrollSurfaceOutput {
            inner: sa_out.inner,
            scroll_y,
            prev_scroll_y,
            viewport_rect,
            content_height,
            max_scroll_y,
            has_programmatic_target: plan.has_programmatic_target,
            deferred_scroll_issued,
            autoscroll_active: auto_override_y.is_some(),
        }
    }

    /// Convenience wrapper over [`Self::show_viewport`] for non-virtual scrollable surfaces that
    /// do not need the relative viewport rect.
    pub fn show<R>(
        &mut self,
        ui: &mut egui::Ui,
        id_salt: impl egui::AsIdSalt,
        smooth_keyboard_scrolling: bool,
        focus_alignment: scry_core::FocusScrollAlignment,
        palette: &crate::theme::AppPalette,
        add_contents: impl FnOnce(&mut egui::Ui, &mut NonVirtualScrollPlan) -> R,
    ) -> EguiScrollSurfaceOutput<R> {
        self.show_viewport(
            ui,
            id_salt,
            smooth_keyboard_scrolling,
            focus_alignment,
            palette,
            |ui, _rel_vp, plan| add_contents(ui, plan),
        )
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
