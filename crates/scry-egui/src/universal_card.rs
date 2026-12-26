//! Domain-neutral `UniversalCard` builder, collapsible tall-body helper, header pill/action
//! helpers, and `egui` geometry wrappers over [`scry_core::UniversalCardSpec`].

use egui::{
    Align, Color32, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, PointerButton, Pos2,
    Rect, RichText, Sense, Stroke, Ui, UiBuilder, Vec2,
};

pub use scry_core::{
    CardActionSpec, CardActionTone, CardBadgeSpec, CardMediaSpec, CardOuterWidth, CardPadding,
    CardWidthMode, CollapsedCardStubSpec,
    DEFAULT_COLLAPSED_STUB_EXPAND_LABEL, DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL,
    DEFAULT_COLLAPSIBLE_EXPAND_LABEL, DEFAULT_EXPANDED_STUB_COLLAPSE_LABEL, HeaderItemSpec,
    MIN_NESTED_CARD_WIDTH_PX, MULTI_MEDIA_ITEM_GAP, NESTED_CARD_RAIL_INDENT,
    NESTED_CARD_RAIL_INDENT_PX, NESTED_CARD_RAIL_OVERHEAD_PX, NESTED_CARD_RAIL_WIDTH,
    NestedCardWidthTree, TextMeasurer, UniversalCardSpec, WrappedPillsSpec,
    child_nested_avail_width, compute_nested_card_outer_width, nested_card_rail_overhead,
    resolve_nested_tree_outer_widths,
};

use crate::theme::{AppPalette, EguiTextMeasurer, contrast_text_on_highlight};

fn card_pointer_consumed_id() -> Id {
    Id::unique("scry_egui_card_pointer_consumed")
}

fn card_middle_press_consumed_id() -> Id {
    Id::unique("scry_egui_card_middle_press_consumed")
}

fn card_middle_reserved_autoscroll_id() -> Id {
    Id::unique("scry_egui_card_middle_reserved_autoscroll")
}

fn hscroll_media_regions_id() -> Id {
    Id::unique("scry_egui_hscroll_media_regions")
}

fn active_hscroll_step_id() -> Id {
    Id::unique("scry_egui_active_hscroll_step")
}

/// Resets per-frame card click/middle-press consumption flags on `ctx`.
pub fn reset_card_interaction_flags(ctx: &egui::Context) {
    let pid = card_pointer_consumed_id();
    let mid = card_middle_press_consumed_id();
    let aid = card_middle_reserved_autoscroll_id();
    let rid = hscroll_media_regions_id();
    let sid = active_hscroll_step_id();
    ctx.data_mut(|d| {
        d.insert_temp(pid, false);
        d.insert_temp(mid, false);
        d.insert_temp(aid, false);
        d.insert_temp(rid, Vec::<(u64, Rect)>::new());
        d.remove_temp::<(u64, f32)>(sid);
    });
}

/// Marks middle-mouse interaction over a `1:1` full-resolution media region as reserved for
/// enclosing [`crate::virtual_stream::MiddleClickAutoScroll`] so outer cards with
/// `sense_middle_click(true)` yield without consuming middle-press from auto-scroll.
pub fn mark_middle_reserved_for_autoscroll(ctx: &egui::Context) {
    let aid = card_middle_reserved_autoscroll_id();
    ctx.data_mut(|d| d.insert_temp(aid, true));
}

/// Returns `true` if a `1:1` full-resolution media widget reserved middle-mouse for auto-scroll on this frame.
pub fn was_middle_reserved_for_autoscroll(ctx: &egui::Context) -> bool {
    let aid = card_middle_reserved_autoscroll_id();
    ctx.data(|d| d.get_temp::<bool>(aid).unwrap_or(false))
}

pub(crate) fn register_hscroll_media_region(ctx: &egui::Context, id_hash: u64, rect: Rect) {
    let rid = hscroll_media_regions_id();
    ctx.data_mut(|d| {
        let mut regions = d.get_temp::<Vec<(u64, Rect)>>(rid).unwrap_or_default();
        regions.push((id_hash, rect));
        d.insert_temp(rid, regions);
    });
}

pub(crate) fn find_hscroll_media_at_pos(ctx: &egui::Context, pos: Pos2) -> Option<u64> {
    let rid = hscroll_media_regions_id();
    ctx.data(|d| {
        d.get_temp::<Vec<(u64, Rect)>>(rid).and_then(|regions| {
            regions
                .into_iter()
                .rev()
                .find_map(|(id_hash, rect)| rect.contains(pos).then_some(id_hash))
        })
    })
}

pub(crate) fn set_active_hscroll_step(ctx: &egui::Context, id_hash: u64, dx: f32) {
    let sid = active_hscroll_step_id();
    ctx.data_mut(|d| d.insert_temp(sid, (id_hash, dx)));
}

pub(crate) fn active_hscroll_step_for(ctx: &egui::Context, id_hash: u64) -> Option<f32> {
    let sid = active_hscroll_step_id();
    ctx.data(|d| {
        d.get_temp::<(u64, f32)>(sid)
            .and_then(|(hid, dx)| (hid == id_hash).then_some(dx))
    })
}

/// Marks the primary/secondary/middle pointer click on the current frame as consumed by an inner
/// button, pill, media element, or nested child card so outer cards do not double-fire.
pub fn mark_card_pointer_consumed(ctx: &egui::Context) {
    let pid = card_pointer_consumed_id();
    ctx.data_mut(|d| d.insert_temp(pid, true));
}

/// Returns `true` if an inner widget or nested child card already consumed pointer click on this frame.
pub fn was_card_pointer_consumed(ctx: &egui::Context) -> bool {
    let pid = card_pointer_consumed_id();
    ctx.data(|d| d.get_temp::<bool>(pid).unwrap_or(false))
}

/// Marks middle-mouse press/click as consumed by a background-open action on this frame so
/// enclosing stream middle-click auto-scroll yields cleanly.
pub fn mark_middle_press_consumed(ctx: &egui::Context) {
    let mid = card_middle_press_consumed_id();
    ctx.data_mut(|d| d.insert_temp(mid, true));
}

/// Returns `true` if a child widget or card consumed middle-mouse press/click on this frame.
pub fn was_middle_press_consumed(ctx: &egui::Context) -> bool {
    let mid = card_middle_press_consumed_id();
    ctx.data(|d| d.get_temp::<bool>(mid).unwrap_or(false))
}

/// Converts a toolkit-free [`CardPadding`] into an [`egui::Margin`].
pub fn card_padding_to_margin(padding: CardPadding) -> Margin {
    Margin {
        top: padding.top.round().clamp(-128.0, 127.0) as i8,
        right: padding.right.round().clamp(-128.0, 127.0) as i8,
        bottom: padding.bottom.round().clamp(-128.0, 127.0) as i8,
        left: padding.left.round().clamp(-128.0, 127.0) as i8,
    }
}

/// Horizontal spacing between adjacent header items in [`UniversalCard::show`] and
/// [`compute_egui_card_width`].
const EGUI_HEADER_ITEM_SPACING: f32 = 6.0;
/// Minimum header row width at which `horizontal_wrapped` switches to `TextWrapMode::Extend` so
/// multi-item headers (`☐`, author, handle, badges) wrap cleanly *between* widgets without
/// `egui`'s `first_row_indent` galley rect overlapping preceding items. Long single-label headers
/// (e.g. nested reply status cards) opt into `Label::new(...).wrap()`, and `header_left` is
/// additionally clipped to `left_max_rect` so it can never paint over `header_right`.
const EGUI_HEADER_EXTEND_MIN_WIDTH: f32 = 200.0;

/// Outer pixel budget reserved by [`compute_egui_card_width`] on top of toolkit-free
/// [`scry_core::compute_universal_card_width_with_spacing`] to cover `egui::Frame` border strokes
/// (`2.0 * 2.0 = 4.0`px on focused / `(You)` / matched cards) plus fractional multi-widget
/// cursor rounding across `horizontal_wrapped` header items.
const EGUI_CARD_BORDER_SLACK: f32 = 6.0;

/// Computes the exact natural outer pixel width for a [`UniversalCard`] under [`CardWidthMode::Tight`]
/// using `egui`'s font layout shaper.
pub fn compute_egui_card_width(
    ctx: &egui::Context,
    spec: &UniversalCardSpec<'_>,
    avail_stream_w: f32,
    max_card_width: f32,
) -> f32 {
    let measurer = EguiTextMeasurer(ctx);
    let inner_budget_avail = (avail_stream_w - EGUI_CARD_BORDER_SLACK).max(160.0);
    let adj_max = if max_card_width > 0.0 {
        (max_card_width - EGUI_CARD_BORDER_SLACK).max(160.0)
    } else {
        0.0
    };
    let core_w = scry_core::compute_universal_card_width_with_spacing(
        spec,
        inner_budget_avail,
        adj_max,
        EGUI_HEADER_ITEM_SPACING,
        Some(&measurer),
    );
    (core_w + EGUI_CARD_BORDER_SLACK).min(avail_stream_w.max(160.0))
}

/// Computes `(CardOuterWidth, outer_width_px, outer_height_px)` for a [`UniversalCard`] from its
/// [`UniversalCardSpec`], using exact `egui` font shaping when `exact_shaping == true`.
#[allow(clippy::too_many_arguments)]
pub fn compute_egui_card_geometry(
    ctx: &egui::Context,
    spec: &UniversalCardSpec<'_>,
    mode: CardWidthMode,
    max_card_width: f32,
    viewport_width: f32,
    viewport_height: f32,
    horizontal_stream_padding: f32,
    exact_shaping: bool,
) -> (CardOuterWidth, f32, f32) {
    let measurer = EguiTextMeasurer(ctx);
    scry_core::compute_universal_card_geometry(
        spec,
        mode,
        max_card_width,
        viewport_width,
        viewport_height,
        horizontal_stream_padding,
        exact_shaping,
        Some(&measurer),
    )
}

/// Resolves the target outer pixel width for a [`UniversalCard`] inside `avail_stream_w`.
pub fn resolve_card_outer_width(
    ctx: &egui::Context,
    spec: Option<&UniversalCardSpec<'_>>,
    mode: CardWidthMode,
    max_card_width: f32,
    avail_stream_w: f32,
) -> f32 {
    let avail = avail_stream_w.max(160.0);
    match mode {
        CardWidthMode::Expand => avail,
        CardWidthMode::Fixed => {
            if max_card_width > 0.0 {
                avail.min(max_card_width.max(200.0))
            } else {
                avail
            }
        }
        CardWidthMode::Tight => {
            if let Some(s) = spec {
                compute_egui_card_width(ctx, s, avail, max_card_width).min(avail)
            } else if max_card_width > 0.0 {
                avail.min(max_card_width.max(200.0))
            } else {
                avail
            }
        }
    }
}

/// Marks `ctx` card pointer interaction as consumed whenever an inner button/pill `resp` is
/// pressed, released, or clicked so enclosing [`UniversalCard`]s do not double-fire card focus.
pub fn note_inner_response_consumption(ctx: &egui::Context, resp: &egui::Response) {
    if resp.clicked() || resp.secondary_clicked() {
        mark_card_pointer_consumed(ctx);
    }
    if resp.hovered()
        && ctx.input(|i| {
            i.pointer.button_pressed(PointerButton::Primary)
                || i.pointer.button_released(PointerButton::Primary)
                || i.pointer.button_pressed(PointerButton::Secondary)
                || i.pointer.button_released(PointerButton::Secondary)
        })
    {
        mark_card_pointer_consumed(ctx);
    }
}

/// Renders an inline non-selectable pill badge with exact glyph + padding bounds so it
/// participates natively in `ui.horizontal_wrapped` without inflating row height.
#[allow(clippy::too_many_arguments)]
pub fn universal_card_colored_pill(
    ui: &mut Ui,
    label: &str,
    font_size: f32,
    pad: Vec2,
    corner_radius: u8,
    fill: Color32,
    stroke: Stroke,
    fg: Color32,
) -> egui::Response {
    let galley = ui.fonts_mut(|f| {
        f.layout_no_wrap(
            label.to_string(),
            egui::FontId::proportional(font_size.max(8.0)),
            fg,
        )
    });
    let desired_size = (galley.size() + pad * 2.0).ceil();
    let (pill_rect, resp) = ui.allocate_exact_size(desired_size, Sense::hover());
    if ui.is_rect_visible(pill_rect) {
        ui.painter().rect(
            pill_rect,
            CornerRadius::same(corner_radius),
            fill,
            stroke,
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(pill_rect.min + pad, galley, fg);
    }
    resp
}

/// Renders a standard themed pill badge inside a [`UniversalCard`] header.
pub fn universal_card_pill(ui: &mut Ui, label: &str, palette: &AppPalette) {
    universal_card_pill_scaled(ui, label, 1.0, palette);
}

/// Renders a font-scaled themed pill badge inside a [`UniversalCard`] header.
pub fn universal_card_pill_scaled(
    ui: &mut Ui,
    label: &str,
    font_scale: f32,
    palette: &AppPalette,
) {
    let p = *palette;
    let sz = scry_core::scaled_font_pt(11.0, font_scale);
    let _ = universal_card_colored_pill(
        ui,
        label,
        sz,
        egui::vec2(5.0, 1.0),
        4,
        p.bg_card_alt,
        Stroke::new(1.0, p.border_subtle),
        p.text_primary,
    );
}

/// Renders a compact clickable badge pill inside a [`UniversalCard`] header.
pub fn universal_card_clickable_pill(
    ui: &mut Ui,
    label: &str,
    palette: &AppPalette,
) -> egui::Response {
    universal_card_clickable_pill_scaled(ui, label, 1.0, palette)
}

/// Renders a scaled compact clickable badge pill with a leading [`scry_core::IconId`] SVG icon
/// inside a [`UniversalCard`] header.
pub fn universal_card_clickable_icon_pill_scaled(
    ui: &mut Ui,
    id: scry_core::IconId,
    label: &str,
    font_scale: f32,
    palette: &AppPalette,
) -> egui::Response {
    let p = *palette;
    let sz = scry_core::scaled_font_pt(11.0, font_scale);
    let style = crate::icons::IconButtonStyle {
        fill: p.bg_card_alt,
        hover_fill: p.bg_card_hover,
        stroke: Stroke::new(1.0, p.border_subtle),
        hover_stroke: Stroke::new(1.0, p.accent),
        fg: p.text_secondary,
        hover_fg: p.accent,
        pad: egui::vec2(6.0, 2.0),
        corner_radius: 4,
    };
    let resp = crate::icons::egui_compact_icon_label_pill(ui, id, label, sz, &style);
    note_inner_response_consumption(ui.ctx(), &resp);
    resp
}

/// Renders a scaled compact clickable badge pill inside a [`UniversalCard`] header.
pub fn universal_card_clickable_pill_scaled(
    ui: &mut Ui,
    label: &str,
    font_scale: f32,
    palette: &AppPalette,
) -> egui::Response {
    let p = *palette;
    let sz = scry_core::scaled_font_pt(11.0, font_scale);
    let prev_widgets = ui.visuals().widgets.clone();
    let prev_pad = ui.spacing().button_padding;
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = p.bg_card_alt;
        w.inactive.bg_fill = p.bg_card_alt;
        w.inactive.bg_stroke = Stroke::new(1.0, p.border_subtle);
        w.inactive.fg_stroke.color = p.text_secondary;
        w.hovered.weak_bg_fill = p.bg_card_hover;
        w.hovered.bg_fill = p.bg_card_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
        w.hovered.fg_stroke.color = p.accent;
        w.hovered.expansion = 0.0;
        w.active.weak_bg_fill = p.bg_card_hover;
        w.active.bg_fill = p.bg_card_hover;
        w.active.bg_stroke = Stroke::new(1.0, p.accent);
        w.active.fg_stroke.color = p.accent;
        w.active.expansion = 0.0;
    }
    ui.spacing_mut().button_padding = egui::vec2(5.0, 1.0);
    let btn = egui::Button::new(RichText::new(label).size(sz))
        .small()
        .corner_radius(CornerRadius::same(4));
    let resp = ui.add(btn);
    ui.visuals_mut().widgets = prev_widgets;
    ui.spacing_mut().button_padding = prev_pad;
    note_inner_response_consumption(ui.ctx(), &resp);
    resp
}

/// Renders a compact right-aligned action button (such as `"Open →"`) inside a [`UniversalCard`] header.
pub fn universal_card_action_button(
    ui: &mut Ui,
    label: &str,
    enabled: bool,
    palette: &AppPalette,
) -> egui::Response {
    universal_card_action_button_scaled(ui, label, 1.0, enabled, palette)
}

/// Renders a font-scaled compact right-aligned action button inside a [`UniversalCard`] header.
pub fn universal_card_action_button_scaled(
    ui: &mut Ui,
    label: &str,
    font_scale: f32,
    enabled: bool,
    palette: &AppPalette,
) -> egui::Response {
    let p = *palette;
    let sz = scry_core::scaled_font_pt(12.0, font_scale);
    let prev_widgets = ui.visuals().widgets.clone();
    let prev_pad = ui.spacing().button_padding;
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = p.bg_input;
        w.inactive.bg_fill = p.bg_input;
        w.inactive.bg_stroke = Stroke::new(1.0, p.border_color);
        w.inactive.fg_stroke.color = if enabled { p.text_primary } else { p.text_muted };
        w.hovered.weak_bg_fill = p.bg_card_hover;
        w.hovered.bg_fill = p.bg_card_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
        w.hovered.fg_stroke.color = p.accent;
        w.hovered.expansion = 0.0;
        w.active.weak_bg_fill = p.bg_card_hover;
        w.active.bg_fill = p.bg_card_hover;
        w.active.bg_stroke = Stroke::new(1.0, p.accent);
        w.active.fg_stroke.color = p.accent;
        w.active.expansion = 0.0;
    }
    ui.spacing_mut().button_padding = egui::vec2(7.0, 2.0);
    let btn = egui::Button::new(RichText::new(label).size(sz))
        .small()
        .corner_radius(CornerRadius::same(4));
    let resp = ui.add_enabled(enabled, btn);
    ui.visuals_mut().widgets = prev_widgets;
    ui.spacing_mut().button_padding = prev_pad;
    note_inner_response_consumption(ui.ctx(), &resp);
    resp
}

fn checkbox_drag_paint_slot_id() -> Id {
    Id::unique("scry_egui_checkbox_drag_paint_target")
}

/// Renders a borderless root-card selection checkbox (`☐` / `✓`) with expanded touch/mouse hit
/// padding, hover/selected background fill, immediate mouse-down toggling, and click-and-drag
/// paint selection across multiple cards. Returns `true` if `is_selected` should be toggled on
/// this frame.
pub fn universal_card_select_checkbox_toggled(
    ui: &mut Ui,
    is_selected: bool,
    font_size: f32,
    corner_radius: u8,
    palette: &AppPalette,
) -> bool {
    let p = *palette;
    let font_id = egui::FontId::proportional(font_size.max(8.0));
    let fixed_text_size = ui.fonts_mut(|f| {
        let g_box = f.layout_no_wrap("☐".to_string(), font_id.clone(), p.text_secondary);
        let g_chk = f.layout_no_wrap("✓".to_string(), font_id.clone(), p.text_secondary);
        g_box.size().max(g_chk.size())
    });
    let pad_px = (2.0 * (font_size / 11.0)).round().max(1.0);
    let pad = egui::vec2(pad_px, pad_px);
    let desired_size = (fixed_text_size + pad * 2.0).ceil();
    let (chk_rect, resp) = ui.allocate_exact_size(desired_size, Sense::click());
    let hit_rect = chk_rect.expand2(egui::vec2(3.0, 3.0));

    let ctx = ui.ctx();
    let drag_slot = checkbox_drag_paint_slot_id();
    let (primary_pressed, primary_down, pointer_pos) = ctx.input(|i| {
        (
            i.pointer.button_pressed(PointerButton::Primary),
            i.pointer.button_down(PointerButton::Primary),
            i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()),
        )
    });
    if !primary_down {
        ctx.data_mut(|d| d.remove_temp::<bool>(drag_slot));
    }

    let pointer_in_hit = resp.hovered()
        || (ui.is_rect_visible(chk_rect) && pointer_pos.is_some_and(|pt| hit_rect.contains(pt)));
    let mut toggled = false;

    if pointer_in_hit {
        ctx.set_cursor_icon(CursorIcon::PointingHand);
        if primary_pressed {
            let target_selected = !is_selected;
            ctx.data_mut(|d| d.insert_temp(drag_slot, target_selected));
            mark_card_pointer_consumed(ctx);
            toggled = true;
        } else if primary_down
            && let Some(target_selected) = ctx.data(|d| d.get_temp::<bool>(drag_slot))
        {
            mark_card_pointer_consumed(ctx);
            if is_selected != target_selected {
                toggled = true;
            }
        } else if ctx.input(|i| {
            i.pointer.button_released(PointerButton::Primary)
                || i.pointer.button_pressed(PointerButton::Secondary)
                || i.pointer.button_released(PointerButton::Secondary)
        }) {
            mark_card_pointer_consumed(ctx);
        }
    }
    if resp.secondary_clicked() {
        mark_card_pointer_consumed(ctx);
    }

    if ui.is_rect_visible(chk_rect) {
        let fill = if is_selected {
            if pointer_in_hit {
                p.accent_hover
            } else {
                p.accent
            }
        } else if pointer_in_hit {
            p.bg_card_hover
        } else {
            egui::Color32::TRANSPARENT
        };
        let chk_fg = if is_selected {
            crate::theme::contrast_text_on_color(&p, fill)
        } else if pointer_in_hit {
            p.text_primary
        } else {
            p.text_secondary
        };
        let glyph = if is_selected { "✓" } else { "☐" };
        let galley = ui.fonts_mut(|f| f.layout_no_wrap(glyph.to_string(), font_id, chk_fg));
        if fill != egui::Color32::TRANSPARENT {
            ui.painter().rect_filled(
                chk_rect,
                CornerRadius::same(corner_radius),
                fill,
            );
        }
        let text_pos = chk_rect.center() - galley.size() * 0.5;
        ui.painter().galley(text_pos, galley, chk_fg);
    }
    toggled
}

/// Result of rendering a height-capped collapsible body inside [`UniversalCard`].
#[derive(Debug, Clone, Copy)]
pub struct CollapsibleBodyResponse {
    pub toggle_clicked: bool,
    pub overflows: bool,
    pub full_height: f32,
    pub visible_height: f32,
}

/// Renders `add_body` inside a height-capped collapsible container, clipping overflow beyond
/// `max_height` when `!is_expanded` and displaying a themed expand/collapse toggle button.
#[allow(clippy::too_many_arguments)]
pub fn show_collapsible_body(
    ui: &mut Ui,
    id: Id,
    max_height: f32,
    is_expanded: bool,
    labels: (&str, &str),
    palette: &AppPalette,
    font_scale: f32,
    add_body: impl FnOnce(&mut Ui),
) -> CollapsibleBodyResponse {
    let p = *palette;
    let avail_w = ui.available_width().max(1.0);
    let top_left: Pos2 = ui.cursor().min;
    let unbounded_rect = Rect::from_min_size(top_left, Vec2::new(avail_w, 100_000.0));

    let mut body_ui = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(unbounded_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    if !is_expanded && max_height.is_finite() && max_height > 0.0 {
        let cap_rect = Rect::from_min_size(top_left, Vec2::new(avail_w, max_height));
        body_ui.set_clip_rect(ui.clip_rect().intersect(cap_rect));
    }
    add_body(&mut body_ui);

    let full_height = (body_ui.min_rect().max.y - top_left.y).max(0.0);
    let overflows = max_height.is_finite() && max_height > 0.0 && full_height > max_height + 0.5;
    let visible_height = if overflows && !is_expanded {
        max_height
    } else {
        full_height
    };

    ui.allocate_exact_size(Vec2::new(avail_w, visible_height), Sense::hover());

    let mut toggle_clicked = false;
    if overflows {
        ui.add_space(4.0);
        let btn_label = if is_expanded { labels.1 } else { labels.0 };
        let scale = font_scale.clamp(0.5, 3.0);
        let prev_widgets = ui.visuals().widgets.clone();
        {
            let w = &mut ui.visuals_mut().widgets;
            w.inactive.weak_bg_fill = p.bg_input;
            w.inactive.bg_fill = p.bg_input;
            w.inactive.bg_stroke = Stroke::new(1.0, p.border_color);
            w.inactive.fg_stroke.color = p.accent;
            w.hovered.weak_bg_fill = p.bg_card_hover;
            w.hovered.bg_fill = p.bg_card_hover;
            w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
            w.hovered.fg_stroke.color = p.accent;
            w.hovered.expansion = 0.0;
            w.active.weak_bg_fill = p.bg_card_hover;
            w.active.bg_fill = p.bg_card_hover;
            w.active.bg_stroke = Stroke::new(1.0, p.accent);
            w.active.fg_stroke.color = p.accent;
            w.active.expansion = 0.0;
        }
        let resp = ui.add(
            egui::Button::new(RichText::new(btn_label).size((11.0 * scale).round()))
                .corner_radius(CornerRadius::same(4)),
        );
        ui.visuals_mut().widgets = prev_widgets;
        note_inner_response_consumption(ui.ctx(), &resp);
        if resp.clicked() {
            toggle_clicked = true;
        }
    }

    CollapsibleBodyResponse {
        toggle_clicked,
        overflows,
        full_height,
        visible_height,
    }
}

/// Immediate-mode layout & interaction result returned by [`UniversalCard::show`].
#[derive(Debug, Clone)]
pub struct UniversalCardResponse {
    pub card_rect: Rect,
    pub body_rect: Rect,
    pub media_rect: Option<Rect>,
    pub media_slot_rects: Vec<Rect>,
    pub attachment_clicked: Option<usize>,
    pub clicked: bool,
    pub selection_toggled: bool,
    pub middle_clicked: bool,
    pub secondary_clicked: bool,
    pub body_toggle_clicked: bool,
    pub stub_toggle_clicked: bool,
}

type UiSlot<'a> = Box<dyn FnOnce(&mut Ui) + 'a>;

struct EguiMediaItem<'a> {
    should_push_down: bool,
    is_active: bool,
    render: UiSlot<'a>,
}

enum CardBodySlot<'a> {
    None,
    Plain(UiSlot<'a>),
    Collapsible {
        id: Id,
        max_height: f32,
        is_expanded: bool,
        labels: (&'a str, &'a str),
        render: UiSlot<'a>,
    },
}

/// Idiomatic `egui` structured card builder supporting [`CardWidthMode`] (`Tight` via
/// [`scry_core::compute_universal_card_width`], `Fixed`, `Expand`), alternating `egui::Frame`
/// backgrounds, semantic focus/match/unread/highlight borders, header badges & right actions,
/// left-or-pushed-down media, collapsible tall bodies, and recursive nested child cards.
pub struct UniversalCard<'a> {
    idx: usize,
    palette: AppPalette,
    card_id: Option<Id>,
    width_mode: CardWidthMode,
    max_card_width: f32,
    spec: Option<&'a UniversalCardSpec<'a>>,
    explicit_outer_width: Option<f32>,
    padding: CardPadding,
    is_compact: bool,
    pointer_cursor: bool,
    font_scale: f32,
    is_focused: bool,
    is_matched: bool,
    for_screenshot: bool,
    semantic_border: Option<(Color32, f32)>,
    background_override: Option<Color32>,
    selected: Option<bool>,
    collapsed_stub_label: Option<String>,
    expanded_filter_stub_active: bool,
    sense_click: bool,
    sense_middle_click: bool,
    header_left: Option<UiSlot<'a>>,
    header_right: Option<UiSlot<'a>>,
    sub_headers: Vec<UiSlot<'a>>,
    media_items: Vec<EguiMediaItem<'a>>,
    media_after_body: Option<UiSlot<'a>>,
    heading: Option<(String, Option<Color32>)>,
    pills_row: Option<UiSlot<'a>>,
    body: CardBodySlot<'a>,
    footer: Option<UiSlot<'a>>,
    extra_children: Option<UiSlot<'a>>,
}

impl<'a> UniversalCard<'a> {
    pub fn new(idx: usize, palette: &AppPalette) -> Self {
        Self {
            idx,
            palette: *palette,
            card_id: None,
            width_mode: CardWidthMode::Expand,
            max_card_width: 0.0,
            spec: None,
            explicit_outer_width: None,
            padding: CardPadding {
                top: 10.0,
                right: 14.0,
                bottom: 10.0,
                left: 14.0,
            },
            is_compact: false,
            pointer_cursor: false,
            font_scale: 1.0,
            is_focused: false,
            is_matched: false,
            for_screenshot: false,
            semantic_border: None,
            background_override: None,
            selected: None,
            collapsed_stub_label: None,
            expanded_filter_stub_active: false,
            sense_click: false,
            sense_middle_click: false,
            header_left: None,
            header_right: None,
            sub_headers: Vec::new(),
            media_items: Vec::new(),
            media_after_body: None,
            heading: None,
            pills_row: None,
            body: CardBodySlot::None,
            footer: None,
            extra_children: None,
        }
    }

    pub fn id(mut self, id: Id) -> Self {
        self.card_id = Some(id);
        self
    }

    pub fn width_mode(
        mut self,
        mode: CardWidthMode,
        max_card_width: f32,
        spec: Option<&'a UniversalCardSpec<'a>>,
    ) -> Self {
        self.width_mode = mode;
        self.max_card_width = max_card_width;
        self.spec = spec;
        self
    }

    pub fn outer_width(mut self, width: Option<f32>) -> Self {
        self.explicit_outer_width = width;
        self
    }

    pub fn padding(mut self, padding: impl Into<CardPadding>) -> Self {
        self.padding = padding.into();
        self
    }

    pub fn compact(mut self, is_compact: bool) -> Self {
        self.is_compact = is_compact;
        if is_compact {
            self.pointer_cursor = true;
            self.padding = CardPadding {
                top: 8.0,
                right: 10.0,
                bottom: 8.0,
                left: 10.0,
            };
        }
        self
    }

    pub fn pointer_cursor(mut self, pointer: bool) -> Self {
        self.pointer_cursor = pointer;
        self
    }

    pub fn font_scale(mut self, font_scale: f32) -> Self {
        self.font_scale = font_scale.clamp(0.5, 3.0);
        self
    }

    pub fn focused(mut self, is_focused: bool) -> Self {
        self.is_focused = is_focused;
        self
    }

    pub fn matched(mut self, is_matched: bool) -> Self {
        self.is_matched = is_matched;
        self
    }

    pub fn for_screenshot(mut self, for_screenshot: bool) -> Self {
        self.for_screenshot = for_screenshot;
        self
    }

    pub fn semantic_border(mut self, border: Option<(Color32, f32)>) -> Self {
        self.semantic_border = border;
        self
    }

    pub fn background_override(mut self, bg: Option<Color32>) -> Self {
        self.background_override = bg;
        self
    }

    pub fn selectable(mut self, is_selected: bool) -> Self {
        self.selected = Some(is_selected);
        self.sense_click = true;
        self
    }

    pub fn selectable_maybe(mut self, is_selected: Option<bool>) -> Self {
        self.selected = is_selected;
        if is_selected.is_some() {
            self.sense_click = true;
        }
        self
    }

    /// Configures this [`UniversalCard`] as a compact single-row collapsed filter stub
    /// (`Filtered … — activate to expand` with `IconId::VolumeXmark`). Sets `resp.stub_toggle_clicked = true` when either
    /// the card or its `"Expand"` pill is clicked.
    pub fn collapsed_stub(mut self, stub: CollapsedCardStubSpec<'_>) -> Self {
        self.is_compact = true;
        self.padding.top = 6.0;
        self.padding.bottom = 6.0;
        self.sense_click = true;
        self.collapsed_stub_label = Some(stub.format_label());
        self.header_left = None;
        self.header_right = None;
        self.sub_headers.clear();
        self.media_items.clear();
        self.media_after_body = None;
        self.heading = None;
        self.pills_row = None;
        self.body = CardBodySlot::None;
        self.footer = None;
        self.extra_children = None;
        self
    }

    /// Displays a compact `IconId::VolumeXmark` + `"Collapse"` header pill when `active` is `true` so a card expanded
    /// from a filter stub can be re-collapsed inline (`resp.stub_toggle_clicked == true`).
    pub fn expanded_filter_stub(mut self, active: bool) -> Self {
        self.expanded_filter_stub_active = active;
        self
    }

    pub fn sense_click(mut self, enabled: bool) -> Self {
        self.sense_click = enabled;
        self
    }

    pub fn sense_middle_click(mut self, enabled: bool) -> Self {
        self.sense_middle_click = enabled;
        self
    }

    pub fn header_left(mut self, f: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.header_left = Some(Box::new(f));
        self
    }

    pub fn header_right(mut self, f: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.header_right = Some(Box::new(f));
        self
    }

    pub fn push_sub_header(mut self, f: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.sub_headers.push(Box::new(f));
        self
    }

    pub fn media(mut self, should_push_down: bool, f: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.media_items.clear();
        self.media_items.push(EguiMediaItem {
            should_push_down,
            is_active: false,
            render: Box::new(f),
        });
        self
    }

    pub fn push_media_item(
        mut self,
        should_push_down: bool,
        is_active: bool,
        f: impl FnOnce(&mut Ui) + 'a,
    ) -> Self {
        self.media_items.push(EguiMediaItem {
            should_push_down,
            is_active,
            render: Box::new(f),
        });
        self
    }

    pub fn media_after_body(mut self, f: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.media_after_body = Some(Box::new(f));
        self
    }

    pub fn heading(mut self, title: impl Into<String>, color_override: Option<Color32>) -> Self {
        self.heading = Some((title.into(), color_override));
        self
    }

    pub fn pills_row(mut self, f: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.pills_row = Some(Box::new(f));
        self
    }

    pub fn body(mut self, f: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.body = CardBodySlot::Plain(Box::new(f));
        self
    }

    pub fn collapsible_body(
        self,
        id: Id,
        max_height: f32,
        is_expanded: bool,
        f: impl FnOnce(&mut Ui) + 'a,
    ) -> Self {
        self.collapsible_body_with_labels(
            id,
            max_height,
            is_expanded,
            (
                DEFAULT_COLLAPSIBLE_EXPAND_LABEL,
                DEFAULT_COLLAPSIBLE_COLLAPSE_LABEL,
            ),
            f,
        )
    }

    pub fn collapsible_body_with_labels(
        mut self,
        id: Id,
        max_height: f32,
        is_expanded: bool,
        labels: (&'a str, &'a str),
        f: impl FnOnce(&mut Ui) + 'a,
    ) -> Self {
        self.body = CardBodySlot::Collapsible {
            id,
            max_height,
            is_expanded,
            labels,
            render: Box::new(f),
        };
        self
    }

    pub fn footer(mut self, f: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.footer = Some(Box::new(f));
        self
    }

    pub fn extra_children(mut self, f: impl FnOnce(&mut Ui) + 'a) -> Self {
        self.extra_children = Some(Box::new(f));
        self
    }

    pub fn show(self, ui: &mut Ui) -> UniversalCardResponse {
        let p = self.palette;
        let is_compact = self.is_compact;
        let scale = self.font_scale;
        let s_sub = ((if is_compact { 13.0 } else { 15.0 }) * scale).round();
        let base_row_h = ((if is_compact { 14.0 } else { 16.0 }) * scale).round();
        let header_body_gap = if is_compact { 4.0 } else { 6.0 };
        let col_gap = if is_compact { 10.0 } else { 12.0 };
        let right_spacing = if is_compact { 3.0 } else { 5.0 };

        let avail_stream_w = ui.available_width().max(160.0);
        let target_outer_w = self
            .explicit_outer_width
            .unwrap_or_else(|| {
                let eff_max_card_width = if !self.for_screenshot
                    && matches!(self.width_mode, CardWidthMode::Tight)
                    && self.spec.is_some_and(UniversalCardSpec::has_expanded_media)
                {
                    0.0
                } else {
                    self.max_card_width
                };
                resolve_card_outer_width(
                    ui.ctx(),
                    self.spec,
                    self.width_mode,
                    eff_max_card_width,
                    avail_stream_w,
                )
            })
            .clamp(120.0, avail_stream_w);

        let margin = card_padding_to_margin(self.padding);
        let h_pad = f32::from(margin.left) + f32::from(margin.right);

        let bg = self.background_override.unwrap_or(if self.idx.is_multiple_of(2) {
            p.bg_card
        } else {
            p.bg_card_alt
        });

        let show_focus = self.is_focused && !self.for_screenshot;
        let show_match = self.is_matched && !self.for_screenshot;
        let selectable_state = if self.for_screenshot {
            None
        } else {
            self.selected
        };
        let is_selected_card = selectable_state.unwrap_or(false);
        let (border_color, border_width) = if show_focus {
            (p.accent, 2.0)
        } else if show_match {
            (p.match_highlight, 2.0)
        } else if let Some((sem_col, sem_w)) = self.semantic_border {
            (sem_col, sem_w)
        } else if is_selected_card {
            (p.accent, 1.5)
        } else {
            (p.border_color, 1.0)
        };
        let target_inner_w = (target_outer_w - h_pad - 2.0).max(80.0);
        let radius = CornerRadius::same(if is_compact { 4 } else { 6 });
        let custom_border = (border_width - 1.0).abs() > 0.01;
        let frame_border_color = if custom_border {
            Color32::TRANSPARENT
        } else {
            border_color
        };

        let mut prepared = Frame::NONE
            .fill(bg)
            .stroke(Stroke::new(1.0, frame_border_color))
            .corner_radius(radius)
            .inner_margin(margin)
            .begin(ui);

        let mut media_rect: Option<Rect> = None;
        let mut after_body_media_rect: Option<Rect> = None;
        let mut media_slot_rects: Vec<(usize, Rect)> = Vec::new();
        let mut body_toggle_clicked = false;
        let mut stub_toggle_clicked = false;
        let mut selection_toggled = false;
        let mut body_content_bottom_y: Option<f32> = None;
        let for_screenshot = self.for_screenshot;
        let collapsed_stub_label = self.collapsed_stub_label;
        let is_collapsed_stub = collapsed_stub_label.is_some();
        let show_expanded_stub_pill = self.expanded_filter_stub_active && !for_screenshot;
        let stub_btn_clicked = std::cell::Cell::new(false);

        let header_left_fn: Option<UiSlot<'_>> = if let Some(stub_lbl) = collapsed_stub_label {
            Some(Box::new(move |ui: &mut Ui| {
                let sz = (12.0 * scale).round();
                crate::icons::egui_icon_label(
                    ui,
                    scry_core::IconId::VolumeXmark,
                    sz,
                    p.text_muted,
                    &stub_lbl,
                    sz,
                    p.text_muted,
                );
            }))
        } else {
            self.header_left
        };
        let stub_btn_ref = &stub_btn_clicked;
        let header_right_fn: Option<UiSlot<'_>> = if is_collapsed_stub && !for_screenshot {
            Some(Box::new(move |ui: &mut Ui| {
                if universal_card_clickable_pill_scaled(
                    ui,
                    DEFAULT_COLLAPSED_STUB_EXPAND_LABEL,
                    scale,
                    &p,
                )
                .clicked()
                {
                    stub_btn_ref.set(true);
                }
            }))
        } else {
            self.header_right
        };
        let sub_headers = self.sub_headers;
        let mut heading = self.heading;
        let mut pills_row = self.pills_row;
        let mut body_slot = self.body;
        let mut media_after_body = self.media_after_body;
        let mut footer = self.footer;
        let media_items = self.media_items;
        let extra_children = self.extra_children;
        let had_extra_children = extra_children.is_some();

        {
            let root_cui = &mut prepared.content_ui;
            root_cui.set_min_width(target_inner_w);
            root_cui.set_max_width(target_inner_w);
            root_cui.spacing_mut().item_spacing.y = 0.0;
            root_cui.vertical(|cui| {
                cui.set_min_width(target_inner_w);
                cui.set_max_width(target_inner_w);
                cui.spacing_mut().item_spacing.y = 0.0;

                let body_top = cui.cursor().min;

                let has_header = selectable_state.is_some()
                    || header_left_fn.is_some()
                    || header_right_fn.is_some()
                    || show_expanded_stub_pill
                    || show_match;
                if has_header {
                    let mut render_left_and_match =
                        |ui: &mut Ui, left_fn: Option<UiSlot<'_>>, min_row_h: f32| {
                            ui.spacing_mut().interact_size =
                                Vec2::new(0.0, min_row_h.max(base_row_h));
                            let row_w = ui.available_width();
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing =
                                    egui::vec2(EGUI_HEADER_ITEM_SPACING, 2.0);
                                if row_w >= EGUI_HEADER_EXTEND_MIN_WIDTH {
                                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                                }
                                if let Some(is_sel) = selectable_state
                                    && universal_card_select_checkbox_toggled(
                                        ui,
                                        is_sel,
                                        (11.0 * scale).round(),
                                        3,
                                        &p,
                                    )
                                {
                                    selection_toggled = true;
                                }
                                if let Some(lfn) = left_fn {
                                    lfn(ui);
                                }
                                if show_expanded_stub_pill
                                    && universal_card_clickable_icon_pill_scaled(
                                        ui,
                                        scry_core::IconId::VolumeXmark,
                                        DEFAULT_EXPANDED_STUB_COLLAPSE_LABEL,
                                        scale,
                                        &p,
                                    )
                                    .clicked()
                                {
                                    stub_toggle_clicked = true;
                                }
                                if show_match {
                                    let match_fg = contrast_text_on_highlight(&p);
                                    let _ = universal_card_colored_pill(
                                        ui,
                                        "MATCH",
                                        (10.0 * scale).round(),
                                        egui::vec2(4.0, 1.0),
                                        3,
                                        p.match_highlight,
                                        Stroke::NONE,
                                        match_fg,
                                    );
                                }
                            });
                        };

                    if let Some(right_fn) = header_right_fn {
                        let header_origin = cui.cursor().min;
                        let right_max_rect =
                            Rect::from_min_size(header_origin, Vec2::new(target_inner_w, 48.0));
                        let mut right_ui = cui.new_child(
                            UiBuilder::new()
                                .max_rect(right_max_rect)
                                .layout(Layout::right_to_left(Align::Min)),
                        );
                        right_ui.spacing_mut().interact_size = Vec2::ZERO;
                        right_ui.spacing_mut().item_spacing =
                            egui::vec2(EGUI_HEADER_ITEM_SPACING, 2.0);
                        right_fn(&mut right_ui);
                        let right_rect = right_ui.min_rect();
                        let right_has_items = right_rect.is_positive();
                        let right_h = if right_has_items {
                            right_rect.height().max(0.0)
                        } else {
                            0.0
                        };
                        let right_used_w = if right_has_items {
                            (right_max_rect.max.x - right_rect.min.x).max(0.0)
                        } else {
                            0.0
                        };

                        if selectable_state.is_some()
                            || header_left_fn.is_some()
                            || show_expanded_stub_pill
                            || show_match
                        {
                            let side_avail_w = if right_used_w > 0.0 {
                                target_inner_w - right_used_w - EGUI_HEADER_ITEM_SPACING
                            } else {
                                target_inner_w
                            };
                            let (left_origin, left_w, min_row_h) = if side_avail_w >= 110.0 {
                                (header_origin, side_avail_w, right_h)
                            } else {
                                (
                                    Pos2::new(header_origin.x, right_rect.max.y + 2.0),
                                    target_inner_w,
                                    0.0,
                                )
                            };
                            let left_max_rect =
                                Rect::from_min_size(left_origin, Vec2::new(left_w, 10_000.0));
                            let mut left_ui = cui.new_child(
                                UiBuilder::new()
                                    .max_rect(left_max_rect)
                                    .layout(Layout::top_down(Align::Min)),
                            );
                            left_ui.set_max_width(left_w);
                            left_ui.shrink_clip_rect(left_max_rect);
                            left_ui.spacing_mut().item_spacing.y = 0.0;
                            render_left_and_match(&mut left_ui, header_left_fn, min_row_h);
                            let combined = if right_has_items {
                                left_ui.min_rect().union(right_rect)
                            } else {
                                left_ui.min_rect()
                            };
                            cui.advance_cursor_after_rect(combined);
                        } else if right_has_items {
                            cui.advance_cursor_after_rect(right_rect);
                        }
                    } else {
                        cui.scope(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            render_left_and_match(ui, header_left_fn, 0.0);
                        });
                    }
                }

                let has_sub_headers = !sub_headers.is_empty();
                for (sub_idx, sub_fn) in sub_headers.into_iter().enumerate() {
                    if has_header || sub_idx > 0 {
                        cui.add_space(1.0);
                    }
                    sub_fn(cui);
                }

                let has_right_items = heading.as_ref().is_some_and(|(h, _)| !h.is_empty())
                    || pills_row.is_some()
                    || !matches!(body_slot, CardBodySlot::None)
                    || media_after_body.is_some()
                    || footer.is_some();

                if (has_header || has_sub_headers)
                    && (!media_items.is_empty() || has_right_items)
                {
                    cui.add_space(header_body_gap);
                }

                let mut render_right_column = |ui: &mut Ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let mut first = true;
                    let mut sep = |ui: &mut Ui| {
                        if !first {
                            ui.add_space(right_spacing);
                        }
                        first = false;
                    };

                    if let Some((heading_str, color_opt)) = heading.take()
                        && !heading_str.is_empty()
                    {
                        sep(ui);
                        ui.label(
                            RichText::new(heading_str)
                                .size(s_sub)
                                .strong()
                                .color(color_opt.unwrap_or(p.text_primary)),
                        );
                    }
                    if let Some(pills_fn) = pills_row.take() {
                        sep(ui);
                        pills_fn(ui);
                    }
                    match std::mem::replace(&mut body_slot, CardBodySlot::None) {
                        CardBodySlot::None => {}
                        CardBodySlot::Plain(body_fn) => {
                            sep(ui);
                            body_fn(ui);
                        }
                        CardBodySlot::Collapsible {
                            id,
                            max_height,
                            is_expanded,
                            labels,
                            render,
                        } => {
                            sep(ui);
                            let c_resp = show_collapsible_body(
                                ui,
                                id,
                                max_height,
                                is_expanded,
                                labels,
                                &p,
                                scale,
                                render,
                            );
                            if c_resp.toggle_clicked {
                                body_toggle_clicked = true;
                            }
                        }
                    }
                    if let Some(after_fn) = media_after_body.take() {
                        sep(ui);
                        let m_resp = ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            after_fn(ui);
                        });
                        after_body_media_rect = Some(m_resp.response.rect);
                    }
                    if let Some(footer_fn) = footer.take() {
                        sep(ui);
                        footer_fn(ui);
                    }
                };

                if !media_items.is_empty() {
                    let push_down = media_items.iter().any(|m| m.should_push_down);
                    let render_media_stack = |ui: &mut Ui| -> Option<Rect> {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let mut active_slot_rect: Option<Rect> = None;
                        let multi_count = media_items.len();
                        for (slot_idx, slot) in media_items.into_iter().enumerate() {
                            if slot_idx > 0 {
                                ui.add_space(MULTI_MEDIA_ITEM_GAP);
                            }
                            let slot_rect = if multi_count == 1 && !slot.is_active {
                                let top = ui.cursor().min;
                                (slot.render)(ui);
                                let mx = ui.min_rect().max;
                                Rect::from_min_max(
                                    top,
                                    Pos2::new(
                                        mx.x.max(top.x + 1.0),
                                        ui.cursor().min.y.max(top.y + 1.0),
                                    ),
                                )
                            } else {
                                let inner = ui
                                    .push_id(("scry_uc_media_slot", slot_idx), |slot_ui| {
                                        slot_ui.vertical(|vui| {
                                            vui.spacing_mut().item_spacing.y = 0.0;
                                            (slot.render)(vui);
                                        })
                                    })
                                    .inner;
                                inner.response.rect
                            };
                            if slot.is_active && !for_screenshot {
                                ui.painter().rect_stroke(
                                    slot_rect,
                                    CornerRadius::same(4),
                                    Stroke::new(2.0, p.accent),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            if slot.is_active {
                                active_slot_rect = Some(slot_rect);
                            }
                            media_slot_rects.push((slot_idx, slot_rect));
                        }
                        active_slot_rect
                    };

                    if push_down {
                        let m_top = cui.cursor().min;
                        let active_slot_rect = render_media_stack(cui);
                        let m_max = cui.min_rect().max;
                        let zone_rect = Rect::from_min_max(
                            m_top,
                            Pos2::new(
                                m_max.x.max(m_top.x + 1.0),
                                cui.cursor().min.y.max(m_top.y + 1.0),
                            ),
                        );
                        media_rect = active_slot_rect.or(Some(zone_rect));
                        if has_right_items {
                            cui.add_space(header_body_gap);
                            render_right_column(cui);
                        }
                    } else if has_right_items {
                        cui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(col_gap, 0.0);
                            let mut active_slot_rect = None;
                            let m_resp = ui.vertical(|ui| {
                                active_slot_rect = render_media_stack(ui);
                            });
                            media_rect = active_slot_rect.or(Some(m_resp.response.rect));
                            let rem_w = ui.available_width().max(40.0);
                            ui.vertical(|ui| {
                                ui.set_min_width(rem_w);
                                ui.set_max_width(rem_w);
                                render_right_column(ui);
                            });
                        });
                    } else {
                        let mut active_slot_rect = None;
                        let m_resp = cui.vertical(|ui| {
                            active_slot_rect = render_media_stack(ui);
                        });
                        media_rect = active_slot_rect.or(Some(m_resp.response.rect));
                    }
                } else if has_right_items {
                    render_right_column(cui);
                }
                if media_rect.is_none() {
                    media_rect = after_body_media_rect;
                }

                body_content_bottom_y = Some(cui.min_rect().max.y.max(body_top.y + 1.0));

                if let Some(extra_fn) = extra_children {
                    cui.add_space(12.0);
                    extra_fn(cui);
                }
            });
        }

        let outer_resp = prepared.end(ui);
        let card_rect = outer_resp.rect;
        let body_rect = if had_extra_children && let Some(bottom_y) = body_content_bottom_y {
            let own_max_y = (bottom_y + f32::from(margin.bottom))
                .clamp(card_rect.min.y + 1.0, card_rect.max.y);
            Rect::from_min_max(card_rect.min, Pos2::new(card_rect.max.x, own_max_y))
        } else {
            card_rect
        };

        if custom_border && border_width > 0.0 {
            ui.painter().rect_stroke(
                card_rect,
                radius,
                Stroke::new(border_width, border_color),
                egui::StrokeKind::Inside,
            );
        }

        if let Some(cid) = self.card_id {
            ui.ctx().data_mut(|d| d.insert_temp(cid, card_rect));
        }

        let ctx = ui.ctx();
        let pointer_inside = ui.rect_contains_pointer(card_rect);
        if pointer_inside
            && !self.for_screenshot
            && self.sense_click
            && (is_compact || self.pointer_cursor)
            && !was_card_pointer_consumed(ctx)
        {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
        }
        let press_origin_inside = ctx.input(|i| {
            i.pointer
                .press_origin()
                .is_none_or(|orig| card_rect.contains(orig))
        });

        let mut clicked = false;
        let mut middle_clicked = false;
        let mut secondary_clicked = false;

        if pointer_inside && press_origin_inside && !was_card_pointer_consumed(ctx) {
            // Focus/select the card immediately on primary mouse-down (matching `scry-iced`'s
            // `UniversalCardMouseArea` `ButtonPressed(Left)`), never gating on
            // `LabelSelectionState::has_selection()` (which stays `true` even on zero-length cursors).
            if self.sense_click
                && ctx.input(|i| i.pointer.button_pressed(PointerButton::Primary))
            {
                clicked = true;
                if selectable_state.is_some() && ctx.input(|i| i.modifiers.alt) {
                    selection_toggled = true;
                }
                mark_card_pointer_consumed(ctx);
            }
            if self.sense_click
                && ctx.input(|i| i.pointer.button_clicked(PointerButton::Secondary))
            {
                secondary_clicked = true;
                mark_card_pointer_consumed(ctx);
            }
        }

        if pointer_inside
            && self.sense_middle_click
            && !was_middle_press_consumed(ctx)
            && !was_middle_reserved_for_autoscroll(ctx)
        {
            if ctx.input(|i| {
                i.pointer.button_pressed(PointerButton::Middle)
                    || i.pointer.button_down(PointerButton::Middle)
            }) {
                mark_middle_press_consumed(ctx);
            }
            if ctx.input(|i| i.pointer.button_clicked(PointerButton::Middle)) {
                middle_clicked = true;
                mark_card_pointer_consumed(ctx);
                mark_middle_press_consumed(ctx);
            }
        }

        let mut attachment_clicked: Option<usize> = None;
        if !for_screenshot
            && !media_slot_rects.is_empty()
            && ctx.input(|i| i.pointer.button_pressed(PointerButton::Primary))
            && let Some(ptr) = ctx.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.latest_pos()))
        {
            for &(slot_idx, srect) in &media_slot_rects {
                if srect.contains(ptr) {
                    attachment_clicked = Some(slot_idx);
                    break;
                }
            }
        }

        if stub_btn_clicked.get() || (is_collapsed_stub && clicked && !selection_toggled) {
            stub_toggle_clicked = true;
        }

        let slot_rects_out: Vec<Rect> = media_slot_rects.iter().map(|&(_, r)| r).collect();

        UniversalCardResponse {
            card_rect,
            body_rect,
            media_rect,
            media_slot_rects: slot_rects_out,
            attachment_clicked,
            clicked,
            selection_toggled,
            middle_clicked,
            secondary_clicked,
            body_toggle_clicked,
            stub_toggle_clicked,
        }
    }
}

/// Looks up the most recently laid-out screen-space `Rect` of a `UniversalCard` tagged with `card_id`.
pub fn card_rect_by_id(ctx: &egui::Context, card_id: Id) -> Option<Rect> {
    ctx.data(|d| d.get_temp::<Rect>(card_id))
}

/// Output returned by [`show_nested_card_rail`] and [`show_nested_card_rail_with_indent`].
#[derive(Debug, Clone)]
pub struct NestedCardRailResponse<R> {
    pub inner: R,
    pub rail_rect: Rect,
    pub rail_color: Color32,
}

/// Resolves the vertical connector rail color for an inline nested reply card, suppressing active
/// focus highlight chrome when `for_screenshot == true`.
pub fn nested_card_rail_color(
    is_focused: bool,
    for_screenshot: bool,
    palette: &AppPalette,
) -> Color32 {
    if is_focused && !for_screenshot {
        palette.accent
    } else {
        palette.border_subtle
    }
}

/// Resolves a theme-harmonized recessed surface color for an inline nested reply card or embedded
/// quote sub-card via [`scry_core::nested_card_surface_rgba`], unpacking unmultiplied sRGBA bytes
/// so translucent `#rrggbbaa` custom themes never double-premultiply or misclassify luminance.
pub fn nested_card_surface(palette: &AppPalette, is_alt: bool) -> Color32 {
    let [r, g, b, a] = scry_core::nested_card_surface_rgba(
        palette.bg_base.to_srgba_unmultiplied(),
        palette.bg_card.to_srgba_unmultiplied(),
        palette.bg_card_alt.to_srgba_unmultiplied(),
        palette.bg_card_hover.to_srgba_unmultiplied(),
        is_alt,
    );
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

/// Renders the unified inline nested-reply close (`×`) button shared across plugins:
/// calm neutral card fill + `border_subtle` + `text_muted` icon at rest, transitioning to
/// `bg_card_hover` + `danger` border + `danger` icon on hover/press.
pub fn egui_nested_card_close_button(
    ui: &mut egui::Ui,
    icon_px: f32,
    palette: &AppPalette,
) -> egui::Response {
    let style = crate::icons::IconButtonStyle {
        fill: palette.bg_card,
        hover_fill: palette.bg_card_hover,
        stroke: Stroke::new(1.0, palette.border_subtle),
        hover_stroke: Stroke::new(1.0, palette.danger),
        fg: palette.text_muted,
        hover_fg: palette.danger,
        pad: Vec2::new(6.0, 3.0),
        corner_radius: 4,
    };
    crate::icons::egui_icon_button(ui, scry_core::IconId::Xmark, icon_px, &style)
        .on_hover_text("Close")
}

/// Renders an inline nested reply card indented by [`NESTED_CARD_RAIL_INDENT`] with a vertical
/// connector rail (`palette.accent` when `is_focused && !for_screenshot`, `palette.border_subtle`
/// otherwise).
pub fn show_nested_card_rail<R>(
    ui: &mut Ui,
    is_focused: bool,
    for_screenshot: bool,
    palette: &AppPalette,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> NestedCardRailResponse<R> {
    show_nested_card_rail_with_indent(
        ui,
        NESTED_CARD_RAIL_INDENT,
        is_focused,
        for_screenshot,
        palette,
        add_contents,
    )
}

/// Renders an inline nested reply card indented by `indent_width` with a vertical connector rail.
pub fn show_nested_card_rail_with_indent<R>(
    ui: &mut Ui,
    indent_width: f32,
    is_focused: bool,
    for_screenshot: bool,
    palette: &AppPalette,
    add_contents: impl FnOnce(&mut Ui) -> R,
) -> NestedCardRailResponse<R> {
    let indent = indent_width.max(4.0);
    let rail_w = NESTED_CARD_RAIL_WIDTH;
    let rail_color = nested_card_rail_color(is_focused, for_screenshot, palette);
    let mut rail_origin = Pos2::ZERO;
    let mut child_min_y = 0.0_f32;
    let mut child_max_y = 0.0_f32;
    let inner = ui
        .horizontal_top(|ui| {
            rail_origin = ui.cursor().min;
            ui.add_space(indent);
            let top_y = ui.cursor().min.y;
            let res = ui.vertical(|ui| add_contents(ui)).inner;
            let bot_y = ui.min_rect().max.y.max(top_y + 2.0);
            child_min_y = top_y;
            child_max_y = bot_y;
            res
        })
        .inner;
    let rail_x = rail_origin.x + ((indent - rail_w) * 0.5).max(2.0).round();
    let rail_top = (child_min_y + 2.0).min(child_max_y);
    let rail_bot = (child_max_y - 2.0).max(rail_top + 1.0);
    let rail_rect = Rect::from_min_max(
        Pos2::new(rail_x, rail_top),
        Pos2::new(rail_x + rail_w, rail_bot),
    );
    ui.painter()
        .rect_filled(rail_rect, CornerRadius::same(1), rail_color);
    NestedCardRailResponse {
        inner,
        rail_rect,
        rail_color,
    }
}

/// Renders a horizontal row of declarative [`CardBadgeSpec`] pills inside an egui [`UniversalCard`].
pub fn ui_universal_card_badge_row(ui: &mut Ui, badges: &[CardBadgeSpec], palette: &AppPalette) {
    ui_universal_card_badge_row_scaled(ui, badges, 1.0, palette);
}

/// Renders a font-scaled horizontal row of declarative [`CardBadgeSpec`] pills.
pub fn ui_universal_card_badge_row_scaled(
    ui: &mut Ui,
    badges: &[CardBadgeSpec],
    font_scale: f32,
    palette: &AppPalette,
) {
    if badges.is_empty() {
        return;
    }
    let p = *palette;
    let icon_pt = scry_core::scaled_font_pt(10.5, font_scale);
    let label_pt = scry_core::scaled_font_pt(11.0, font_scale);
    ui.horizontal_wrapped(|row_ui| {
        row_ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
        for b in badges {
            let (bg, fg) = match b.tone {
                CardActionTone::Neutral => (p.bg_input, p.text_secondary),
                CardActionTone::Accent => (p.accent, crate::theme::contrast_text_on_color(&p, p.accent)),
                CardActionTone::Success => (
                    p.accent_green,
                    crate::theme::contrast_text_on_color(&p, p.accent_green),
                ),
                CardActionTone::Warning => (
                    p.accent_orange,
                    crate::theme::contrast_text_on_color(&p, p.accent_orange),
                ),
                CardActionTone::Danger => (p.danger, crate::theme::contrast_text_on_color(&p, p.danger)),
            };
            let stroke = if b.tone == CardActionTone::Neutral {
                Stroke::new(1.0, p.border_subtle)
            } else {
                Stroke::NONE
            };
            Frame::NONE
                .fill(bg)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(6, 2))
                .show(row_ui, |b_ui| {
                    b_ui.horizontal(|inner| {
                        inner.spacing_mut().item_spacing.x = 4.0;
                        if let Some(icon_id) = b.icon {
                            crate::icons::egui_icon(inner, icon_id, icon_pt, fg);
                        }
                        inner.label(RichText::new(&b.label).size(label_pt).color(fg));
                    });
                });
        }
    });
}

/// Renders a horizontal footer bar of declarative [`CardActionSpec`] buttons inside an egui
/// [`UniversalCard`], returning any clicked action message and marking pointer consumption so
/// outer cards never double-fire.
pub fn ui_universal_card_action_footer<M: Clone>(
    ui: &mut Ui,
    actions: &[CardActionSpec<M>],
    palette: &AppPalette,
) -> Option<M> {
    ui_universal_card_action_footer_scaled(ui, actions, 1.0, palette)
}

/// Renders a font-scaled horizontal footer bar of declarative [`CardActionSpec`] buttons.
pub fn ui_universal_card_action_footer_scaled<M: Clone>(
    ui: &mut Ui,
    actions: &[CardActionSpec<M>],
    font_scale: f32,
    palette: &AppPalette,
) -> Option<M> {
    if actions.is_empty() {
        return None;
    }
    let p = *palette;
    let label_pt = scry_core::scaled_font_pt(12.0, font_scale);
    let mut fired = None;
    ui.horizontal_wrapped(|row_ui| {
        row_ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
        for act in actions {
            let fg = if act.active {
                match act.tone {
                    CardActionTone::Neutral | CardActionTone::Accent => p.accent,
                    CardActionTone::Success => p.accent_green,
                    CardActionTone::Warning => p.accent_orange,
                    CardActionTone::Danger => p.danger,
                }
            } else {
                p.text_muted
            };
            let style = crate::icons::IconButtonStyle {
                fill: p.bg_input,
                hover_fill: p.bg_card_hover,
                stroke: Stroke::new(1.0, if act.active { fg } else { p.border_subtle }),
                hover_stroke: Stroke::new(1.0, p.accent),
                fg,
                hover_fg: p.text_primary,
                pad: egui::vec2(7.0, 3.0),
                corner_radius: 4,
            };
            let mut resp = if let Some(icon_id) = act.icon {
                if act.label.is_empty() {
                    crate::icons::egui_icon_button(row_ui, icon_id, label_pt, &style)
                } else {
                    crate::icons::egui_toolbar_icon_label_button_sized(
                        row_ui,
                        icon_id,
                        &act.label,
                        0.0,
                        label_pt,
                        act.on_press.is_some(),
                        &style,
                    )
                }
            } else {
                row_ui.add_enabled(
                    act.on_press.is_some(),
                    egui::Button::new(RichText::new(&act.label).size(label_pt).color(fg))
                        .fill(p.bg_input)
                        .stroke(Stroke::new(1.0, if act.active { fg } else { p.border_subtle }))
                        .corner_radius(CornerRadius::same(4)),
                )
            };
            if let Some(ref tip) = act.tooltip {
                resp = resp.on_hover_text(tip);
            }
            if resp.clicked()
                && let Some(ref msg) = act.on_press
            {
                mark_card_pointer_consumed(row_ui.ctx());
                fired = Some(msg.clone());
            }
        }
    });
    fired
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_egui_show_nested_card_rail_indents_child_and_honors_focus_and_screenshot() {
        let palette = crate::DARK_PALETTE;
        let ctx = egui::Context::default();
        let mut focused_rail_opt: Option<NestedCardRailResponse<UniversalCardResponse>> = None;
        let mut screenshot_rail_opt: Option<NestedCardRailResponse<UniversalCardResponse>> = None;
        let mut parent_rect = Rect::NOTHING;

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 480.0))),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let resp = UniversalCard::new(0, &palette)
                        .padding(12)
                        .body(|ui| {
                            ui.label("Root post");
                        })
                        .extra_children(|ui| {
                            focused_rail_opt = Some(show_nested_card_rail(
                                ui,
                                true,
                                false,
                                &palette,
                                |ui| {
                                    UniversalCard::new(1, &palette)
                                        .padding(8)
                                        .focused(true)
                                        .body(|ui| {
                                            ui.label("Focused nested reply");
                                        })
                                        .show(ui)
                                },
                            ));
                            screenshot_rail_opt = Some(show_nested_card_rail(
                                ui,
                                true,
                                true,
                                &palette,
                                |ui| {
                                    UniversalCard::new(2, &palette)
                                        .padding(8)
                                        .focused(true)
                                        .for_screenshot(true)
                                        .body(|ui| {
                                            ui.label("Screenshot nested reply");
                                        })
                                        .show(ui)
                                },
                            ));
                        })
                        .show(ui);
                    parent_rect = resp.card_rect;
                });
            },
        );
        out.textures_delta.clear();

        let focused_rail = focused_rail_opt.expect("focused rail");
        let screenshot_rail = screenshot_rail_opt.expect("screenshot rail");
        assert_eq!(focused_rail.rail_color, palette.accent);
        assert_eq!(screenshot_rail.rail_color, palette.border_subtle);
        assert!(
            (focused_rail.rail_rect.width() - scry_core::NESTED_CARD_RAIL_WIDTH).abs() < 0.01
        );
        let expected_nested_x = parent_rect.min.x + 12.0 + scry_core::NESTED_CARD_RAIL_INDENT;
        assert!(
            (focused_rail.inner.card_rect.min.x - expected_nested_x).abs() <= 2.0,
            "egui nested child card min.x ({}) must be indented by padding + NESTED_CARD_RAIL_INDENT ({})",
            focused_rail.inner.card_rect.min.x,
            expected_nested_x
        );
    }

    #[test]
    fn test_egui_show_nested_card_rail_stacks_multiple_flattened_cards_vertically() {
        let palette = crate::DARK_PALETTE;
        let ctx = egui::Context::default();
        let mut first_rect = Rect::NOTHING;
        let mut second_rect = Rect::NOTHING;

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let _ = show_nested_card_rail(ui, false, false, &palette, |ui| {
                        let r1 = UniversalCard::new(10, &palette)
                            .outer_width(Some(320.0))
                            .padding(8)
                            .body(|ui| {
                                ui.label("Parent comment at max indent");
                            })
                            .show(ui);
                        ui.add_space(6.0);
                        let r2 = UniversalCard::new(11, &palette)
                            .outer_width(Some(320.0))
                            .padding(8)
                            .body(|ui| {
                                ui.label("Flattened child reply");
                            })
                            .show(ui);
                        first_rect = r1.card_rect;
                        second_rect = r2.card_rect;
                    });
                });
            },
        );
        out.textures_delta.clear();

        assert!(
            second_rect.min.y >= first_rect.max.y,
            "flattened child card must stack vertically below parent (first={first_rect:?}, second={second_rect:?})"
        );
        assert!(
            (second_rect.min.x - first_rect.min.x).abs() <= 1.0,
            "flattened child card must align vertically with parent, not sit side-by-side (first={first_rect:?}, second={second_rect:?})"
        );
    }

    #[test]
    fn test_egui_universal_card_badge_row_and_action_footer_render_cleanly() {
        let palette = crate::DARK_PALETTE;
        let ctx = egui::Context::default();
        let badges = vec![
            CardBadgeSpec::with_icon(scry_core::IconId::Thumbtack, "Pinned", CardActionTone::Accent),
            CardBadgeSpec::new("NSFW", CardActionTone::Danger),
        ];
        let actions = vec![
            CardActionSpec::button(Some(scry_core::IconId::Heart), "12", 1u8)
                .tone(CardActionTone::Danger)
                .active(true)
                .tooltip("Like"),
            CardActionSpec::button(None, "Open", 2u8),
        ];
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 240.0))),
                ..Default::default()
            },
            |ui| {
                ui_universal_card_badge_row(ui, &badges, &palette);
                let fired = ui_universal_card_action_footer(ui, &actions, &palette);
                assert_eq!(fired, None);
            },
        );
        out.textures_delta.clear();
    }

    #[test]
    fn nested_card_surface_harmonizes_across_all_presets_including_yotsuba() {
        for preset in scry_core::ThemePreset::ALL {
            let p = crate::theme::resolve_palette(preset.id(), None);
            let even = nested_card_surface(&p, false);
            let odd = nested_card_surface(&p, true);
            assert_ne!(
                even, odd,
                "Even/odd nested surfaces must be distinct for preset {:?}",
                preset
            );
            if matches!(
                preset,
                scry_core::ThemePreset::Yotsuba
                    | scry_core::ThemePreset::YotsubaB
                    | scry_core::ThemePreset::Photon
            ) {
                assert_ne!(
                    even,
                    Color32::WHITE,
                    "Light preset {:?} nested card must not render as stark white bg_input",
                    preset
                );
                assert_ne!(
                    odd,
                    Color32::WHITE,
                    "Light preset {:?} alt nested card must not render as stark white bg_input",
                    preset
                );
            }
        }

        // Translucent light custom palette (#f0e0d680) must unpack unmultiplied sRGBA without
        // double-premultiplying or flipping into the dark branch.
        let mut translucent = crate::theme::resolve_palette("yotsuba", None);
        translucent.bg_card = Color32::from_rgba_unmultiplied(0xf0, 0xe0, 0xd6, 0x80);
        translucent.bg_card_hover = Color32::from_rgba_unmultiplied(0xe6, 0xd2, 0xc5, 0x80);
        let res = nested_card_surface(&translucent, false).to_srgba_unmultiplied();
        assert_eq!(res[3], 0x80);
        assert!(res[0] >= 0xe6 && res[0] <= 0xf0, "Expected warm peach light branch, got {res:?}");
    }

    #[test]
    fn header_left_long_label_never_overlaps_header_right_close_button() {
        let ctx = egui::Context::default();
        let p = AppPalette::default();

        for (outer_w, selectable) in [
            (360.0_f32, None),
            (360.0_f32, Some(false)),
            (280.0_f32, None),
            (130.0_f32, None),
        ] {
            let mut label_rect = Rect::NOTHING;
            let mut btn_rect = Rect::NOTHING;

            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(640.0, 240.0))),
                    predicted_dt: 1.0 / 60.0,
                    ..Default::default()
                },
                |root_ui| {
                    egui::CentralPanel::default().show(root_ui, |ui| {
                        let mut card = UniversalCard::new(1, &p)
                            .outer_width(Some(outer_w))
                            .header_left(|ui| {
                                let r = ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(
                                            "↳ /sci/#17122986 — Not found on remote site or external archives",
                                        )
                                        .size(11.0),
                                    )
                                    .wrap(),
                                );
                                label_rect = r.rect;
                            })
                            .header_right(|ui| {
                                let r = ui.button("x");
                                btn_rect = r.rect;
                            });
                        if let Some(sel) = selectable {
                            card = card.selectable(sel);
                        }
                        let _ = card.show(ui);
                    });
                },
            );
            out.textures_delta.clear();

            assert!(
                !label_rect.intersects(btn_rect),
                "outer_w={outer_w} selectable={selectable:?}: header_left label ({label_rect:?}) must not overlap header_right close button ({btn_rect:?})"
            );
            if outer_w >= 200.0 {
                assert!(
                    label_rect.max.x <= btn_rect.min.x + 0.5,
                    "outer_w={outer_w} selectable={selectable:?}: header_left label right edge ({:.1}) must stay left of header_right close button ({:.1})",
                    label_rect.max.x,
                    btn_rect.min.x
                );
            } else {
                assert!(
                    label_rect.min.y >= btn_rect.max.y - 0.5,
                    "outer_w={outer_w}: narrow header_left label ({label_rect:?}) must stack below header_right close button ({btn_rect:?})"
                );
            }
        }
    }
}
