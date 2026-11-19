//! Immediate-mode `egui_virtual_list::VirtualList` stream controller, `ScrollIntent` / `ScrollOp`
//! executor, symmetrical viewport focus clamping, and reusable middle-click velocity auto-scroll.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;

use bough_core::{
    CardWidthMode, ScrollViewportMetrics, StreamScrollTarget, VirtualStream, clamp_stream_item_key,
};
use bough_runtime::{ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot};
use egui::{
    Color32, Id, LayerId, Margin, Order, PointerButton, Pos2, Rect, ScrollArea, Stroke, Ui, Vec2,
};
use egui_virtual_list::VirtualList;

use crate::scroll_ops::{
    DEFAULT_SCROLL_INSET, ExpandedMediaPlacement, ScrollAlignmentMode, WidgetPlacement,
    compute_expanded_media_scroll_delta, compute_placement_scroll_delta,
};
use crate::theme::AppPalette;
use crate::universal_card::{reset_card_interaction_flags, was_middle_press_consumed};

/// Computes a `u64` geometry cache key incorporating viewport width, optional viewport height,
/// font scale, [`CardWidthMode`], max card width, and caller-provided state hash.
pub fn compute_egui_stream_geometry_key(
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
    ((font_scale.clamp(0.5, 3.0) * 100.0).round() as u32).hash(&mut hasher);
    width_mode.hash(&mut hasher);
    (max_card_width.max(0.0).round() as u32).hash(&mut hasher);
    state_hash.hash(&mut hasher);
    hasher.finish()
}

/// Screen-space slot rectangles recorded for a mounted card (root or nested reply sub-path).
#[derive(Debug, Clone, Copy)]
pub struct CardSlotRects {
    pub card_rect: Rect,
    pub body_rect: Rect,
    pub media_rect: Option<Rect>,
}

fn any_key_pressed_flag_id() -> Id {
    Id::unique("bough_egui_any_key_pressed_this_frame")
}

/// Clears the per-frame flag tracking whether `BrowserShell::intercept_raw_input` observed a key press.
pub(crate) fn clear_any_key_pressed_this_frame(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(any_key_pressed_flag_id(), false));
}

/// Marks that a key press occurred on this frame even if a global/plugin shortcut consumed it.
pub(crate) fn mark_any_key_pressed_this_frame(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(any_key_pressed_flag_id(), true));
}

fn was_any_key_pressed_this_frame(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(any_key_pressed_flag_id()).unwrap_or(false))
}

/// Reusable middle-click velocity auto-scroll controller for `egui::ScrollArea::vertical()` streams.
///
/// Yields automatically to child background-open clicks (`was_middle_press_consumed`), paints a
/// themed 4-way origin indicator on `Order::Foreground`, advances `scroll_y` smoothly each frame,
/// and cancels on click, wheel scroll, or any key press.
#[derive(Debug, Clone, Default)]
pub struct MiddleClickAutoScroll {
    origin: Option<Pos2>,
    last_time: Option<f64>,
    cancelled_this_frame: bool,
}

impl MiddleClickAutoScroll {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.origin.is_some()
    }

    pub fn origin(&self) -> Option<Pos2> {
        self.origin
    }

    pub fn cancel(&mut self) -> bool {
        let was_active = self.origin.take().is_some();
        self.last_time = None;
        if was_active {
            self.cancelled_this_frame = true;
        }
        was_active
    }

    /// Evaluates cancellation and computes the next `scroll_y` velocity step BEFORE `ScrollArea::show`.
    pub fn pre_scroll_step(&mut self, ctx: &egui::Context, current_scroll_y: f32) -> Option<f32> {
        self.cancelled_this_frame = false;
        let orig = self.origin?;

        let any_key = was_any_key_pressed_this_frame(ctx)
            || ctx.input(|i| {
                i.events
                    .iter()
                    .any(|ev| matches!(ev, egui::Event::Key { pressed: true, .. }))
            });
        let should_cancel = any_key
            || ctx.input(|i| {
                i.pointer.button_pressed(PointerButton::Primary)
                    || i.pointer.button_pressed(PointerButton::Middle)
                    || i.pointer.button_pressed(PointerButton::Secondary)
                    || i.smooth_scroll_delta.y.abs() > 0.1
            });
        if should_cancel {
            self.cancel();
            return None;
        }

        let (pointer_opt, now, fallback_dt) = ctx.input(|i| {
            (
                i.pointer.latest_pos().or_else(|| i.pointer.interact_pos()),
                i.time,
                i.stable_dt.clamp(0.001, 0.25),
            )
        });
        let dt = if let Some(prev) = self.last_time
            && now > prev + 0.0005
        {
            ((now - prev) as f32).clamp(0.001, 0.25)
        } else {
            fallback_dt
        };
        self.last_time = Some(now);

        let pos = pointer_opt?;
        let dy = pos.y - orig.y;
        let deadzone = 12.0;
        if dy.abs() <= deadzone {
            return None;
        }
        let eff = dy.abs() - deadzone;
        let speed_px_per_sec = (eff.powf(1.55) * 0.85).min(65_000.0);
        let next_y = (current_scroll_y + dy.signum() * speed_px_per_sec * dt).max(0.0);
        Some(next_y)
    }

    /// Evaluates middle-click anchor activation AFTER `ScrollArea::show` (yielding to child
    /// background-open clicks) and paints the 4-way origin indicator when active.
    pub fn post_scroll_area(&mut self, ui: &mut Ui, viewport_rect: Rect, palette: &AppPalette) {
        let ctx = ui.ctx();
        if self.origin.is_none() && !self.cancelled_this_frame && !was_middle_press_consumed(ctx) {
            let pressed_pos = ctx.input(|i| {
                if i.pointer.button_pressed(PointerButton::Middle) {
                    i.pointer.interact_pos().or_else(|| i.pointer.latest_pos())
                } else {
                    None
                }
            });
            if let Some(pos) = pressed_pos
                && viewport_rect.contains(pos)
            {
                self.origin = Some(pos);
                self.last_time = Some(ctx.input(|i| i.time));
            }
        }

        if let Some(orig) = self.origin {
            paint_autoscroll_origin_indicator(ctx, orig, palette);
            ctx.request_repaint();
        }
    }

    /// Hosts a vertical [`ScrollArea`] with [`MiddleClickAutoScroll`] velocity stepping, child
    /// middle-click yielding, `current_scroll_y` tracking, and 4-way origin indicator painting.
    pub fn show_scroll_area<R>(
        &mut self,
        ui: &mut Ui,
        mut scroll_area: ScrollArea,
        has_explicit_scroll_override: bool,
        current_scroll_y: &mut f32,
        palette: &AppPalette,
        add_contents: impl FnOnce(&mut Ui) -> R,
    ) -> egui::scroll_area::ScrollAreaOutput<R> {
        reset_card_interaction_flags(ui.ctx());
        if has_explicit_scroll_override {
            self.cancel();
        } else if let Some(next_y) = self.pre_scroll_step(ui.ctx(), *current_scroll_y) {
            scroll_area = scroll_area.vertical_scroll_offset(next_y);
        }
        let out = scroll_area.show(ui, add_contents);
        *current_scroll_y = out.state.clamped_offset().y.max(0.0);
        self.post_scroll_area(ui, out.inner_rect, palette);
        out
    }
}

fn paint_autoscroll_origin_indicator(ctx: &egui::Context, origin: Pos2, p: &AppPalette) {
    let painter = ctx.layer_painter(LayerId::new(
        Order::Foreground,
        Id::unique("bough_egui_autoscroll_indicator"),
    ));
    let [r, g, b, _] = p.bg_surface.to_srgba_unmultiplied();
    let fill = Color32::from_rgba_unmultiplied(r, g, b, 232);
    painter.circle(origin, 13.0, fill, Stroke::new(1.5, p.accent));
    painter.circle_filled(origin, 2.5, p.accent);

    // 4-way directional triangles (Up, Down, Left, Right)
    let tri_color = p.text_primary;
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(origin.x, origin.y - 9.5),
            Pos2::new(origin.x - 3.0, origin.y - 5.5),
            Pos2::new(origin.x + 3.0, origin.y - 5.5),
        ],
        tri_color,
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(origin.x, origin.y + 9.5),
            Pos2::new(origin.x - 3.0, origin.y + 5.5),
            Pos2::new(origin.x + 3.0, origin.y + 5.5),
        ],
        tri_color,
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(origin.x - 9.5, origin.y),
            Pos2::new(origin.x - 5.5, origin.y - 3.0),
            Pos2::new(origin.x - 5.5, origin.y + 3.0),
        ],
        tri_color,
        Stroke::NONE,
    ));
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(origin.x + 9.5, origin.y),
            Pos2::new(origin.x + 5.5, origin.y - 3.0),
            Pos2::new(origin.x + 5.5, origin.y + 3.0),
        ],
        tri_color,
        Stroke::NONE,
    ));
}

#[derive(Debug, Clone)]
struct PendingAlignOp {
    item_key: u64,
    sub_path: Option<Vec<u64>>,
    slot: ScrollSlot,
    mode: ScrollAlignMode,
    remaining_passes: u8,
}

/// Per-tab virtualized stream state pairing [`bough_core::VirtualStream`] with
/// [`egui_virtual_list::VirtualList`], measured card heights/rects, immediate-mode [`ScrollOp`]
/// execution, and [`MiddleClickAutoScroll`].
pub struct EguiVirtualStreamState<SubKey = ()> {
    pub stream: VirtualStream<SubKey>,
    pub virtual_list: VirtualList,
    pub autoscroll: MiddleClickAutoScroll,
    pub measured_heights: HashMap<u64, f32>,
    pub slot_rects: HashMap<(u64, Option<Vec<u64>>), CardSlotRects>,
    pub last_mounted_range: Range<usize>,
    pub geometry_key: u64,
    pending_ops: Vec<ScrollOp>,
    pending_align: Option<PendingAlignOp>,
    pending_snap_bottom_passes: u8,
}

impl<SubKey> Default for EguiVirtualStreamState<SubKey> {
    fn default() -> Self {
        Self::new()
    }
}

impl<SubKey> EguiVirtualStreamState<SubKey> {
    pub fn new() -> Self {
        let mut vlist = VirtualList::new();
        vlist.hide_on_resize(None);
        vlist.over_scan(300.0);
        Self {
            stream: VirtualStream::new(),
            virtual_list: vlist,
            autoscroll: MiddleClickAutoScroll::new(),
            measured_heights: HashMap::new(),
            slot_rects: HashMap::new(),
            last_mounted_range: 0..0,
            geometry_key: 0,
            pending_ops: Vec::new(),
            pending_align: None,
            pending_snap_bottom_passes: 0,
        }
    }

    pub fn focused_idx(&self) -> usize {
        self.stream.focused_idx
    }

    pub fn reset_virtual_list(&mut self) {
        self.virtual_list.reset();
        self.measured_heights.clear();
        self.slot_rects.clear();
    }

    pub fn ensure_geometry_key(&mut self, expected_key: u64) {
        if self.geometry_key != expected_key {
            self.geometry_key = expected_key;
            self.reset_virtual_list();
        }
    }

    pub fn queue_scroll_op(&mut self, op: ScrollOp) {
        self.autoscroll.cancel();
        self.pending_ops.push(op);
    }

    pub fn queue_scroll_intent(&mut self, intent: &ScrollIntent) {
        self.queue_scroll_op(intent.op.clone());
    }

    /// Converts a [`StreamScrollTarget`] into an immediate-mode [`ScrollOp`] and queues it.
    pub fn queue_stream_scroll_target(
        &mut self,
        target: StreamScrollTarget<SubKey>,
        resolve_key: impl Fn(usize, Option<&SubKey>) -> (u64, Option<Vec<u64>>),
    ) {
        match target {
            StreamScrollTarget::SnapStart => self.queue_scroll_op(ScrollOp::SnapTop),
            StreamScrollTarget::SnapEnd => self.queue_scroll_op(ScrollOp::SnapBottom),
            StreamScrollTarget::FocusStep {
                index,
                sub_key,
                is_down,
            } => {
                let (item_key, sub_path) = resolve_key(index, sub_key.as_ref());
                self.queue_scroll_op(ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::FocusStep { is_down },
                });
            }
            StreamScrollTarget::AlignEdge {
                index,
                sub_key,
                align_top,
            } => {
                let (item_key, sub_path) = resolve_key(index, sub_key.as_ref());
                self.queue_scroll_op(ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::AlignEdge { align_top },
                });
            }
            StreamScrollTarget::AlignBody {
                index,
                sub_key,
                align_top,
            } => {
                let (item_key, sub_path) = resolve_key(index, sub_key.as_ref());
                self.queue_scroll_op(ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::Body,
                    mode: ScrollAlignMode::AlignEdge { align_top },
                });
            }
        }
    }

    /// Records laid-out screen-space card/body/media rectangles for `(item_key, sub_path)`.
    pub fn record_slot_rects(
        &mut self,
        item_key: u64,
        sub_path: Option<Vec<u64>>,
        rects: CardSlotRects,
    ) {
        let safe_key = clamp_stream_item_key(item_key);
        if sub_path.is_none() && rects.card_rect.height() > 0.0 {
            self.measured_heights
                .insert(safe_key, rects.card_rect.height());
        }
        self.slot_rects.insert((safe_key, sub_path), rects);
    }

    fn resolve_align_delta_from_rects(
        &self,
        align: &PendingAlignOp,
        viewport_rect: Rect,
    ) -> Option<f32> {
        let safe_key = clamp_stream_item_key(align.item_key);
        let slots = self
            .slot_rects
            .get(&(safe_key, align.sub_path.clone()))
            .or_else(|| self.slot_rects.get(&(safe_key, None)))?;

        match align.mode {
            ScrollAlignMode::ExpandedMedia {
                is_expanded,
                is_selected,
            } => {
                let media_bounds = slots.media_rect.unwrap_or(slots.card_rect);
                compute_expanded_media_scroll_delta(
                    &ExpandedMediaPlacement {
                        media_screen_bounds: media_bounds,
                        post_screen_bounds: Some(slots.card_rect),
                        viewport_screen_bounds: viewport_rect,
                        content_height: Some(self.stream.content_height),
                    },
                    is_expanded,
                    is_selected,
                )
            }
            other => {
                let target_bounds = match align.slot {
                    ScrollSlot::Card => slots.card_rect,
                    ScrollSlot::Body => slots.body_rect,
                    ScrollSlot::Media => slots.media_rect.unwrap_or(slots.card_rect),
                };
                compute_placement_scroll_delta(
                    &WidgetPlacement {
                        card_screen_bounds: target_bounds,
                        viewport_screen_bounds: viewport_rect,
                    },
                    ScrollAlignmentMode::from(other),
                )
            }
        }
    }

    fn estimate_unmounted_scroll_y(
        target_index: usize,
        est_heights: &[f32],
        card_spacing: f32,
        vertical_padding: f32,
        viewport_height: f32,
        mode: ScrollAlignMode,
    ) -> f32 {
        let spacing = card_spacing.max(0.0);
        let pad = vertical_padding.max(0.0);
        let mut top = pad;
        for &h in est_heights.iter().take(target_index) {
            top += h.max(24.0) + spacing;
        }
        let item_h = est_heights.get(target_index).copied().unwrap_or(80.0).max(24.0);
        let vp_h = viewport_height.max(200.0);

        match mode {
            ScrollAlignMode::FocusStep { is_down: true } if item_h <= vp_h - 2.0 * DEFAULT_SCROLL_INSET => {
                (top + item_h - (vp_h - DEFAULT_SCROLL_INSET)).max(0.0)
            }
            ScrollAlignMode::AlignEdge { align_top: false } => {
                (top + item_h - (vp_h - DEFAULT_SCROLL_INSET)).max(0.0)
            }
            _ => (top - DEFAULT_SCROLL_INSET).max(0.0),
        }
    }

    /// Renders a virtualized vertical card stream inside [`ScrollArea::vertical()`] using
    /// [`VirtualList`], executing queued [`ScrollOp`]s, symmetrical viewport focus clamping,
    /// and [`MiddleClickAutoScroll`].
    #[allow(clippy::too_many_arguments)]
    pub fn show_virtual_cards(
        &mut self,
        ui: &mut Ui,
        scroll_id: impl Hash + std::fmt::Debug,
        item_count: usize,
        est_heights: &[f32],
        key_at_index: impl Fn(usize) -> u64,
        horizontal_padding: f32,
        vertical_padding: f32,
        card_spacing: f32,
        palette: &AppPalette,
        mut render_row: impl FnMut(&mut Ui, usize) -> (u64, CardSlotRects),
    ) -> Rect {
        reset_card_interaction_flags(ui.ctx());

        let pre_vp_rect = ui.available_rect_before_wrap();
        let vp_h = pre_vp_rect.height().max(200.0);
        let est_total: f32 = (est_heights.iter().map(|h| h.max(24.0)).sum::<f32>()
            + card_spacing.max(0.0) * (item_count.saturating_sub(1) as f32)
            + vertical_padding.max(0.0) * 2.0)
            .max(vp_h);
        let est_max_scroll = (est_total - vp_h).max(0.0);
        let mut override_scroll_y: Option<f32> = None;

        if let Some(auto_y) = self
            .autoscroll
            .pre_scroll_step(ui.ctx(), self.stream.scroll_y)
        {
            let max_auto = (self.stream.content_height.max(est_total) - vp_h).max(0.0);
            override_scroll_y = Some(auto_y.clamp(0.0, max_auto));
        }

        let ops: Vec<ScrollOp> = std::mem::take(&mut self.pending_ops);
        for op in ops {
            match op {
                ScrollOp::SnapTop => {
                    self.pending_align = None;
                    self.pending_snap_bottom_passes = 0;
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    self.virtual_list.reset();
                    override_scroll_y = Some(0.0);
                }
                ScrollOp::SnapBottom => {
                    self.pending_align = None;
                    self.pending_snap_bottom_passes = 2;
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    self.virtual_list.reset();
                    override_scroll_y = Some(est_max_scroll);
                }
                ScrollOp::ScrollBy(dy) => {
                    let base = override_scroll_y.unwrap_or(self.stream.scroll_y);
                    let max_s = (self.stream.content_height.max(est_total) - vp_h).max(0.0);
                    override_scroll_y = Some((base + dy).clamp(0.0, max_s));
                }
                ScrollOp::ScrollToY(y) => {
                    let max_s = (self.stream.content_height.max(est_total) - vp_h).max(0.0);
                    override_scroll_y = Some(y.clamp(0.0, max_s));
                }
                ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot,
                    mode,
                } => {
                    self.pending_snap_bottom_passes = 0;
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    let align = PendingAlignOp {
                        item_key,
                        sub_path,
                        slot,
                        mode,
                        remaining_passes: 2,
                    };
                    let safe_key = clamp_stream_item_key(align.item_key);
                    if self
                        .slot_rects
                        .contains_key(&(safe_key, align.sub_path.clone()))
                        || self.slot_rects.contains_key(&(safe_key, None))
                    {
                        if let Some(d) = self.resolve_align_delta_from_rects(&align, pre_vp_rect) {
                            let base = override_scroll_y.unwrap_or(self.stream.scroll_y);
                            override_scroll_y = Some((base + d).max(0.0));
                        }
                        self.pending_align = Some(PendingAlignOp {
                            remaining_passes: 1,
                            ..align
                        });
                    } else {
                        let target_idx = (0..item_count)
                            .find(|&i| clamp_stream_item_key(key_at_index(i)) == safe_key);
                        if let Some(idx) = target_idx {
                            self.virtual_list.reset();
                            override_scroll_y = Some(Self::estimate_unmounted_scroll_y(
                                idx,
                                est_heights,
                                card_spacing,
                                vertical_padding,
                                vp_h,
                                align.mode,
                            ));
                        }
                        self.pending_align = Some(align);
                    }
                }
            }
        }

        if override_scroll_y.is_none() {
            if self.pending_snap_bottom_passes > 0 {
                self.pending_snap_bottom_passes -= 1;
                self.stream.suppress_next_scroll_focus_clamp = true;
                let max_s = (self.stream.content_height.max(est_total) - vp_h).max(0.0);
                override_scroll_y = Some(max_s);
            } else if let Some(mut align) = self.pending_align.take() {
                if let Some(d) = self.resolve_align_delta_from_rects(&align, pre_vp_rect) {
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    override_scroll_y = Some((self.stream.scroll_y + d).max(0.0));
                }
                align.remaining_passes = align.remaining_passes.saturating_sub(1);
                if align.remaining_passes > 0 {
                    self.pending_align = Some(align);
                }
            }
        }

        self.slot_rects.clear();

        let mut sa = ScrollArea::vertical()
            .id_salt(scroll_id)
            .auto_shrink([false, false]);
        if let Some(y) = override_scroll_y {
            sa = sa.vertical_scroll_offset(y);
        }

        let h_margin = horizontal_padding.round().clamp(0.0, 127.0) as i8;
        let v_margin = vertical_padding.round().clamp(0.0, 127.0) as i8;
        let mut mounted_slots: Vec<(u64, CardSlotRects)> = Vec::new();
        let vlist = &mut self.virtual_list;
        let mut mounted_range = 0..0;

        let sa_out = sa.show(ui, |ui| {
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(h_margin, v_margin))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = card_spacing;
                    if item_count == 0 {
                        return;
                    }
                    let vresp = vlist.ui_custom_layout(ui, item_count, |row_ui, start_index| {
                        let avail_w = row_ui.available_width();
                        row_ui.set_min_width(avail_w);
                        let (ikey, slots) = render_row(row_ui, start_index);
                        mounted_slots.push((ikey, slots));
                        1
                    });
                    mounted_range = vresp.item_range;
                });
        });

        self.last_mounted_range = mounted_range;
        for (ikey, slots) in mounted_slots {
            self.record_slot_rects(ikey, None, slots);
        }

        let actual_vp_rect = sa_out.inner_rect;
        let actual_scroll_y = sa_out.state.clamped_offset().y.max(0.0);
        let actual_content_h = sa_out.content_size.y.max(actual_vp_rect.height());

        let metrics = ScrollViewportMetrics {
            scroll_y: actual_scroll_y,
            viewport_y: actual_vp_rect.min.y,
            viewport_width: actual_vp_rect.width(),
            viewport_height: actual_vp_rect.height(),
            content_height: actual_content_h,
        };
        let _ = self
            .stream
            .on_scrolled(metrics, est_heights, card_spacing, vertical_padding);

        if self.pending_align.is_some() || self.pending_snap_bottom_passes > 0 {
            ui.ctx().request_repaint();
        }

        self.autoscroll.post_scroll_area(ui, actual_vp_rect, palette);
        let _ = Vec2::ZERO;
        actual_vp_rect
    }
}
