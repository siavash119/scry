//! Shared Font Awesome Classic Solid SVG icon rasterizer & button helpers for the egui frontend.
//!
//! Renders the exact same `scry_core::IconId` SVG assets as `scry-iced` via `resvg`, caching one
//! white premultiplied `egui::TextureHandle` per `(IconId, physical_px)` in `egui::Context` data
//! and tinting on draw via `egui::Painter::image` / `Color32`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::{
    Color32, ColorImage, CornerRadius, Id, Rect, Response, RichText, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, Vec2, vec2,
};
use scry_core::IconId;

use crate::theme::AppPalette;

const ICON_CACHE_ID: &str = "scry_egui_svg_icon_texture_cache";
const MAX_ICON_PX: u32 = 128;

/// Returns the cached native [`egui::IconData`] for the requested light/dark app icon variant.
pub fn app_window_icon(variant: scry_core::AppIconVariant) -> Option<Arc<egui::IconData>> {
    static DARK_ICON: std::sync::OnceLock<Option<Arc<egui::IconData>>> =
        std::sync::OnceLock::new();
    static LIGHT_ICON: std::sync::OnceLock<Option<Arc<egui::IconData>>> =
        std::sync::OnceLock::new();
    let cell = match variant {
        scry_core::AppIconVariant::Dark => &DARK_ICON,
        scry_core::AppIconVariant::Light => &LIGHT_ICON,
    };
    cell.get_or_init(|| {
        let (rgba, width, height) = scry_runtime::load_app_icon_rgba(variant)?;
        Some(Arc::new(egui::IconData {
            rgba: rgba.to_vec(),
            width,
            height,
        }))
    })
    .clone()
}

/// Attaches the embedded light/dark application icon to an [`egui::ViewportBuilder`].
pub fn with_app_icon(
    builder: egui::ViewportBuilder,
    variant: scry_core::AppIconVariant,
) -> egui::ViewportBuilder {
    if let Some(icon) = app_window_icon(variant) {
        builder.with_icon(icon)
    } else {
        builder
    }
}

#[derive(Clone, Default)]
struct IconTextureCache {
    textures: Arc<Mutex<HashMap<(IconId, u16), TextureHandle>>>,
}

/// Rasterizes `id` from its embedded Font Awesome SVG bytes into a white premultiplied
/// `px_size`×`px_size` [`ColorImage`] suitable for tinting with any theme [`Color32`].
pub fn rasterize_icon_rgba(id: IconId, px_size: u32) -> Option<ColorImage> {
    let side = px_size.clamp(8, MAX_ICON_PX);
    egui_extras::image::load_svg_bytes_with_size(
        id.svg_bytes(),
        egui::SizeHint::Size {
            width: side,
            height: side,
            maintain_aspect_ratio: true,
        },
        &Default::default(),
    )
    .ok()
}

/// Returns (or lazily rasterizes and caches) the white `TextureHandle` for `(id, phys_px)`.
pub fn icon_texture(ctx: &egui::Context, id: IconId, logical_size: f32) -> Option<TextureHandle> {
    let ppp = ctx.pixels_per_point().clamp(1.0, 4.0);
    let phys_px = (logical_size.max(8.0) * ppp).round().clamp(8.0, MAX_ICON_PX as f32) as u16;
    let cache = ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<IconTextureCache>(Id::unique(ICON_CACHE_ID))
            .clone()
    });
    if let Ok(guard) = cache.textures.lock()
        && let Some(tex) = guard.get(&(id, phys_px))
    {
        return Some(tex.clone());
    }
    let img = rasterize_icon_rgba(id, u32::from(phys_px))?;
    let tex = ctx.load_texture(
        format!("scry_icon_{}_{}", id.slug(), phys_px),
        img,
        TextureOptions::LINEAR,
    );
    if let Ok(mut guard) = cache.textures.lock() {
        guard.insert((id, phys_px), tex.clone());
    }
    Some(tex)
}

/// Paints `id` centered inside `rect` preserving aspect ratio, tinted to `color`.
pub fn paint_icon(ui: &Ui, rect: Rect, id: IconId, color: Color32) {
    let side = rect.width().min(rect.height()).max(8.0);
    if let Some(tex) = icon_texture(ui.ctx(), id, side) {
        let tex_sz = tex.resolution_vec2();
        let draw_sz = if tex_sz.x > 0.0 && tex_sz.y > 0.0 {
            let scale = (side / tex_sz.x).min(side / tex_sz.y);
            vec2(tex_sz.x * scale, tex_sz.y * scale)
        } else {
            vec2(side, side)
        };
        let draw_rect = Rect::from_center_size(rect.center(), draw_sz);
        ui.painter().image(
            tex.id(),
            draw_rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            color,
        );
    }
}

/// Allocates and paints a non-interactive `size`×`size` tinted SVG icon in `ui`.
pub fn egui_icon(ui: &mut Ui, id: IconId, size: f32, color: Color32) -> Response {
    let px = size.max(8.0);
    let (rect, response) = ui.allocate_exact_size(vec2(px, px), Sense::hover());
    if ui.is_rect_visible(rect) {
        paint_icon(ui, rect, id, color);
    }
    response
}

/// Renders an inline `IconId` SVG followed by a single-line text label.
pub fn egui_icon_label(
    ui: &mut Ui,
    id: IconId,
    icon_size: f32,
    icon_color: Color32,
    label: &str,
    text_size: f32,
    text_color: Color32,
) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        egui_icon(ui, id, icon_size, icon_color);
        ui.label(RichText::new(label).size(text_size).color(text_color));
    });
}

/// Styling bundle for SVG icon and icon+label buttons in egui.
#[derive(Debug, Clone, Copy)]
pub struct IconButtonStyle {
    pub fill: Color32,
    pub hover_fill: Color32,
    pub stroke: Stroke,
    pub hover_stroke: Stroke,
    pub fg: Color32,
    pub hover_fg: Color32,
    pub pad: Vec2,
    pub corner_radius: u8,
}

impl IconButtonStyle {
    /// Frameless ghost icon button style.
    pub fn ghost(p: &AppPalette, active_color: Option<Color32>) -> Self {
        let fg = active_color.unwrap_or(p.text_muted);
        let hover_fg = active_color.unwrap_or(p.text_primary);
        Self {
            fill: Color32::TRANSPARENT,
            hover_fill: p.bg_card_hover,
            stroke: Stroke::NONE,
            hover_stroke: Stroke::NONE,
            fg,
            hover_fg,
            pad: vec2(5.0, 3.0),
            corner_radius: 4,
        }
    }

    /// Standard bordered toolbar button style.
    pub fn toolbar(p: &AppPalette, active: bool) -> Self {
        let fg = if active { p.accent } else { p.text_primary };
        let border = if active { p.accent } else { p.border_color };
        Self {
            fill: p.bg_card,
            hover_fill: p.bg_card_hover,
            stroke: Stroke::new(1.0, border),
            hover_stroke: Stroke::new(1.0, p.accent),
            fg,
            hover_fg: fg,
            pad: crate::toolbar::TOOLBAR_BUTTON_PAD,
            corner_radius: 4,
        }
    }

    /// Filled toggle button style (solid `accent` fill with contrast foreground when active;
    /// `bg_card` + `text_secondary` when inactive), matching `ui_toolbar_toggle_button`.
    pub fn toggle(p: &AppPalette, active: bool) -> Self {
        if active {
            let idle_fg = crate::theme::contrast_text_on_color(p, p.accent);
            let hover_fg = crate::theme::contrast_text_on_color(p, p.accent_hover);
            Self {
                fill: p.accent,
                hover_fill: p.accent_hover,
                stroke: Stroke::new(1.0, p.accent),
                hover_stroke: Stroke::new(1.0, p.accent_hover),
                fg: idle_fg,
                hover_fg,
                pad: crate::toolbar::TOOLBAR_BUTTON_PAD,
                corner_radius: 4,
            }
        } else {
            Self {
                fill: p.bg_card,
                hover_fill: p.bg_card_hover,
                stroke: Stroke::new(1.0, p.border_color),
                hover_stroke: Stroke::new(1.0, p.accent),
                fg: p.text_secondary,
                hover_fg: p.text_primary,
                pad: crate::toolbar::TOOLBAR_BUTTON_PAD,
                corner_radius: 4,
            }
        }
    }

    /// Muted disabled toolbar button style.
    pub fn toolbar_disabled(p: &AppPalette) -> Self {
        Self {
            fill: p.bg_card,
            hover_fill: p.bg_card,
            stroke: Stroke::new(1.0, p.border_color),
            hover_stroke: Stroke::new(1.0, p.border_color),
            fg: p.text_muted,
            hover_fg: p.text_muted,
            pad: crate::toolbar::TOOLBAR_BUTTON_PAD,
            corner_radius: 4,
        }
    }

    /// Destructive danger action button style.
    pub fn danger(p: &AppPalette) -> Self {
        let fg = crate::theme::contrast_text_on_color(p, p.danger);
        Self {
            fill: p.danger,
            hover_fill: p.danger_hover,
            stroke: Stroke::new(1.0, p.danger),
            hover_stroke: Stroke::new(1.0, p.danger_hover),
            fg,
            hover_fg: fg,
            pad: crate::toolbar::TOOLBAR_BUTTON_PAD,
            corner_radius: 4,
        }
    }
}

/// Interactive SVG icon button with configurable padding, background fill, border stroke,
/// and hover tint.
pub fn egui_icon_button(
    ui: &mut Ui,
    id: IconId,
    icon_size: f32,
    style: &IconButtonStyle,
) -> Response {
    egui_icon_button_sized(ui, id, icon_size, 0.0, true, style)
}

pub(crate) fn egui_icon_button_sized(
    ui: &mut Ui,
    id: IconId,
    icon_size: f32,
    min_height: f32,
    enabled: bool,
    style: &IconButtonStyle,
) -> Response {
    let icon_px = icon_size.max(8.0);
    let desired = vec2(
        icon_px + style.pad.x * 2.0,
        (icon_px + style.pad.y * 2.0).max(min_height),
    );
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(desired, sense);
    if ui.is_rect_visible(rect) {
        let hot = enabled && (response.hovered() || response.is_pointer_button_down_on());
        let bg = if hot { style.hover_fill } else { style.fill };
        let st = if hot { style.hover_stroke } else { style.stroke };
        if bg != Color32::TRANSPARENT || st.width > 0.0 {
            ui.painter().rect(
                rect,
                CornerRadius::same(style.corner_radius),
                bg,
                st,
                egui::StrokeKind::Inside,
            );
        }
        let icon_rect = Rect::from_center_size(rect.center(), vec2(icon_px, icon_px));
        paint_icon(ui, icon_rect, id, if hot { style.hover_fg } else { style.fg });
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Frameless ghost icon button with hover tooltip (matches `scry_iced::icons::ghost_icon_button`).
pub fn egui_ghost_icon_button(
    ui: &mut Ui,
    id: IconId,
    icon_size: f32,
    p: &AppPalette,
    active_color: Option<Color32>,
    tooltip: &str,
) -> Response {
    let resp = egui_icon_button(ui, id, icon_size, &IconButtonStyle::ghost(p, active_color));
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// Bordered icon-only toolbar button with hover tooltip (matches `scry_iced::icons::toolbar_icon_button`
/// and sibling [`crate::toolbar::toolbar_button_min_height`] height).
pub fn egui_toolbar_icon_button(
    ui: &mut Ui,
    id: IconId,
    icon_size: f32,
    p: &AppPalette,
    active_color: Option<Color32>,
    tooltip: &str,
) -> Response {
    let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
    let min_h = crate::toolbar::toolbar_button_min_height(ctrl_pt);
    let fg = active_color.unwrap_or(p.text_primary);
    let border_col = active_color.unwrap_or(p.border_color);
    let style = IconButtonStyle {
        fill: p.bg_input,
        hover_fill: p.bg_card_hover,
        stroke: Stroke::new(1.0, border_col),
        hover_stroke: Stroke::new(1.0, border_col),
        fg,
        hover_fg: fg,
        pad: crate::toolbar::TOOLBAR_BUTTON_PAD,
        corner_radius: 4,
    };
    let resp = egui_icon_button_sized(ui, id, icon_size, min_h, true, &style);
    if tooltip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tooltip)
    }
}

/// Fixed-width bordered toolbar button rendering an SVG icon + centered text label.
pub fn egui_toolbar_icon_label_button_sized(
    ui: &mut Ui,
    id: IconId,
    label: &str,
    min_width: f32,
    text_size: f32,
    enabled: bool,
    style: &IconButtonStyle,
) -> Response {
    let icon_px = (text_size * 0.95).max(10.0);
    let min_h = crate::toolbar::toolbar_button_min_height(text_size);
    egui_icon_label_button_inner(ui, id, label, min_width, min_h, icon_px, text_size, enabled, style)
}

/// Compact bordered pill button rendering an SVG icon + label without toolbar min-height.
pub fn egui_compact_icon_label_pill(
    ui: &mut Ui,
    id: IconId,
    label: &str,
    text_size: f32,
    style: &IconButtonStyle,
) -> Response {
    egui_compact_icon_label_pill_enabled(ui, id, label, text_size, true, style)
}

/// Compact bordered pill button rendering an SVG icon + label with explicit `enabled` state.
pub fn egui_compact_icon_label_pill_enabled(
    ui: &mut Ui,
    id: IconId,
    label: &str,
    text_size: f32,
    enabled: bool,
    style: &IconButtonStyle,
) -> Response {
    egui_icon_label_button_inner(
        ui,
        id,
        label,
        0.0,
        0.0,
        text_size.max(8.0),
        text_size,
        enabled,
        style,
    )
}

#[allow(clippy::too_many_arguments)]
fn egui_icon_label_button_inner(
    ui: &mut Ui,
    id: IconId,
    label: &str,
    min_width: f32,
    min_height: f32,
    icon_px: f32,
    text_size: f32,
    enabled: bool,
    style: &IconButtonStyle,
) -> Response {
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(text_size),
        style.fg,
    );
    let content_w = icon_px + 5.0 + galley.size().x;
    let height = (galley.size().y.max(icon_px) + style.pad.y * 2.0).max(min_height);
    let width = (content_w + style.pad.x * 2.0).max(min_width);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), sense);
    if ui.is_rect_visible(rect) {
        let hot = enabled && (response.hovered() || response.is_pointer_button_down_on());
        let bg = if hot { style.hover_fill } else { style.fill };
        let st = if hot { style.hover_stroke } else { style.stroke };
        let cur_fg = if hot { style.hover_fg } else { style.fg };
        ui.painter().rect(
            rect,
            CornerRadius::same(style.corner_radius),
            bg,
            st,
            egui::StrokeKind::Inside,
        );
        let start_x = rect.center().x - content_w * 0.5;
        let icon_rect = Rect::from_center_size(
            egui::pos2(start_x + icon_px * 0.5, rect.center().y),
            vec2(icon_px, icon_px),
        );
        paint_icon(ui, icon_rect, id, cur_fg);
        let text_pos = egui::pos2(
            start_x + icon_px + 5.0,
            rect.center().y - galley.size().y * 0.5,
        );
        let draw_galley = if hot && style.hover_fg != style.fg {
            ui.painter().layout_no_wrap(
                label.to_string(),
                egui::FontId::proportional(text_size),
                cur_fg,
            )
        } else {
            galley
        };
        ui.painter().galley(text_pos, draw_galley, cur_fg);
    }
    if enabled {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

/// Palette-driven bordered toolbar toggle button with an SVG icon + label.
/// Automatically records width for `ui_responsive_toolbar`.
pub fn egui_toolbar_icon_toggle_button(
    ui: &mut Ui,
    id: IconId,
    label: &str,
    active: bool,
    p: &AppPalette,
) -> Response {
    let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
    let mut style = IconButtonStyle::toolbar(p, active);
    if !active {
        style.fg = p.text_secondary;
        style.hover_fg = p.text_primary;
    }
    let resp = egui_toolbar_icon_label_button_sized(ui, id, label, 0.0, ctrl_pt, true, &style);
    crate::toolbar::record_toolbar_item_width(ui, resp.rect.width());
    resp
}

/// Palette-driven bordered toolbar button with an SVG icon + label.
/// Automatically records width for `ui_responsive_toolbar`.
pub fn egui_toolbar_icon_label_button(
    ui: &mut Ui,
    id: IconId,
    label: &str,
    p: &AppPalette,
) -> Response {
    let ctrl_pt = crate::theme::ui_chrome_font_sizes(ui).control;
    let resp = egui_toolbar_icon_label_button_sized(
        ui,
        id,
        label,
        0.0,
        ctrl_pt,
        true,
        &IconButtonStyle::toolbar(p, false),
    );
    crate::toolbar::record_toolbar_item_width(ui, resp.rect.width());
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_55_icons_rasterize_via_resvg() {
        for &id in &IconId::ALL {
            let img = rasterize_icon_rgba(id, 24)
                .unwrap_or_else(|| panic!("IconId::{id:?} ({}) failed to rasterize", id.slug()));
            let [w, h] = img.resolution();
            assert!(
                w > 0 && h > 0 && w <= 24 && h <= 24 && (w == 24 || h == 24),
                "unexpected rasterized dims [{w}, {h}] for IconId::{id:?}"
            );
            let visible_px = img.pixels().iter().filter(|px| px.a() > 128).count();
            assert!(
                visible_px > 15,
                "IconId::{id:?} ({}) rasterized too few visible pixels: {visible_px}",
                id.slug()
            );
        }
    }
}
