//! Immediate-mode `egui_virtual_list::VirtualList` stream controller, `ScrollIntent` / `ScrollOp`
//! executor, symmetrical viewport focus clamping, and reusable middle-click velocity auto-scroll.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::ops::Range;

use scry_core::{
    CardWidthMode, ScrollViewportMetrics, StreamScrollTarget, VirtualStream, clamp_stream_item_key,
};
use scry_runtime::{ScrollAlignMode, ScrollIntent, ScrollOp, ScrollSlot};
use egui::{
    Color32, Id, LayerId, Margin, Order, PointerButton, Pos2, Rect, ScrollArea, Stroke, Ui, Vec2,
};
use egui_virtual_list::VirtualList;

use crate::scroll_ops::{
    DEFAULT_SCROLL_INSET, ExpandedMediaPlacement, ScrollAlignmentMode, WidgetPlacement,
    compute_expanded_media_scroll_delta, compute_placement_scroll_delta_with_options,
    is_rect_substantially_visible_in_viewport,
};
use crate::theme::AppPalette;
use crate::universal_card::{
    find_hscroll_media_at_pos, mark_card_pointer_consumed, mark_middle_press_consumed,
    reset_card_interaction_flags, set_active_hscroll_step, was_middle_press_consumed,
};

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
    ((font_scale.clamp(0.5, 3.0) * 1000.0).round() as u32).hash(&mut hasher);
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
    Id::unique("scry_egui_any_key_pressed_this_frame")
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

fn has_physical_wheel_event(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        i.events.iter().any(|ev| {
            matches!(
                ev,
                egui::Event::MouseWheel { delta, .. } if (delta.x.abs() + delta.y.abs()) > 0.0
            )
        })
    })
}

const AUTOSCROLL_DRAG_THRESHOLD: f32 = 6.0;
const AUTOSCROLL_HOLD_DURATION_SECS: f64 = 0.22;
const AUTOSCROLL_DEADZONE: f32 = 12.0;

/// Reusable middle-click velocity auto-scroll controller for `egui::ScrollArea::vertical()` streams.
///
/// Supports both middle-click toggle (quick click and release within `220ms` without dragging latches
/// auto-scroll until clicked again) and spring-loaded hold (holding middle mouse `>= 220ms` or
/// dragging while held exits auto-scroll as soon as middle mouse is released). Yields automatically
/// to child background-open clicks (`was_middle_press_consumed`), paints a themed 4-way origin
/// indicator on `Order::Foreground`, advances `scroll_y` smoothly each frame, and cancels on click,
/// wheel scroll, window unfocus, or any key press.
#[derive(Debug, Clone, Default)]
pub struct MiddleClickAutoScroll {
    origin: Option<Pos2>,
    target_hscroll_id: Option<u64>,
    last_time: Option<f64>,
    press_start_time: Option<f64>,
    holding_initial_press: bool,
    dragged_while_held: bool,
    suppress_release_click: bool,
    cancelled_this_frame: bool,
    max_scroll_y: Option<f32>,
}

impl MiddleClickAutoScroll {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_max_scroll_y(&mut self, max_scroll_y: f32) {
        self.max_scroll_y = Some(max_scroll_y.max(0.0));
    }

    pub fn is_active(&self) -> bool {
        self.origin.is_some()
    }

    pub fn origin(&self) -> Option<Pos2> {
        self.origin
    }

    pub fn target_hscroll_id(&self) -> Option<u64> {
        self.target_hscroll_id
    }

    pub fn cancel(&mut self) -> bool {
        let was_active = self.origin.take().is_some();
        self.target_hscroll_id = None;
        self.last_time = None;
        self.press_start_time = None;
        self.holding_initial_press = false;
        self.dragged_while_held = false;
        if was_active {
            self.cancelled_this_frame = true;
        }
        was_active
    }

    /// Evaluates cancellation and computes the next `scroll_y` velocity step BEFORE `ScrollArea::show`.
    pub fn pre_scroll_step(&mut self, ctx: &egui::Context, current_scroll_y: f32) -> Option<f32> {
        self.cancelled_this_frame = false;
        if self.suppress_release_click {
            mark_card_pointer_consumed(ctx);
            mark_middle_press_consumed(ctx);
            if ctx.input(|i| !i.pointer.any_down()) {
                self.suppress_release_click = false;
            }
        }
        let orig = self.origin?;

        if self.holding_initial_press {
            let mut released_after_hold = false;
            let mut released_clean_click = false;
            ctx.input(|i| {
                let held_past_threshold = self
                    .press_start_time
                    .is_some_and(|t0| i.time - t0 >= AUTOSCROLL_HOLD_DURATION_SECS);
                if held_past_threshold {
                    self.dragged_while_held = true;
                }
                for ev in &i.events {
                    match ev {
                        egui::Event::PointerMoved(p) if self.holding_initial_press => {
                            if (*p - orig).length() > AUTOSCROLL_DRAG_THRESHOLD {
                                self.dragged_while_held = true;
                            }
                        }
                        egui::Event::PointerButton {
                            pos,
                            button: PointerButton::Middle,
                            pressed: false,
                            ..
                        } if self.holding_initial_press => {
                            if (*pos - orig).length() > AUTOSCROLL_DRAG_THRESHOLD {
                                self.dragged_while_held = true;
                            }
                            self.holding_initial_press = false;
                            if self.dragged_while_held {
                                released_after_hold = true;
                            } else {
                                released_clean_click = true;
                            }
                        }
                        _ => {}
                    }
                }
                if self.holding_initial_press {
                    if let Some(p) = i.pointer.latest_pos().or_else(|| i.pointer.interact_pos())
                        && (p - orig).length() > AUTOSCROLL_DRAG_THRESHOLD
                    {
                        self.dragged_while_held = true;
                    }
                    if !i.pointer.button_down(PointerButton::Middle) {
                        self.holding_initial_press = false;
                        if self.dragged_while_held {
                            released_after_hold = true;
                        } else {
                            released_clean_click = true;
                        }
                    }
                }
            });

            if released_after_hold {
                mark_card_pointer_consumed(ctx);
                mark_middle_press_consumed(ctx);
                self.cancel();
                return None;
            }
            if released_clean_click {
                mark_card_pointer_consumed(ctx);
                mark_middle_press_consumed(ctx);
            }
        }

        let (any_key, unfocused) = ctx.input(|i| {
            let key_ev = i
                .events
                .iter()
                .any(|ev| matches!(ev, egui::Event::Key { pressed: true, .. }));
            let unfoc = i
                .events
                .iter()
                .any(|ev| matches!(ev, egui::Event::WindowFocused(false)));
            (key_ev, unfoc)
        });
        let any_key = was_any_key_pressed_this_frame(ctx) || any_key;
        let pointer_pressed = ctx.input(|i| {
            i.pointer.button_pressed(PointerButton::Primary)
                || i.pointer.button_pressed(PointerButton::Middle)
                || i.pointer.button_pressed(PointerButton::Secondary)
        });
        if any_key || unfocused || has_physical_wheel_event(ctx) || pointer_pressed {
            if pointer_pressed {
                mark_card_pointer_consumed(ctx);
                mark_middle_press_consumed(ctx);
                self.suppress_release_click = ctx.input(|i| i.pointer.any_down());
            }
            self.cancel();
            return None;
        }

        mark_middle_press_consumed(ctx);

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
        if let Some(hid) = self.target_hscroll_id {
            let dx = pos.x - orig.x;
            if dx.abs() > AUTOSCROLL_DEADZONE {
                let eff_x = dx.abs() - AUTOSCROLL_DEADZONE;
                let speed_x = (eff_x.powf(1.55) * 0.85).min(65_000.0);
                set_active_hscroll_step(ctx, hid, dx.signum() * speed_x * dt);
            }
        }
        let dy = pos.y - orig.y;
        if dy.abs() <= AUTOSCROLL_DEADZONE {
            return None;
        }
        let eff = dy.abs() - AUTOSCROLL_DEADZONE;
        let speed_px_per_sec = (eff.powf(1.55) * 0.85).min(65_000.0);
        let raw_next = (current_scroll_y + dy.signum() * speed_px_per_sec * dt).max(0.0);
        let next_y = self
            .max_scroll_y
            .map_or(raw_next, |max_y| raw_next.min(max_y));
        Some(next_y)
    }

    /// Evaluates middle-click anchor activation AFTER `ScrollArea::show` (yielding to child
    /// background-open clicks) and paints the 4-way origin indicator when active.
    pub fn post_scroll_area(&mut self, ui: &mut Ui, viewport_rect: Rect, palette: &AppPalette) {
        let ctx = ui.ctx();
        if self.origin.is_none() && !self.cancelled_this_frame && !was_middle_press_consumed(ctx) {
            let activation = ctx.input(|i| {
                if !i.pointer.button_pressed(PointerButton::Middle) {
                    return None;
                }
                let mut origin_opt: Option<Pos2> = None;
                let mut holding = false;
                let mut dragged = false;
                for ev in &i.events {
                    match ev {
                        egui::Event::PointerButton {
                            pos,
                            button: PointerButton::Middle,
                            pressed: true,
                            ..
                        } => {
                            origin_opt = Some(*pos);
                            holding = true;
                            dragged = false;
                        }
                        egui::Event::PointerMoved(p) if holding => {
                            if let Some(orig) = origin_opt
                                && (*p - orig).length() > AUTOSCROLL_DRAG_THRESHOLD
                            {
                                dragged = true;
                            }
                        }
                        egui::Event::PointerButton {
                            pos,
                            button: PointerButton::Middle,
                            pressed: false,
                            ..
                        } if holding => {
                            if let Some(orig) = origin_opt
                                && (*pos - orig).length() > AUTOSCROLL_DRAG_THRESHOLD
                            {
                                dragged = true;
                            }
                            holding = false;
                        }
                        _ => {}
                    }
                }
                let pos = origin_opt
                    .or_else(|| i.pointer.interact_pos())
                    .or_else(|| i.pointer.latest_pos())?;
                if !holding && dragged {
                    None
                } else {
                    Some((pos, holding, dragged, i.time))
                }
            });
            if let Some((pos, holding, dragged, now)) = activation
                && viewport_rect.contains(pos)
            {
                self.origin = Some(pos);
                self.target_hscroll_id = find_hscroll_media_at_pos(ctx, pos);
                self.holding_initial_press = holding;
                self.press_start_time = holding.then_some(now);
                self.dragged_while_held = dragged;
                self.last_time = Some(now);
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
        self.set_max_scroll_y((out.content_size.y - out.inner_rect.height()).max(0.0));
        self.post_scroll_area(ui, out.inner_rect, palette);
        out
    }
}

fn paint_autoscroll_origin_indicator(ctx: &egui::Context, origin: Pos2, p: &AppPalette) {
    let painter = ctx.layer_painter(LayerId::new(
        Order::Foreground,
        Id::unique("scry_egui_autoscroll_indicator"),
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

#[derive(Debug, Clone, Copy)]
struct SmoothScrollTarget {
    start_y: f32,
    target_y: f32,
    start_time: f64,
    end_time: f64,
    suppress_focus_clamp: bool,
}

/// Per-tab virtualized stream state pairing [`scry_core::VirtualStream`] with
/// [`egui_virtual_list::VirtualList`], measured card heights/rects, immediate-mode [`ScrollOp`]
/// execution, and [`MiddleClickAutoScroll`].
pub struct EguiVirtualStreamState<SubKey = ()> {
    pub stream: VirtualStream<SubKey>,
    pub virtual_list: VirtualList,
    pub autoscroll: MiddleClickAutoScroll,
    pub measured_heights: HashMap<u64, f32>,
    pub estimated_heights: HashMap<u64, f32>,
    pub slot_rects: HashMap<(u64, Option<Vec<u64>>), CardSlotRects>,
    pub media_attachment_rects: HashMap<(u64, Option<Vec<u64>>, usize), Rect>,
    pub last_mounted_range: Range<usize>,
    pub last_rendered_range: Range<usize>,
    pub geometry_key: u64,
    pub width_geometry_key: u64,
    pub smooth_keyboard_scrolling: bool,
    pub focus_scroll_alignment: scry_core::FocusScrollAlignment,
    pending_ops: Vec<ScrollOp>,
    pending_align: Option<PendingAlignOp>,
    pending_snap_bottom_passes: u8,
    smooth_target: Option<SmoothScrollTarget>,
    suppress_next_core_clamp: bool,
    catching_up_rows: bool,
    pending_above_height_comp: f32,
    last_clamp_shift_y: f32,
    above_row_shifts: HashMap<u64, f32>,
    last_total_list_h: f32,
    cached_item_keys: Vec<u64>,
    cached_row_y: Vec<f32>,
    cached_row_h: Vec<f32>,
    cached_est_heights: Vec<f32>,
    cached_spacing: f32,
    cached_measured_len: usize,
    est_config_key: u64,
    resolved_est_state_key: u64,
    resolved_est_heights: Vec<f32>,
    anchor_item_key: Option<u64>,
    explicit_focused_item_key: Option<u64>,
    prefix_dirty: bool,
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
        vlist.scroll_position_sync_on_resize(false);
        vlist.over_scan(300.0);
        Self {
            stream: VirtualStream::new(),
            virtual_list: vlist,
            autoscroll: MiddleClickAutoScroll::new(),
            measured_heights: HashMap::new(),
            estimated_heights: HashMap::new(),
            slot_rects: HashMap::new(),
            media_attachment_rects: HashMap::new(),
            last_mounted_range: 0..0,
            last_rendered_range: 0..0,
            geometry_key: 0,
            width_geometry_key: 0,
            smooth_keyboard_scrolling: false,
            focus_scroll_alignment: scry_core::FocusScrollAlignment::NearestEdge,
            pending_ops: Vec::new(),
            pending_align: None,
            pending_snap_bottom_passes: 0,
            smooth_target: None,
            suppress_next_core_clamp: false,
            catching_up_rows: false,
            pending_above_height_comp: 0.0,
            last_clamp_shift_y: 0.0,
            above_row_shifts: HashMap::new(),
            last_total_list_h: f32::NAN,
            cached_item_keys: Vec::new(),
            cached_row_y: Vec::new(),
            cached_row_h: Vec::new(),
            cached_est_heights: Vec::new(),
            cached_spacing: f32::NAN,
            cached_measured_len: 0,
            est_config_key: 0,
            resolved_est_state_key: 0,
            resolved_est_heights: Vec::new(),
            anchor_item_key: None,
            explicit_focused_item_key: None,
            prefix_dirty: true,
        }
    }

    pub fn set_smooth_keyboard_scrolling(&mut self, enabled: bool) {
        self.smooth_keyboard_scrolling = enabled;
        if !enabled {
            self.smooth_target = None;
        }
    }

    pub fn set_focus_scroll_alignment(&mut self, alignment: scry_core::FocusScrollAlignment) {
        self.focus_scroll_alignment = alignment;
    }

    pub fn set_scroll_prefs(&mut self, prefs: scry_core::ScrollPrefs) {
        self.set_smooth_keyboard_scrolling(prefs.smooth_keyboard);
        self.focus_scroll_alignment = prefs.focus_alignment;
    }

    /// Returns `true` while an animated focus/edge alignment scroll is actively interpolating
    /// across frames (`smooth_keyboard_scrolling == true`), allowing callers to defer core focus
    /// clamping until the target offset settles.
    pub fn is_animating_focus_jump(&self) -> bool {
        self.smooth_target
            .is_some_and(|t| t.suppress_focus_clamp)
    }

    /// Returns `true` while any multi-pass programmatic scroll stabilization (`SnapBottom`,
    /// `AlignItem`, or smooth focus animation) is in progress so callers can defer core
    /// viewport focus clamping until the stream finishes settling.
    pub fn is_stabilizing_scroll(&self) -> bool {
        self.is_animating_focus_jump()
            || self.pending_snap_bottom_passes > 0
            || self.pending_align.is_some()
    }

    /// Marks that the next `Scrolled` viewport sync should preserve the domain's `focused_idx`
    /// rather than clamping focus to estimated or reorganizing row bounds.
    pub fn suppress_core_focus_clamp(&mut self) {
        self.suppress_next_core_clamp = true;
        self.stream.suppress_next_scroll_focus_clamp = true;
    }

    /// Drains all queued [`ScrollOp`]s for non-virtualized subviews (e.g. RSS article reader).
    pub fn drain_pending_scroll_ops(&mut self) -> Vec<ScrollOp> {
        std::mem::take(&mut self.pending_ops)
    }

    /// Returns `true` when `VirtualList` hit its per-pass 1,000-row cap while walking down from
    /// row 0 after a reset and has not yet reached the visible viewport.
    pub fn is_catching_up_rows(&self) -> bool {
        self.catching_up_rows
    }

    /// Consumes the sticky programmatic-scroll flag indicating that the most recent scroll
    /// change came from a `SnapTop`/`SnapBottom`/`AlignItem` stabilization rather than user wheel
    /// or auto-scroll input.
    pub fn take_core_clamp_suppression(&mut self) -> bool {
        std::mem::take(&mut self.suppress_next_core_clamp)
    }

    /// Resolves viewport-clamped focus (`0..item_count`) directly from the **actual laid-out
    /// screen-space `CardSlotRects`** recorded on this frame inside `viewport_rect`.
    ///
    /// Preserves `current_focused_idx` whenever its real on-screen `card_rect` (or active
    /// `current_sub_path` rect) remains substantially visible in `viewport_rect`, eliminating
    /// coarse headless height-estimation drift on non-uniform threads and expanded images.
    pub fn resolve_clamped_focus_from_slots(
        &self,
        current_focused_idx: Option<usize>,
        current_sub_path: Option<&[u64]>,
        viewport_rect: Rect,
        item_count: usize,
        key_at_index: impl Fn(usize) -> u64,
    ) -> Option<usize> {
        if item_count == 0 {
            return None;
        }
        let vp_top = viewport_rect.min.y;
        let vp_bottom = viewport_rect.max.y;
        let vp_center = 0.5 * (vp_top + vp_bottom);

        if let Some(cur_vis_i) = current_focused_idx.filter(|&i| i < item_count) {
            let safe_key = clamp_stream_item_key(key_at_index(cur_vis_i));
            if let Some(sub) = current_sub_path
                && let Some(sub_slots) = self.slot_rects.get(&(safe_key, Some(sub.to_vec())))
                && is_rect_substantially_visible_in_viewport(sub_slots.card_rect, viewport_rect)
            {
                return Some(cur_vis_i);
            }
            if let Some(root_slots) = self.slot_rects.get(&(safe_key, None))
                && is_rect_substantially_visible_in_viewport(root_slots.card_rect, viewport_rect)
            {
                return Some(cur_vis_i);
            }
        }

        let start = self.last_mounted_range.start.min(item_count);
        let end = self.last_mounted_range.end.min(item_count);
        let mut best_substantial: Option<(usize, f32)> = None;
        let mut best_overlap: Option<(usize, f32)> = None;

        for vis_i in start..end {
            let safe_key = clamp_stream_item_key(key_at_index(vis_i));
            let Some(slots) = self.slot_rects.get(&(safe_key, None)) else {
                continue;
            };
            let rect = slots.card_rect;
            let ov = (rect.max.y.min(vp_bottom) - rect.min.y.max(vp_top)).max(0.0);
            if ov <= 0.0 {
                continue;
            }
            if best_overlap.is_none_or(|(_, prev_ov)| ov > prev_ov) {
                best_overlap = Some((vis_i, ov));
            }
            if is_rect_substantially_visible_in_viewport(rect, viewport_rect) {
                let dist = (rect.center().y - vp_center).abs();
                if best_substantial.is_none_or(|(_, prev_d)| dist < prev_d) {
                    best_substantial = Some((vis_i, dist));
                }
            }
        }

        best_substantial
            .map(|(i, _)| i)
            .or_else(|| best_overlap.map(|(i, _)| i))
    }

    pub fn focused_idx(&self) -> usize {
        self.stream.focused_idx
    }

    /// Returns the effective focused index for the current pass, resolving `anchor_item_key` in
    /// `0..item_count` up-front so row closures highlight the anchored item immediately on the
    /// frame a mid-stream insertion arrives.
    pub fn peek_anchored_focused_idx(
        &self,
        item_count: usize,
        key_at_index: impl Fn(usize) -> u64,
    ) -> usize {
        if item_count == 0 {
            return 0;
        }
        if !self.cached_item_keys.is_empty()
            && let Some(ak) = self.explicit_focused_item_key.or(self.anchor_item_key)
            && let Some(old_idx) = self.cached_item_keys.iter().position(|&k| k == ak)
            && (self.stream.scroll_y > 1.0 || old_idx > 0)
            && let Some(new_idx) =
                (0..item_count).find(|&i| clamp_stream_item_key(key_at_index(i)) == ak)
        {
            return new_idx;
        }
        self.stream.focused_idx.min(item_count - 1)
    }

    pub fn invalidate_measured_height(&mut self, item_key: u64) {
        let safe_key = clamp_stream_item_key(item_key);
        let removed_measured = self.measured_heights.remove(&safe_key).is_some();
        let removed_estimated = self.estimated_heights.remove(&safe_key).is_some();
        if removed_measured || removed_estimated {
            self.resolved_est_state_key = 0;
            self.prefix_dirty = true;
        }
    }

    pub fn clear_measured_heights(&mut self) {
        if !self.measured_heights.is_empty() || !self.estimated_heights.is_empty() {
            self.measured_heights.clear();
            self.estimated_heights.clear();
            self.resolved_est_state_key = 0;
            self.prefix_dirty = true;
        }
    }

    pub fn reset_virtual_list(&mut self) {
        self.virtual_list.reset();
        self.measured_heights.clear();
        self.estimated_heights.clear();
        self.slot_rects.clear();
        self.media_attachment_rects.clear();
        self.above_row_shifts.clear();
        self.last_mounted_range = 0..0;
        self.last_rendered_range = 0..0;
        self.pending_above_height_comp = 0.0;
        self.last_clamp_shift_y = 0.0;
        self.last_total_list_h = 0.0;
        self.cached_item_keys.clear();
        self.resolved_est_state_key = 0;
        self.resolved_est_heights.clear();
        self.anchor_item_key = None;
        self.explicit_focused_item_key = None;
        self.prefix_dirty = true;
    }

    pub fn reset_list_preserving_heights(&mut self) {
        self.virtual_list.reset();
        self.slot_rects.clear();
        self.media_attachment_rects.clear();
        self.above_row_shifts.clear();
        self.last_mounted_range = 0..0;
        self.last_rendered_range = 0..0;
        self.pending_above_height_comp = 0.0;
        self.last_clamp_shift_y = 0.0;
        self.last_total_list_h = 0.0;
        self.cached_item_keys.clear();
        self.resolved_est_state_key = 0;
        self.suppress_core_focus_clamp();
        self.prefix_dirty = true;
    }

    /// Supplies the domain's authoritative focused item key for the upcoming render pass so
    /// mid-stream insertion scroll compensation anchors directly to that item even when a sparse
    /// or merged domain stream maintains its own `focused_idx` mapping.
    pub fn set_focused_item_key(&mut self, item_key: Option<u64>) {
        self.explicit_focused_item_key = item_key.map(clamp_stream_item_key);
    }

    /// Synchronizes per-item height estimates inside this stream state, invalidating cached
    /// estimates whenever `est_config_key` changes while reusing `measured_heights` and
    /// `estimated_heights` across frames and view-filter switches.
    pub fn sync_estimated_heights(
        &mut self,
        est_config_key: u64,
        items_state_key: u64,
        item_count: usize,
        key_at_index: impl Fn(usize) -> u64,
        mut estimate_height: impl FnMut(usize, u64) -> f32,
    ) {
        if self.est_config_key != est_config_key {
            self.estimated_heights.clear();
            self.est_config_key = est_config_key;
            self.resolved_est_state_key = 0;
            self.prefix_dirty = true;
        }
        if self.resolved_est_state_key != items_state_key
            || self.resolved_est_heights.len() != item_count
        {
            self.resolved_est_heights.clear();
            self.resolved_est_heights.reserve(item_count);
            for idx in 0..item_count {
                let sk = clamp_stream_item_key(key_at_index(idx));
                let h = if let Some(&mh) = self.measured_heights.get(&sk) {
                    mh
                } else if let Some(&eh) = self.estimated_heights.get(&sk) {
                    eh
                } else {
                    let eh = estimate_height(idx, sk).max(24.0);
                    self.estimated_heights.insert(sk, eh);
                    eh
                };
                self.resolved_est_heights.push(h);
            }
            self.resolved_est_state_key = items_state_key;
            self.prefix_dirty = true;
        } else {
            let prev_range = self.last_rendered_range.clone();
            let end = prev_range.end.min(self.resolved_est_heights.len());
            for vis_i in prev_range.start.min(end)..end {
                let sk = clamp_stream_item_key(key_at_index(vis_i));
                if let Some(&mh) = self.measured_heights.get(&sk)
                    && (self.resolved_est_heights[vis_i] - mh).abs() > 0.05
                {
                    self.resolved_est_heights[vis_i] = mh;
                    self.prefix_dirty = true;
                }
            }
        }
    }

    pub fn ensure_geometry_key(&mut self, expected_key: u64) {
        if self.geometry_key != expected_key {
            self.geometry_key = expected_key;
            self.width_geometry_key = expected_key;
            self.reset_virtual_list();
        }
    }

    /// Resets `VirtualList` row offsets when `filter_key` changes (`view_mode` / `search_filter`)
    /// while preserving per-item `measured_heights` unless `width_key` (`vp_w`, `font_scale`,
    /// `width_mode`, `max_card_width`) also changed.
    pub fn ensure_geometry_keys(&mut self, width_key: u64, filter_key: u64) {
        if self.width_geometry_key != width_key {
            self.width_geometry_key = width_key;
            self.geometry_key = filter_key;
            self.reset_virtual_list();
        } else if self.geometry_key != filter_key {
            self.geometry_key = filter_key;
            self.reset_list_preserving_heights();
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
            StreamScrollTarget::FocusBody {
                index,
                sub_key,
                is_down,
            } => {
                let (item_key, sub_path) = resolve_key(index, sub_key.as_ref());
                self.queue_scroll_op(ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot: ScrollSlot::Body,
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
        mut rects: CardSlotRects,
    ) {
        let safe_key = clamp_stream_item_key(item_key);
        let row_shift_y = if sub_path.is_some() {
            self.above_row_shifts.get(&safe_key).copied().unwrap_or(0.0)
        } else {
            0.0
        };
        let total_shift_y = self.last_clamp_shift_y + row_shift_y;
        if total_shift_y.abs() > 0.5 {
            let shift = Vec2::new(0.0, total_shift_y);
            rects.card_rect = rects.card_rect.translate(shift);
            rects.body_rect = rects.body_rect.translate(shift);
            rects.media_rect = rects.media_rect.map(|r| r.translate(shift));
        }
        if sub_path.is_none() && rects.card_rect.height() > 0.0 {
            let h = rects.card_rect.height();
            if self
                .measured_heights
                .get(&safe_key)
                .is_none_or(|&prev| (prev - h).abs() > 0.05)
            {
                self.measured_heights.insert(safe_key, h);
                self.prefix_dirty = true;
            }
        }
        self.slot_rects.insert((safe_key, sub_path), rects);
    }

    /// Records individual 0-based attachment/tile screen-space rectangles for a mounted card or
    /// nested reply so [`ScrollSlot::Media`] / [`ScrollSlot::MediaAttachment`] aligns the exact
    /// expanded attachment rather than the bounding box of the entire multi-attachment stack.
    pub fn record_media_attachment_rects(
        &mut self,
        item_key: u64,
        sub_path: Option<Vec<u64>>,
        rects: &[Rect],
    ) {
        if rects.is_empty() {
            return;
        }
        let safe_key = clamp_stream_item_key(item_key);
        let row_shift_y = self.above_row_shifts.get(&safe_key).copied().unwrap_or(0.0);
        let total_shift_y = self.last_clamp_shift_y + row_shift_y;
        let shift = if total_shift_y.abs() > 0.5 {
            Some(Vec2::new(0.0, total_shift_y))
        } else {
            None
        };
        for (att_idx, &rect) in rects.iter().enumerate() {
            let r = match shift {
                Some(s) => rect.translate(s),
                None => rect,
            };
            self.media_attachment_rects
                .insert((safe_key, sub_path.clone(), att_idx), r);
        }
    }

    fn resolve_media_slot_bounds(
        &self,
        safe_key: u64,
        sub_path: &Option<Vec<u64>>,
        slot: ScrollSlot,
        slots: &CardSlotRects,
    ) -> Rect {
        let att_idx = slot.media_attachment_index();
        self.media_attachment_rects
            .get(&(safe_key, sub_path.clone(), att_idx))
            .copied()
            .or_else(|| {
                sub_path.as_ref().and_then(|sp| {
                    // `UnifiedFeed` and `XCore` root multi-media encode `[tile_idx]` in `sub_path`
                    // while recording per-tile rects at `(safe_key, None, tile_idx)`.
                    let idx_from_sub = if att_idx > 0 {
                        att_idx
                    } else if sp.len() == 1 {
                        sp[0] as usize
                    } else {
                        att_idx
                    };
                    self.media_attachment_rects
                        .get(&(safe_key, None, idx_from_sub))
                        .copied()
                })
            })
            .or(slots.media_rect)
            .unwrap_or(slots.card_rect)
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
                let media_bounds = self.resolve_media_slot_bounds(
                    safe_key,
                    &align.sub_path,
                    align.slot,
                    slots,
                );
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
                    ScrollSlot::Media | ScrollSlot::MediaAttachment(_) => self
                        .resolve_media_slot_bounds(safe_key, &align.sub_path, align.slot, slots),
                };
                compute_placement_scroll_delta_with_options(
                    &WidgetPlacement {
                        card_screen_bounds: target_bounds,
                        viewport_screen_bounds: viewport_rect,
                    },
                    ScrollAlignmentMode::from(other),
                    DEFAULT_SCROLL_INSET,
                    self.focus_scroll_alignment,
                )
            }
        }
    }

    fn estimate_unmounted_scroll_y(
        &self,
        target_index: usize,
        est_list_h: f32,
        vertical_padding: f32,
        viewport_height: f32,
        mode: ScrollAlignMode,
    ) -> f32 {
        let pad = vertical_padding.max(0.0);
        let top = pad
            + self
                .cached_row_y
                .get(target_index)
                .copied()
                .unwrap_or(est_list_h);
        let item_h = self
            .cached_row_h
            .get(target_index)
            .copied()
            .unwrap_or(80.0)
            .max(24.0);
        let vp_h = viewport_height.max(200.0);

        match mode {
            ScrollAlignMode::FocusStep { .. }
                if !matches!(
                    self.focus_scroll_alignment,
                    scry_core::FocusScrollAlignment::NearestEdge
                ) =>
            {
                (top - DEFAULT_SCROLL_INSET).max(0.0)
            }
            ScrollAlignMode::FocusStep { is_down: true }
                if item_h <= vp_h - 2.0 * DEFAULT_SCROLL_INSET =>
            {
                (top + item_h - (vp_h - DEFAULT_SCROLL_INSET)).max(0.0)
            }
            ScrollAlignMode::FocusStep { is_down: false }
                if item_h > vp_h - 2.0 * DEFAULT_SCROLL_INSET =>
            {
                (top + item_h - (vp_h - DEFAULT_SCROLL_INSET)).max(0.0)
            }
            ScrollAlignMode::AlignEdge { align_top: false } => {
                (top + item_h - (vp_h - DEFAULT_SCROLL_INSET)).max(0.0)
            }
            _ => (top - DEFAULT_SCROLL_INSET).max(0.0),
        }
    }

    /// Renders a virtualized vertical card stream using internal incremental height caching
    /// (`measured_heights` + `estimated_heights`) and automatic mid-stream insertion scroll
    /// compensation.
    #[allow(clippy::too_many_arguments)]
    pub fn show_virtual_cards_estimated(
        &mut self,
        ui: &mut Ui,
        scroll_id: impl Hash + std::fmt::Debug,
        est_config_key: u64,
        items_state_key: u64,
        item_count: usize,
        key_at_index: impl Fn(usize) -> u64,
        estimate_height: impl FnMut(usize, u64) -> f32,
        horizontal_padding: f32,
        vertical_padding: f32,
        card_spacing: f32,
        palette: &AppPalette,
        render_row: impl FnMut(&mut Ui, usize) -> (u64, CardSlotRects),
    ) -> Rect {
        self.sync_estimated_heights(
            est_config_key,
            items_state_key,
            item_count,
            &key_at_index,
            estimate_height,
        );
        let est_heights = std::mem::take(&mut self.resolved_est_heights);
        let vp_rect = self.show_virtual_cards(
            ui,
            scroll_id,
            item_count,
            est_heights.as_slice(),
            &key_at_index,
            horizontal_padding,
            vertical_padding,
            card_spacing,
            palette,
            render_row,
        );
        self.resolved_est_heights = est_heights;
        let cur_range = self.last_rendered_range.clone();
        let end = cur_range.end.min(self.resolved_est_heights.len());
        for vis_i in cur_range.start.min(end)..end {
            let sk = clamp_stream_item_key(key_at_index(vis_i));
            if let Some(&mh) = self.measured_heights.get(&sk) {
                self.resolved_est_heights[vis_i] = mh;
            }
        }
        vp_rect
    }

    /// Renders a virtualized vertical card stream inside [`ScrollArea::vertical()`] using
    /// [`VirtualList`], executing queued [`ScrollOp`]s, mid-stream insertion scroll compensation,
    /// symmetrical viewport focus clamping, and [`MiddleClickAutoScroll`].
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
        let eff_spacing = card_spacing.max(0.0);
        let explicit_focus_key = self.explicit_focused_item_key.take();
        let keys_changed = self.cached_item_keys.len() != item_count
            || (0..item_count)
                .any(|idx| self.cached_item_keys[idx] != clamp_stream_item_key(key_at_index(idx)));
        let needs_prefix_rebuild = self.prefix_dirty
            || keys_changed
            || self.cached_row_y.len() != item_count
            || self.cached_row_h.len() != item_count
            || (self.cached_spacing - eff_spacing).abs() > 1e-4
            || self.cached_measured_len != self.measured_heights.len()
            || self.cached_est_heights.as_slice() != est_heights;
        let mut mid_stream_scroll_comp = 0.0_f32;
        if needs_prefix_rebuild {
            let mut new_keys: Vec<u64> = Vec::with_capacity(item_count);
            let mut new_row_y: Vec<f32> = Vec::with_capacity(item_count);
            let mut new_row_h: Vec<f32> = Vec::with_capacity(item_count);
            let mut acc_y = 0.0_f32;
            for idx in 0..item_count {
                let safe_k = clamp_stream_item_key(key_at_index(idx));
                let h = self
                    .measured_heights
                    .get(&safe_k)
                    .copied()
                    .or_else(|| est_heights.get(idx).copied())
                    .or_else(|| self.estimated_heights.get(&safe_k).copied())
                    .unwrap_or(80.0)
                    .max(24.0);
                new_keys.push(safe_k);
                new_row_y.push(acc_y);
                new_row_h.push(h);
                acc_y += h + eff_spacing;
            }

            if keys_changed
                && !self.cached_item_keys.is_empty()
                && !new_keys.starts_with(&self.cached_item_keys)
            {
                let anchor_key = explicit_focus_key.or(self.anchor_item_key);
                if let Some(ak) = anchor_key
                    && let Some(old_idx) = self.cached_item_keys.iter().position(|&k| k == ak)
                    && let Some(new_idx) = new_keys.iter().position(|&k| k == ak)
                    && old_idx != new_idx
                    && (self.stream.scroll_y > 1.0 || old_idx > 0)
                {
                    if explicit_focus_key.is_none() {
                        self.stream.focused_idx = new_idx;
                    }
                    let old_above = self.cached_row_y.get(old_idx).copied().unwrap_or(0.0);
                    let new_above = new_row_y.get(new_idx).copied().unwrap_or(0.0);
                    let delta_y = new_above - old_above;
                    if delta_y.abs() > 1.0 {
                        mid_stream_scroll_comp = delta_y;
                    }
                }

                let first_diff = self
                    .cached_item_keys
                    .iter()
                    .zip(&new_keys)
                    .position(|(a, b)| a != b)
                    .unwrap_or_else(|| self.cached_item_keys.len().min(new_keys.len()));
                if first_diff <= self.last_mounted_range.end {
                    self.virtual_list.reset();
                    self.suppress_core_focus_clamp();
                }
            }

            self.cached_item_keys = new_keys;
            self.cached_row_y = new_row_y;
            self.cached_row_h = new_row_h;
            self.cached_est_heights.clear();
            self.cached_est_heights.extend_from_slice(est_heights);
            self.cached_spacing = eff_spacing;
            self.cached_measured_len = self.measured_heights.len();
            self.prefix_dirty = false;
        }
        let est_list_h = match (self.cached_row_y.last(), self.cached_row_h.last()) {
            (Some(&last_y), Some(&last_h)) => (last_y + last_h).max(0.0),
            _ => 0.0,
        };
        let est_total: f32 = (est_list_h + vertical_padding.max(0.0) * 2.0).max(vp_h);
        let est_max_scroll = (est_total - vp_h).max(0.0);
        let mut override_scroll_y: Option<f32> = None;
        let mut target_suppresses_clamp = false;

        let physical_wheel_scrolled = has_physical_wheel_event(ui.ctx());
        let smooth_wheel_moved = ui.input(|i| i.smooth_scroll_delta.y.abs() > 0.1);
        let primary_pointer_down = ui.input(|i| i.pointer.button_down(PointerButton::Primary));
        let user_interacted = physical_wheel_scrolled
            || primary_pointer_down
            || ui.input(|i| i.pointer.button_pressed(PointerButton::Middle));
        if user_interacted {
            self.smooth_target = None;
        }
        if physical_wheel_scrolled || (smooth_wheel_moved && !self.is_stabilizing_scroll()) {
            self.suppress_next_core_clamp = false;
        }

        // Apply any above-viewport height refinement delta from the previous pass plus any
        // mid-stream item-insertion scroll compensation (`new_above - old_above`) into
        // `self.stream.scroll_y` up-front so `pending_ops` (`AlignItem`, `ScrollBy`, autoscroll)
        // compute targets in the updated `row_y` coordinate space without losing compensation.
        let pending_above_comp = std::mem::take(&mut self.pending_above_height_comp);
        let mut need_above_comp_override = false;
        let total_pre_comp =
            mid_stream_scroll_comp + if primary_pointer_down { 0.0 } else { pending_above_comp };
        if total_pre_comp.abs() > 0.5 {
            self.stream.scroll_y = (self.stream.scroll_y + total_pre_comp).max(0.0);
            if mid_stream_scroll_comp.abs() > 0.5 {
                self.suppress_core_focus_clamp();
            }
            if let Some(ref mut anim) = self.smooth_target {
                anim.start_y = (anim.start_y + total_pre_comp).max(0.0);
                anim.target_y = (anim.target_y + total_pre_comp).max(0.0);
            } else {
                need_above_comp_override = true;
            }
        }

        if let Some(auto_y) = self
            .autoscroll
            .pre_scroll_step(ui.ctx(), self.stream.scroll_y)
        {
            self.smooth_target = None;
            self.suppress_next_core_clamp = false;
            let max_auto = (self.stream.content_height.max(est_total) - vp_h).max(0.0);
            override_scroll_y = Some(auto_y.clamp(0.0, max_auto));
        }

        let last_item_slots = (item_count > 0)
            .then(|| clamp_stream_item_key(key_at_index(item_count - 1)))
            .and_then(|last_k| self.slot_rects.get(&(last_k, None)).copied());

        let ops: Vec<ScrollOp> = std::mem::take(&mut self.pending_ops);
        let mut requested_target_y: Option<(f32, bool, bool)> = None;
        let mut deferred_post_layout_this_frame = false;
        for op in ops {
            match op {
                ScrollOp::SnapTop => {
                    self.pending_align = None;
                    self.pending_snap_bottom_passes = 0;
                    deferred_post_layout_this_frame = false;
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    self.suppress_next_core_clamp = true;
                    requested_target_y = Some((0.0, true, false));
                }
                ScrollOp::SnapBottom => {
                    self.pending_align = None;
                    deferred_post_layout_this_frame = false;
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    self.suppress_next_core_clamp = true;
                    if item_count == 0 {
                        self.pending_snap_bottom_passes = 0;
                        requested_target_y = Some((0.0, true, false));
                    } else if let Some(last_slots) = last_item_slots {
                        let bottom_limit = pre_vp_rect.max.y - vertical_padding.max(0.0);
                        let overflow = last_slots.card_rect.max.y - bottom_limit;
                        if overflow <= 2.0 {
                            // Last item is already fully visible at the bottom of the viewport:
                            // never jump upward to a coarse estimated scroll offset!
                            self.pending_snap_bottom_passes = 0;
                        } else {
                            self.pending_snap_bottom_passes = 1;
                            requested_target_y =
                                Some(((self.stream.scroll_y + overflow).max(0.0), true, false));
                        }
                    } else {
                        self.pending_snap_bottom_passes = 2;
                        let target = (self.stream.content_height.max(est_total) - vp_h)
                            .max(est_max_scroll)
                            .max(self.stream.scroll_y);
                        requested_target_y = Some((target, true, false));
                    }
                }
                ScrollOp::ScrollBy(dy) => {
                    let base = requested_target_y
                        .map(|(y, _, _)| y)
                        .or_else(|| self.smooth_target.map(|t| t.target_y))
                        .or(override_scroll_y)
                        .unwrap_or(self.stream.scroll_y);
                    let max_s = (self.stream.content_height.max(est_total) - vp_h).max(0.0);
                    requested_target_y = Some(((base + dy).clamp(0.0, max_s), false, false));
                }
                ScrollOp::ScrollToY(y) => {
                    self.pending_align = None;
                    self.pending_snap_bottom_passes = 0;
                    deferred_post_layout_this_frame = false;
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    self.suppress_next_core_clamp = true;
                    let max_s = (self.stream.content_height.max(est_total) - vp_h).max(0.0);
                    requested_target_y = Some((y.clamp(0.0, max_s), true, true));
                }
                ScrollOp::AlignItem {
                    item_key,
                    sub_path,
                    slot,
                    mode,
                } => {
                    self.pending_snap_bottom_passes = 0;
                    self.stream.suppress_next_scroll_focus_clamp = true;
                    self.suppress_next_core_clamp = true;
                    let is_post_layout_mode = matches!(
                        mode,
                        ScrollAlignMode::ExpandedMedia { .. }
                            | ScrollAlignMode::ExpandedCard
                            | ScrollAlignMode::CollapsedCard
                    );
                    if is_post_layout_mode {
                        let keep_existing_stronger =
                            self.pending_align.as_ref().is_some_and(|existing| {
                                existing.remaining_passes > 0
                                    && clamp_stream_item_key(existing.item_key)
                                        == clamp_stream_item_key(item_key)
                                    && !matches!(
                                        existing.mode,
                                        ScrollAlignMode::ExpandedMedia { .. }
                                            | ScrollAlignMode::ExpandedCard
                                            | ScrollAlignMode::CollapsedCard
                                    )
                            });
                        if !keep_existing_stronger {
                            // Let the newly expanded/collapsed card lay out in place on this frame
                            // first (preserving VirtualList row positions and scroll_y), then align
                            // against its freshly measured slot_rects on the immediate next pass!
                            deferred_post_layout_this_frame = true;
                            self.pending_align = Some(PendingAlignOp {
                                item_key,
                                sub_path,
                                slot,
                                mode,
                                remaining_passes: 4,
                            });
                        }
                    } else {
                        deferred_post_layout_this_frame = false;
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
                            if let Some(d) =
                                self.resolve_align_delta_from_rects(&align, pre_vp_rect)
                            {
                                let base = requested_target_y
                                    .map(|(y, _, _)| y)
                                    .or(override_scroll_y)
                                    .unwrap_or(self.stream.scroll_y);
                                let clamped_at_top = d < 0.0 && base <= 0.5;
                                let clamped_at_bottom = d > 0.0
                                    && self.last_mounted_range.end >= item_count
                                    && base + pre_vp_rect.height()
                                        >= self.stream.content_height - 2.0;
                                if clamped_at_top || clamped_at_bottom {
                                    self.pending_align = None;
                                } else {
                                    let mut target_y = (base + d).max(0.0);
                                    if d > 0.0
                                        && self.last_mounted_range.end >= item_count
                                        && self.stream.content_height > 0.0
                                    {
                                        let max_s = (self.stream.content_height
                                            - pre_vp_rect.height())
                                        .max(0.0);
                                        target_y = target_y.min(max_s);
                                    }
                                    if (target_y - base).abs() >= 0.5 {
                                        requested_target_y = Some((target_y, true, false));
                                        self.pending_align = Some(PendingAlignOp {
                                            remaining_passes: if self.smooth_keyboard_scrolling {
                                                0
                                            } else {
                                                1
                                            },
                                            ..align
                                        });
                                    } else {
                                        self.pending_align = None;
                                    }
                                }
                            } else {
                                self.pending_align = None;
                            }
                        } else {
                            let target_idx = (0..item_count)
                                .find(|&i| clamp_stream_item_key(key_at_index(i)) == safe_key);
                            if let Some(idx) = target_idx {
                                requested_target_y = Some((
                                    self.estimate_unmounted_scroll_y(
                                        idx,
                                        est_list_h,
                                        vertical_padding,
                                        vp_h,
                                        align.mode,
                                    ),
                                    true,
                                    true,
                                ));
                            }
                            self.pending_align = Some(PendingAlignOp {
                                remaining_passes: 10,
                                ..align
                            });
                        }
                    }
                }
            }
        }

        if let Some((target_y, suppress_clamp, force_instant)) = requested_target_y {
            target_suppresses_clamp = suppress_clamp;
            if self.smooth_keyboard_scrolling
                && !force_instant
                && (target_y - self.stream.scroll_y).abs() >= 1.0
            {
                let now = ui.input(|i| i.time);
                let dist = (target_y - self.stream.scroll_y).abs();
                let dur = (dist / 1000.0).clamp(0.10, 0.25) as f64;
                self.smooth_target = Some(SmoothScrollTarget {
                    start_y: self.stream.scroll_y,
                    target_y,
                    start_time: now,
                    end_time: now + dur,
                    suppress_focus_clamp: suppress_clamp,
                });
            } else {
                self.smooth_target = None;
                override_scroll_y = Some(target_y);
            }
        } else if override_scroll_y.is_none() && self.smooth_target.is_none() {
            if self.pending_snap_bottom_passes > 0 {
                self.pending_snap_bottom_passes -= 1;
                self.stream.suppress_next_scroll_focus_clamp = true;
                self.suppress_next_core_clamp = true;
                if let Some(last_slots) = last_item_slots {
                    let bottom_limit = pre_vp_rect.max.y - vertical_padding.max(0.0);
                    let overflow = last_slots.card_rect.max.y - bottom_limit;
                    if overflow <= 2.0 {
                        self.pending_snap_bottom_passes = 0;
                    } else {
                        override_scroll_y = Some((self.stream.scroll_y + overflow).max(0.0));
                    }
                } else {
                    let max_s = (self.stream.content_height.max(est_total) - vp_h)
                        .max(self.stream.scroll_y);
                    override_scroll_y = Some(max_s);
                }
            } else if !deferred_post_layout_this_frame
                && let Some(mut align) = self.pending_align.take()
            {
                self.suppress_next_core_clamp = true;
                let safe_key = clamp_stream_item_key(align.item_key);
                let is_post_layout_mode = matches!(
                    align.mode,
                    ScrollAlignMode::ExpandedMedia { .. }
                        | ScrollAlignMode::ExpandedCard
                        | ScrollAlignMode::CollapsedCard
                );
                let is_mounted = self
                    .slot_rects
                    .contains_key(&(safe_key, align.sub_path.clone()))
                    || self.slot_rects.contains_key(&(safe_key, None));
                if is_mounted {
                    if let Some(d) = self.resolve_align_delta_from_rects(&align, pre_vp_rect) {
                        let clamped_at_top = d < 0.0 && self.stream.scroll_y <= 0.5;
                        let clamped_at_bottom = d > 0.0
                            && self.last_mounted_range.end >= item_count
                            && self.stream.scroll_y + pre_vp_rect.height()
                                >= self.stream.content_height - 2.0;
                        if clamped_at_top || clamped_at_bottom {
                            align.remaining_passes = 0;
                        } else {
                            self.stream.suppress_next_scroll_focus_clamp = true;
                            let mut target_y = (self.stream.scroll_y + d).max(0.0);
                            if d > 0.0
                                && self.last_mounted_range.end >= item_count
                                && self.stream.content_height > 0.0
                            {
                                let max_s = (self.stream.content_height - pre_vp_rect.height())
                                    .max(0.0);
                                target_y = target_y.min(max_s);
                            }
                            if self.smooth_keyboard_scrolling
                                && d.abs() >= 1.0
                                && (!is_post_layout_mode || align.remaining_passes > 1)
                            {
                                let now = ui.input(|i| i.time);
                                let dur = (d.abs() / 1000.0).clamp(0.10, 0.22) as f64;
                                self.smooth_target = Some(SmoothScrollTarget {
                                    start_y: self.stream.scroll_y,
                                    target_y,
                                    start_time: now,
                                    end_time: now + dur,
                                    suppress_focus_clamp: true,
                                });
                                align.remaining_passes = if is_post_layout_mode { 1 } else { 0 };
                            } else {
                                override_scroll_y = Some(target_y);
                                align.remaining_passes = if is_post_layout_mode && align.remaining_passes > 1 {
                                    1
                                } else {
                                    align.remaining_passes.saturating_sub(1)
                                };
                            }
                        }
                    } else {
                        // Target is mounted and already aligned within inset tolerance!
                        align.remaining_passes = 0;
                    }
                } else {
                    if let Some(idx) =
                        (0..item_count).find(|&i| clamp_stream_item_key(key_at_index(i)) == safe_key)
                    {
                        let mut est_y = self.estimate_unmounted_scroll_y(
                            idx,
                            est_list_h,
                            vertical_padding,
                            vp_h,
                            align.mode,
                        );
                        if !self.last_mounted_range.is_empty() {
                            if idx >= self.last_mounted_range.end {
                                est_y = est_y.max(self.stream.scroll_y + vp_h * 0.85);
                            } else if idx < self.last_mounted_range.start {
                                est_y = est_y.min((self.stream.scroll_y - vp_h * 0.85).max(0.0));
                            }
                        }
                        self.stream.suppress_next_scroll_focus_clamp = true;
                        override_scroll_y = Some(est_y);
                    }
                    align.remaining_passes = align.remaining_passes.saturating_sub(1);
                }
                if align.remaining_passes > 0 {
                    self.pending_align = Some(align);
                }
            }
        }

        if need_above_comp_override && override_scroll_y.is_none() && self.smooth_target.is_none() {
            let wheel_dy = if physical_wheel_scrolled || smooth_wheel_moved {
                ui.input(|i| i.smooth_scroll_delta.y)
            } else {
                0.0
            };
            override_scroll_y = Some((self.stream.scroll_y - wheel_dy).max(0.0));
            if !physical_wheel_scrolled && !smooth_wheel_moved {
                self.stream.suppress_next_scroll_focus_clamp = true;
                self.suppress_next_core_clamp = true;
            }
        }

        if override_scroll_y.is_none()
            && let Some(anim) = self.smooth_target
        {
            let (now, dt) = ui.input(|i| (i.time, i.predicted_dt.min(i.stable_dt).min(0.02)));
            let span = (anim.end_time - anim.start_time).max(0.001);
            // Advance by `dt` on the starting frame too so frame 1 shows immediate smooth motion
            let elapsed = (now - anim.start_time).max(dt as f64);
            let raw_t = (elapsed / span).clamp(0.0, 1.0) as f32;
            let eased_t = egui::emath::ease_in_ease_out(raw_t);
            if raw_t >= 1.0 || (anim.target_y - self.stream.scroll_y).abs() < 0.5 {
                override_scroll_y = Some(anim.target_y);
                if anim.suppress_focus_clamp {
                    self.stream.suppress_next_scroll_focus_clamp = true;
                }
                self.smooth_target = None;
                if self.pending_snap_bottom_passes > 0 {
                    self.pending_snap_bottom_passes = 1;
                }
            } else {
                let y = egui::emath::lerp(anim.start_y..=anim.target_y, eased_t);
                override_scroll_y = Some(y);
                if anim.suppress_focus_clamp {
                    target_suppresses_clamp = true;
                    self.stream.suppress_next_scroll_focus_clamp = true;
                }
                ui.ctx().request_repaint();
            }
        }

        self.slot_rects.clear();
        self.media_attachment_rects.clear();
        self.above_row_shifts.clear();

        if override_scroll_y.is_some() && !physical_wheel_scrolled {
            ui.ctx().input_mut(|i| i.smooth_scroll_delta.y = 0.0);
        }

        let mut sa = ScrollArea::vertical()
            .id_salt(scroll_id)
            .animated(self.smooth_keyboard_scrolling)
            .auto_shrink([false, false]);
        if let Some(y) = override_scroll_y {
            sa = sa.vertical_scroll_offset(y);
        }

        let h_margin = horizontal_padding.round().clamp(0.0, 127.0) as i8;
        let v_margin = vertical_padding.round().clamp(0.0, 127.0) as i8;
        let v_pad = vertical_padding.max(0.0);
        let mut mounted_slots: Vec<(u64, CardSlotRects)> = Vec::with_capacity(24);
        let above_row_shifts = &mut self.above_row_shifts;
        let row_y = &self.cached_row_y;
        let row_h = &self.cached_row_h;
        let measured_heights = &mut self.measured_heights;
        let prefix_dirty = &mut self.prefix_dirty;
        let prev_total_h = &mut self.last_total_list_h;
        let mut mounted_range = 0..0;
        let mut rendered_bounds: Option<(usize, usize)> = None;
        let mut content_origin_y_opt: Option<f32> = None;
        let mut above_height_comp = 0.0_f32;

        let sa_out = sa.show_viewport(ui, |ui, rel_viewport| {
            content_origin_y_opt = Some(ui.cursor().min.y);
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(h_margin, v_margin))
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = eff_spacing;
                    if item_count == 0 {
                        *prev_total_h = 0.0;
                        return;
                    }

                    let list_top = ui.cursor().min;
                    let avail_w = ui.available_width();
                    let prev_h_safe = if prev_total_h.is_finite() {
                        *prev_total_h
                    } else {
                        0.0
                    };
                    let list_max_h =
                        prev_h_safe.max(est_total).max(ui.max_rect().height()) + 100_000.0;

                    // Stateless O(log N) viewport window selection with 300px vertical overscan:
                    let vis_top = if rel_viewport.min.y.is_finite() {
                        (rel_viewport.min.y - v_pad).max(0.0)
                    } else {
                        0.0
                    };
                    let max_vp_span = vp_h.max(200.0) + 64.0;
                    let vp_span = if rel_viewport.height().is_finite() {
                        rel_viewport.height().clamp(1.0, max_vp_span)
                    } else {
                        vp_h.max(200.0)
                    };
                    let vis_bottom = vis_top + vp_span;
                    const OVERSCAN_PX: f32 = 300.0;
                    let mount_top = (vis_top - OVERSCAN_PX).max(0.0);
                    let mount_bottom = vis_bottom + OVERSCAN_PX;

                    let mut first_vis_idx = row_y
                        .partition_point(|&y| y <= vis_top)
                        .saturating_sub(1)
                        .min(item_count - 1);
                    while first_vis_idx + 1 < item_count
                        && row_y[first_vis_idx] + row_h[first_vis_idx] <= vis_top
                    {
                        first_vis_idx += 1;
                    }

                    let mut start_idx = row_y
                        .partition_point(|&y| y <= mount_top)
                        .saturating_sub(1)
                        .min(first_vis_idx);
                    while start_idx < first_vis_idx
                        && row_y[start_idx] + row_h[start_idx] <= mount_top
                    {
                        start_idx += 1;
                    }

                    let end_idx = row_y
                        .partition_point(|&y| y <= mount_bottom)
                        .max(first_vis_idx + 1)
                        .min(item_count);

                    // 1. Anchor `first_vis_idx .. end_idx` at `list_top.y + row_y[first_vis_idx]` so
                    // newly measured above-viewport overscan rows (`start_idx .. first_vis_idx`) never
                    // push the visible viewport cards down on the current frame.
                    let anchor_y = list_top.y + row_y[first_vis_idx];
                    let mut vis_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .id_salt("scry_vstream_rows")
                            .max_rect(Rect::from_min_size(
                                egui::pos2(list_top.x, anchor_y),
                                Vec2::new(avail_w, list_max_h),
                            ))
                            .sense(egui::Sense::focusable_noninteractive())
                            .layout(*ui.layout()),
                    );
                    vis_ui.spacing_mut().item_spacing.y = eff_spacing;

                    let mut last_vis_bottom_y = anchor_y;
                    for idx in first_vis_idx..end_idx {
                        let row_key = clamp_stream_item_key(key_at_index(idx));
                        let (ikey, slots) = vis_ui
                            .push_id(row_key, |row_ui| {
                                row_ui.set_min_width(avail_w);
                                render_row(row_ui, idx)
                            })
                            .inner;
                        let safe_k = clamp_stream_item_key(ikey);
                        let actual_h = slots.card_rect.height();
                        if actual_h > 0.0 {
                            let prev = measured_heights.insert(safe_k, actual_h);
                            if prev.is_none_or(|p| (p - actual_h).abs() > 0.05) {
                                *prefix_dirty = true;
                            }
                        }
                        last_vis_bottom_y = vis_ui.min_rect().max.y;
                        mounted_slots.push((ikey, slots));
                    }

                    // 2. Lay out above-viewport overscan rows (`start_idx .. first_vis_idx`) bottom-up
                    // above `anchor_y`, accumulating any height refinement delta for atomic scroll-offset
                    // compensation at the end of this pass.
                    let mut cur_above_bottom = anchor_y - eff_spacing;
                    for idx in (start_idx..first_vis_idx).rev() {
                        let row_key = clamp_stream_item_key(key_at_index(idx));
                        let assumed_h = row_h[idx];
                        let est_row_top = cur_above_bottom - assumed_h;
                        let mut above_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .id_salt("scry_vstream_rows")
                                .max_rect(Rect::from_min_size(
                                    egui::pos2(list_top.x, est_row_top),
                                    Vec2::new(avail_w, list_max_h),
                                ))
                                .sense(egui::Sense::focusable_noninteractive())
                                .layout(*ui.layout()),
                        );
                        above_ui.set_min_width(avail_w);
                        let (ikey, mut slots) = above_ui
                            .push_id(row_key, |row_ui| {
                                row_ui.set_min_width(avail_w);
                                render_row(row_ui, idx)
                            })
                            .inner;
                        let actual_h = slots.card_rect.height();
                        let safe_k = clamp_stream_item_key(ikey);
                        if actual_h > 0.0 {
                            let dh = actual_h - assumed_h;
                            if dh.abs() > 0.5 {
                                above_height_comp += dh;
                                above_row_shifts.insert(safe_k, -dh);
                                // Shift recorded slot_rect so its bottom sits flush at `cur_above_bottom`
                                let shift_up = Vec2::new(0.0, -dh);
                                slots.card_rect = slots.card_rect.translate(shift_up);
                                slots.body_rect = slots.body_rect.translate(shift_up);
                                slots.media_rect = slots.media_rect.map(|r| r.translate(shift_up));
                            }
                            let prev = measured_heights.insert(safe_k, actual_h);
                            if prev.is_none_or(|p| (p - actual_h).abs() > 0.05) {
                                *prefix_dirty = true;
                            }
                            cur_above_bottom -= actual_h + eff_spacing;
                        } else {
                            cur_above_bottom -= assumed_h + eff_spacing;
                        }
                        mounted_slots.push((ikey, slots));
                    }

                    mounted_range = start_idx..end_idx;
                    rendered_bounds = Some((start_idx, end_idx));

                    let end_bottom_rel =
                        ((last_vis_bottom_y - list_top.y) + above_height_comp).max(0.0);
                    let raw_total_h = if end_idx >= item_count {
                        end_bottom_rel
                    } else {
                        let tail_h = (est_list_h - row_y[end_idx]).max(0.0) + eff_spacing;
                        end_bottom_rel + tail_h
                    }
                    .round();

                    let total_list_h =
                        if prev_h_safe > 0.0 && (prev_h_safe - raw_total_h).abs() <= 1.5 {
                            prev_h_safe
                        } else {
                            *prev_total_h = raw_total_h;
                            raw_total_h
                        };
                    ui.advance_cursor_after_rect(Rect::from_min_size(
                        list_top,
                        Vec2::new(avail_w, total_list_h),
                    ));
                });
        });

        let actual_vp_rect = sa_out.inner_rect;
        if above_height_comp.abs() > 0.5 && !primary_pointer_down {
            self.pending_above_height_comp += above_height_comp;
        }
        let actual_scroll_y = sa_out.state.clamped_offset().y.max(0.0);
        let actual_content_h = sa_out.content_size.y.max(actual_vp_rect.height());
        let used_scroll_y = content_origin_y_opt
            .map(|orig_y| (actual_vp_rect.min.y - orig_y).max(0.0))
            .unwrap_or(actual_scroll_y);
        self.last_clamp_shift_y = used_scroll_y - actual_scroll_y;
        self.catching_up_rows = false;

        self.last_mounted_range = mounted_range.clone();
        self.last_rendered_range = rendered_bounds
            .map(|(lo, hi)| lo..hi)
            .unwrap_or(mounted_range);
        for (ikey, slots) in mounted_slots {
            self.record_slot_rects(ikey, None, slots);
        }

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
        if target_suppresses_clamp && self.smooth_target.is_some() {
            self.stream.suppress_next_scroll_focus_clamp = true;
        }
        self.anchor_item_key = explicit_focus_key
            .or_else(|| self.cached_item_keys.get(self.stream.focused_idx).copied());

        if self.pending_align.is_some()
            || self.pending_snap_bottom_passes > 0
            || self.smooth_target.is_some()
        {
            ui.ctx().request_repaint();
        }

        self.autoscroll.post_scroll_area(ui, actual_vp_rect, palette);
        let _ = Vec2::ZERO;
        actual_vp_rect
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::DARK_PALETTE;

    #[test]
    fn test_egui_middle_click_autoscroll_toggle_hold_duration_unfocus_and_cancel_reclick() {
        let ctx = egui::Context::default();
        let mut auto = MiddleClickAutoScroll::new();
        auto.set_max_scroll_y(5000.0);
        let vp = Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(800.0, 600.0));
        let origin = egui::pos2(200.0, 200.0);
        let down_pt = egui::pos2(200.0, 280.0);
        let mut scroll_y = 0.0_f32;

        let run_frame = |auto: &mut MiddleClickAutoScroll,
                         scroll_y: &mut f32,
                         time: f64,
                         events: Vec<egui::Event>| {
            let raw = egui::RawInput {
                screen_rect: Some(vp),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(raw, |ui| {
                reset_card_interaction_flags(ui.ctx());
                clear_any_key_pressed_this_frame(ui.ctx());
                if let Some(next_y) = auto.pre_scroll_step(ui.ctx(), *scroll_y) {
                    *scroll_y = next_y;
                }
                auto.post_scroll_area(ui, vp, &DARK_PALETTE);
            });
            out.textures_delta.clear();
        };

        // 1. Single-frame quick middle-click (< 220ms, 0px drift) latches auto-scroll ON.
        run_frame(
            &mut auto,
            &mut scroll_y,
            1.00,
            vec![
                egui::Event::PointerMoved(origin),
                egui::Event::PointerButton {
                    pos: origin,
                    button: PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: origin,
                    button: PointerButton::Middle,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(auto.is_active(), "Quick middle-click must latch auto-scroll ON");

        // Move pointer +80px down -> advances scroll_y.
        run_frame(&mut auto, &mut scroll_y, 1.05, vec![egui::Event::PointerMoved(down_pt)]);
        assert!(scroll_y > 0.0, "Latched auto-scroll must advance scroll_y");

        // Single-frame middle-click cancels auto-scroll AND must NOT swallow the next frame's click!
        run_frame(
            &mut auto,
            &mut scroll_y,
            1.10,
            vec![
                egui::Event::PointerButton {
                    pos: down_pt,
                    button: PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: down_pt,
                    button: PointerButton::Middle,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(!auto.is_active(), "Second quick click must toggle auto-scroll OFF");

        run_frame(
            &mut auto,
            &mut scroll_y,
            1.15,
            vec![
                egui::Event::PointerButton {
                    pos: origin,
                    button: PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: origin,
                    button: PointerButton::Middle,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(
            auto.is_active(),
            "Immediate re-click on the next frame must not be swallowed by suppress_release_click"
        );

        // 2. WindowFocused(false) cancels active auto-scroll cleanly.
        run_frame(
            &mut auto,
            &mut scroll_y,
            1.20,
            vec![egui::Event::WindowFocused(false)],
        );
        assert!(
            !auto.is_active(),
            "Window unfocus must cancel active auto-scroll"
        );

        // 3. Stationary press-and-hold (>= 220ms, 0px drift) clears immediately on release!
        run_frame(
            &mut auto,
            &mut scroll_y,
            2.00,
            vec![
                egui::Event::PointerMoved(origin),
                egui::Event::PointerButton {
                    pos: origin,
                    button: PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(auto.is_active(), "Pressing middle mouse must start auto-scroll");
        run_frame(&mut auto, &mut scroll_y, 2.25, vec![]);
        assert!(auto.is_active(), "Holding stationary keeps auto-scroll active");
        run_frame(
            &mut auto,
            &mut scroll_y,
            2.26,
            vec![egui::Event::PointerButton {
                pos: origin,
                button: PointerButton::Middle,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(
            !auto.is_active(),
            "Releasing middle mouse after holding >= 220ms must clear auto-scroll"
        );

        // 4. Hold-and-drag (> 6px while held, < 220ms) scrolls while held and clears on release!
        let before_drag_y = scroll_y;
        run_frame(
            &mut auto,
            &mut scroll_y,
            3.00,
            vec![
                egui::Event::PointerMoved(origin),
                egui::Event::PointerButton {
                    pos: origin,
                    button: PointerButton::Middle,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        run_frame(&mut auto, &mut scroll_y, 3.05, vec![egui::Event::PointerMoved(down_pt)]);
        assert!(
            scroll_y > before_drag_y,
            "Holding middle mouse and dragging must scroll while held"
        );
        run_frame(
            &mut auto,
            &mut scroll_y,
            3.08,
            vec![egui::Event::PointerButton {
                pos: down_pt,
                button: PointerButton::Middle,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(
            !auto.is_active(),
            "Releasing middle mouse after hold-and-drag must clear auto-scroll immediately"
        );
    }

    #[test]
    fn estimate_unmounted_scroll_y_obeys_focus_scroll_alignment_modes() {
        let mut st = EguiVirtualStreamState::<()>::new();
        // Row 0: short (80px at y=0), Row 1: tall (600px at y=100), Row 2: short (80px at y=720)
        st.cached_row_y = vec![0.0, 100.0, 720.0];
        st.cached_row_h = vec![80.0, 600.0, 80.0];
        let est_h = 800.0;
        let pad = 16.0;
        let vp_h = 400.0;

        // NearestEdge: FocusStep down onto short row 2 bottom-aligns; FocusStep up onto tall row 1 bottom-aligns
        st.set_focus_scroll_alignment(scry_core::FocusScrollAlignment::NearestEdge);
        assert_eq!(
            st.estimate_unmounted_scroll_y(2, est_h, pad, vp_h, ScrollAlignMode::FocusStep { is_down: true }),
            (pad + 720.0 + 80.0 - (vp_h - DEFAULT_SCROLL_INSET)).max(0.0)
        );
        assert_eq!(
            st.estimate_unmounted_scroll_y(1, est_h, pad, vp_h, ScrollAlignMode::FocusStep { is_down: false }),
            (pad + 100.0 + 600.0 - (vp_h - DEFAULT_SCROLL_INSET)).max(0.0)
        );

        // TopWhenScrolling & AlwaysTop: any unmounted FocusStep target top-aligns (short down & tall up)
        for mode in [
            scry_core::FocusScrollAlignment::TopWhenScrolling,
            scry_core::FocusScrollAlignment::AlwaysTop,
        ] {
            st.set_focus_scroll_alignment(mode);
            assert_eq!(
                st.estimate_unmounted_scroll_y(2, est_h, pad, vp_h, ScrollAlignMode::FocusStep { is_down: true }),
                (pad + 720.0 - DEFAULT_SCROLL_INSET).max(0.0)
            );
            assert_eq!(
                st.estimate_unmounted_scroll_y(1, est_h, pad, vp_h, ScrollAlignMode::FocusStep { is_down: false }),
                (pad + 100.0 - DEFAULT_SCROLL_INSET).max(0.0)
            );
        }
    }

    #[test]
    fn holding_j_at_bottom_of_stream_never_overshoots_or_jitters() {
        use crate::theme::DARK_PALETTE;

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 500.0));
        let item_count = 30usize;
        let last_key = item_count as u64;

        for mode in [
            scry_core::FocusScrollAlignment::NearestEdge,
            scry_core::FocusScrollAlignment::TopWhenScrolling,
            scry_core::FocusScrollAlignment::AlwaysTop,
        ] {
            let ctx = egui::Context::default();
            let mut stream = EguiVirtualStreamState::<()>::new();
            stream.set_focus_scroll_alignment(mode);

            let run_pass = |stream: &mut EguiVirtualStreamState<()>| {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        ..Default::default()
                    },
                    |ui| {
                        egui::CentralPanel::default().show(ui, |ui| {
                            stream.show_virtual_cards_estimated(
                                ui,
                                ("bottom_jitter_test", mode as u8),
                                1,
                                1,
                                item_count,
                                |idx| (idx + 1) as u64,
                                |_, _| 100.0,
                                0.0,
                                4.0,
                                8.0,
                                &DARK_PALETTE,
                                |ui, idx| {
                                    let resp = ui.allocate_response(
                                        egui::vec2(ui.available_width(), 100.0),
                                        egui::Sense::hover(),
                                    );
                                    (
                                        (idx + 1) as u64,
                                        CardSlotRects {
                                            card_rect: resp.rect,
                                            body_rect: resp.rect,
                                            media_rect: None,
                                        },
                                    )
                                },
                            );
                        });
                    },
                );
                out.textures_delta.clear();
            };

            // Snap to bottom and let layout settle.
            stream.stream.focused_idx = item_count - 1;
            stream.queue_scroll_op(ScrollOp::SnapBottom);
            for _ in 0..4 {
                run_pass(&mut stream);
            }
            let settled_y = stream.stream.scroll_y;
            assert!(settled_y > 0.0, "stream should have scrolled to bottom");

            // Repeatedly queue FocusStep down on the last item (simulating holding `j`).
            for step in 0..6 {
                stream.queue_scroll_op(ScrollOp::AlignItem {
                    item_key: last_key,
                    sub_path: None,
                    slot: ScrollSlot::Card,
                    mode: ScrollAlignMode::FocusStep { is_down: true },
                });
                run_pass(&mut stream);
                assert!(
                    (stream.stream.scroll_y - settled_y).abs() <= 0.5,
                    "holding j at bottom jittered in {mode:?} on step {step}: settled={settled_y}, got={}",
                    stream.stream.scroll_y
                );
            }
        }
    }
}
