//! Shared virtualized 2D [`CatalogGrid`] / [`CatalogTileSpec`] renderer for `scry-egui`.

use egui::{Align, CornerRadius, CursorIcon, Frame, Image, Layout, Margin, PointerButton, Rect, RichText, Sense, Stroke, Ui, UiBuilder, Vec2};
use scry_core::{
    CatalogCardMetrics, CatalogTileSpec, GalleryLayoutMode, TabId, UniformGridLayout,
    compute_catalog_tile_height,
};

use crate::media::{media_key_to_uri, record_tab_private_media, trilinear_mipmap_texture_options};
use crate::scroll_ops::{NonVirtualScrollPlan, show_virtual_uniform_grid_rows};
use crate::theme::{AppPalette, contrast_text_on_color};

/// Click intent emitted by [`ui_catalog_grid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogTileClickKind {
    /// Primary click (open in foreground / focus).
    Primary,
    /// Middle-click or Ctrl/Cmd-click (open in background child tab).
    Background,
    /// Click on the trailing `Load More` pagination tile.
    LoadMore,
}

/// Optional clickable/keyboard-focusable pagination tile appended as the final tile in
/// [`ui_catalog_grid`].
#[derive(Debug, Clone)]
pub struct CatalogLoadMoreTile {
    pub label: String,
    pub loading: bool,
    pub is_focused: bool,
}

/// Interaction event emitted by [`ui_catalog_grid`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CatalogGridEvent {
    pub index: usize,
    pub item_key: u64,
    pub kind: CatalogTileClickKind,
}

/// Pointer interaction response returned by [`ui_catalog_tile`].
#[derive(Debug, Clone, Copy)]
pub struct CatalogTileResponse {
    pub rect: Rect,
    pub clicked: bool,
    pub middle_clicked: bool,
    pub ctrl_clicked: bool,
}

fn truncate_chars(s: &str, max_chars: usize) -> String {
    let trimmed = s.trim();
    if trimmed.chars().count() <= max_chars {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

fn catalog_tile_border(spec: &CatalogTileSpec, p: &AppPalette) -> (egui::Color32, f32) {
    if spec.is_focused {
        (p.accent, 2.0)
    } else if spec.is_matched {
        (p.match_highlight, 2.0)
    } else if spec.is_selected {
        (p.accent, 1.5)
    } else {
        (p.border_color, 1.0)
    }
}

/// Canonical `egui::Id` under which [`ui_catalog_tile`] stores each tile's rendered screen `Rect`.
pub fn egui_catalog_tile_id(tab_id: TabId, item_key: u64) -> egui::Id {
    egui::Id::unique(("scry_catalog_tile", tab_id, item_key))
}

/// Renders a single uniform [`CatalogTileSpec`] card for `scry-egui`.
///
/// Mirrors the shared [`CatalogTileSpec`] layout contract with full parity: uniform dimensions, focus /
/// selection / search-match border priority, optional thumbnail with media badge and sensitive blur,
/// clean text-only tile fallback, and click / middle-click / Ctrl-click reporting.
pub fn ui_catalog_tile(
    ui: &mut Ui,
    spec: &CatalogTileSpec,
    metrics: CatalogCardMetrics,
    layout_mode: GalleryLayoutMode,
    tab_id: TabId,
    palette: &AppPalette,
) -> CatalogTileResponse {
    let p = palette;
    let card_h = compute_catalog_tile_height(spec, metrics, layout_mode);
    let (border_color, border_width) = catalog_tile_border(spec, p);

    let (card_rect, _) = ui.allocate_exact_size(
        Vec2::new(metrics.outer_width, card_h),
        Sense::empty(),
    );
    ui.ctx()
        .data_mut(|d| d.insert_temp(egui_catalog_tile_id(tab_id, spec.item_key), card_rect));
    let hovered = ui.rect_contains_pointer(card_rect);
    if hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    let bg = if hovered { p.bg_card_hover } else { p.bg_card };
    ui.painter().rect(
        card_rect,
        CornerRadius::same(6),
        bg,
        Stroke::new(border_width, border_color),
        egui::StrokeKind::Inside,
    );

    let inner_rect = card_rect.shrink(8.0);
    let mut child_ui = ui.new_child(
        UiBuilder::new()
            .max_rect(inner_rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child_ui.set_clip_rect(
        card_rect
            .shrink(border_width)
            .intersect(ui.clip_rect()),
    );
    {
        let ui = &mut child_ui;
        ui.set_width(metrics.inner_width);
        ui.set_height((card_h - 16.0).max(40.0));
        ui.spacing_mut().item_spacing.y = 4.0;

            // 1. Optional eyebrow + sticky/flair
            let inline_stats_icons = spec.header_eyebrow.is_none()
                && spec.flair.is_none()
                && !spec.stats_line.trim().is_empty();
            let show_eyebrow_row = spec.header_eyebrow.is_some()
                || spec.flair.is_some()
                || (spec.is_sticky && !inline_stats_icons);
            if show_eyebrow_row {
                ui.horizontal(|ui| {
                    if spec.is_sticky {
                        crate::icons::egui_icon(
                            ui,
                            scry_core::IconId::Thumbtack,
                            (metrics.eyebrow_font_pt - 0.5).max(8.5),
                            p.accent_orange,
                        );
                    }
                    if let Some(ref eyebrow) = spec.header_eyebrow {
                        ui.add(
                            egui::Label::new(
                                RichText::new(eyebrow)
                                    .size(metrics.eyebrow_font_pt)
                                    .color(p.text_muted),
                            )
                            .truncate(),
                        );
                    }
                    if let Some(ref flair) = spec.flair {
                        let flair_fg = contrast_text_on_color(p, p.bg_input);
                        Frame::new()
                            .fill(p.bg_input)
                            .stroke(Stroke::new(1.0, p.border_subtle))
                            .corner_radius(CornerRadius::same(3))
                            .inner_margin(Margin::symmetric(4, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(truncate_chars(flair, 16))
                                        .size((metrics.eyebrow_font_pt - 1.0).max(8.5))
                                        .color(flair_fg),
                                );
                            });
                    }
                });
            }

            // 2. Optional thumbnail (omitted cleanly for text-only posts unless placeholder_thumbnail)
            let has_thumb = spec.thumbnail.is_some() || spec.placeholder_thumbnail;
            if let Some(ref thumb_key) = spec.thumbnail {
                let thumb_box = metrics.thumb_box;
                let (slot_w, slot_h) = scry_core::compute_catalog_thumb_slot_size(
                    thumb_box,
                    spec.thumbnail_dims,
                    layout_mode,
                );
                let (slot_rect, _) = ui.allocate_exact_size(
                    Vec2::new(metrics.inner_width, slot_h),
                    Sense::empty(),
                );
                let img_rect =
                    Rect::from_center_size(slot_rect.center(), Vec2::new(slot_w, slot_h));
                if spec.sensitive_blurred {
                    let blur_fg = contrast_text_on_color(p, p.bg_input);
                    ui.painter().rect(
                        img_rect,
                        CornerRadius::same(4),
                        p.bg_input,
                        Stroke::new(1.0, p.border_subtle),
                        egui::StrokeKind::Inside,
                    );
                    ui.painter().text(
                        img_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Sensitive",
                        egui::FontId::proportional(metrics.stats_font_pt),
                        blur_fg,
                    );
                } else {
                    record_tab_private_media(ui.ctx(), tab_id, thumb_key);
                    let uri = media_key_to_uri(thumb_key);
                    ui.put(
                        img_rect,
                        Image::from_uri(uri)
                            .texture_options(trilinear_mipmap_texture_options())
                            .max_size(img_rect.size())
                            .maintain_aspect_ratio(true),
                    );
                    if let Some(ref badge) = spec.media_badge {
                        let [r, g, b, _] = p.bg_base.to_srgba_unmultiplied();
                        let badge_bg = egui::Color32::from_rgba_unmultiplied(r, g, b, 217);
                        let badge_fg = contrast_text_on_color(p, p.bg_base);
                        let badge_galley = ui.painter().layout_no_wrap(
                            badge.clone(),
                            egui::FontId::proportional((metrics.stats_font_pt * 0.9).clamp(8.0, 24.0)),
                            badge_fg,
                        );
                        let badge_size = badge_galley.size() + Vec2::new(8.0, 4.0);
                        let badge_rect = Rect::from_min_size(
                            egui::pos2(
                                img_rect.min.x + 3.0,
                                img_rect.max.y - badge_size.y - 3.0,
                            ),
                            badge_size,
                        );
                        ui.painter().rect(
                            badge_rect,
                            CornerRadius::same(3),
                            badge_bg,
                            Stroke::new(1.0, p.border_color),
                            egui::StrokeKind::Inside,
                        );
                        ui.painter().galley(
                            badge_rect.min + Vec2::new(4.0, 2.0),
                            badge_galley,
                            badge_fg,
                        );
                    }
                }
            } else if spec.placeholder_thumbnail {
                let (slot_w, slot_h) = scry_core::compute_catalog_thumb_slot_size(
                    metrics.thumb_box,
                    spec.thumbnail_dims,
                    layout_mode,
                );
                let (slot_rect, _) = ui.allocate_exact_size(
                    Vec2::new(metrics.inner_width, slot_h),
                    Sense::empty(),
                );
                let img_rect =
                    Rect::from_center_size(slot_rect.center(), Vec2::new(slot_w, slot_h));
                ui.painter().rect(
                    img_rect,
                    CornerRadius::same(4),
                    p.bg_input,
                    Stroke::new(1.0, p.border_subtle),
                    egui::StrokeKind::Inside,
                );
                let mut icon_ui = ui.new_child(
                    UiBuilder::new()
                        .max_rect(img_rect)
                        .layout(Layout::centered_and_justified(egui::Direction::LeftToRight)),
                );
                crate::icons::egui_icon(&mut icon_ui, scry_core::IconId::Image, 18.0, p.text_muted);
            }

            // 3. Reserve explicit bottom stats height so wrapped teaser never overlaps stats
            let stats_reserve_h = if spec.stats_line.trim().is_empty() {
                0.0
            } else {
                (metrics.stats_font_pt * 1.5).ceil() + 4.0
            };
            let text_max_h = (ui.available_height() - stats_reserve_h).max(16.0);
            let text_rect = Rect::from_min_size(
                ui.cursor().min,
                Vec2::new(metrics.inner_width, text_max_h),
            );
            let mut text_ui = ui.new_child(
                UiBuilder::new()
                    .max_rect(text_rect)
                    .layout(Layout::top_down(Align::Min)),
            );
            text_ui.set_clip_rect(text_rect.intersect(ui.clip_rect()));

            let title_max_chars = if has_thumb {
                scry_core::CATALOG_TITLE_MAX_CHARS_WITH_THUMB
            } else {
                scry_core::CATALOG_TITLE_MAX_CHARS_TEXT_ONLY
            };
            let teaser_max_chars = if has_thumb {
                scry_core::CATALOG_TEASER_MAX_CHARS_WITH_THUMB
            } else {
                scry_core::CATALOG_TEASER_MAX_CHARS_TEXT_ONLY
            };
            if let Some(ref title) = spec.title
                && !title.trim().is_empty()
            {
                let title_color = if spec.title_accent {
                    p.accent
                } else {
                    p.text_primary
                };
                let max_title_rows = if has_thumb {
                    scry_core::CATALOG_MAX_SUBJECT_ROWS
                } else {
                    scry_core::CATALOG_TEXT_ONLY_MAX_SUBJECT_ROWS
                };
                let wrap = egui::text::TextWrapping {
                    max_width: metrics.inner_width,
                    max_rows: max_title_rows,
                    break_anywhere: true,
                    overflow_character: Some('…'),
                };
                let display_title = truncate_chars(title, title_max_chars);
                let mut job = egui::text::LayoutJob {
                    wrap,
                    ..Default::default()
                };
                if !spec.title_normal_weight {
                    RichText::new(display_title)
                        .size(metrics.title_font_pt)
                        .strong()
                        .color(title_color)
                        .append_to(
                            &mut job,
                            text_ui.style(),
                            egui::FontSelection::Default,
                            Align::Min,
                        );
                } else {
                    job.append(
                        &display_title,
                        0.0,
                        egui::TextFormat::simple(
                            egui::FontId::proportional(metrics.title_font_pt),
                            title_color,
                        ),
                    );
                }
                text_ui.label(job);
            }
            let teaser_color = if spec.teaser_is_link {
                p.accent
            } else {
                p.text_secondary
            };
            if !spec.teaser_spans.is_empty() {
                let truncated =
                    scry_core::truncate_rich_spans_chars(&spec.teaser_spans, teaser_max_chars);
                let (job, _links) = crate::rich_text::build_rich_text_layout_job(
                    &truncated,
                    metrics.inner_width,
                    metrics.teaser_font_pt,
                    teaser_color,
                    p,
                );
                text_ui.label(job);
            } else if !spec.teaser.trim().is_empty() {
                text_ui.add(
                    egui::Label::new(
                        RichText::new(truncate_chars(&spec.teaser, teaser_max_chars))
                            .size(metrics.teaser_font_pt)
                            .color(teaser_color),
                    )
                    .wrap(),
                );
            }
            ui.allocate_space(Vec2::new(metrics.inner_width, text_max_h));

            // 4. Bottom-aligned stats line (with inline sticky when eyebrow omitted, plus closed/match)
            if !spec.stats_line.trim().is_empty() {
                let show_sticky_inline = !show_eyebrow_row && spec.is_sticky;
                if show_sticky_inline || spec.is_closed || spec.is_matched {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        if show_sticky_inline {
                            crate::icons::egui_icon(
                                ui,
                                scry_core::IconId::Thumbtack,
                                (metrics.stats_font_pt - 0.5).max(8.5),
                                p.accent_orange,
                            );
                        }
                        if spec.is_closed {
                            crate::icons::egui_icon(
                                ui,
                                scry_core::IconId::Lock,
                                (metrics.stats_font_pt - 0.5).max(8.5),
                                p.danger,
                            );
                        }
                        ui.add(
                            egui::Label::new(
                                RichText::new(&spec.stats_line)
                                    .size(metrics.stats_font_pt)
                                    .color(p.text_muted),
                            )
                            .truncate(),
                        );
                        if spec.is_matched {
                            let match_fg = contrast_text_on_color(p, p.match_highlight);
                            Frame::new()
                                .fill(p.match_highlight)
                                .corner_radius(CornerRadius::same(3))
                                .inner_margin(Margin::symmetric(4, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("MATCH")
                                            .size((metrics.stats_font_pt * 0.82).clamp(8.0, 22.0))
                                            .color(match_fg),
                                    );
                                });
                        }
                    });
                } else {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&spec.stats_line)
                                .size(metrics.stats_font_pt)
                                .color(p.text_muted),
                        )
                        .truncate(),
                    );
                }
            }
    }

    let resp = ui.interact(
        card_rect,
        egui::Id::unique(("scry_catalog_tile_click", tab_id, spec.item_key)),
        Sense::click(),
    );
    let ctrl = ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
    let clicked = resp.clicked();
    let middle_clicked = resp.clicked_by(PointerButton::Middle)
        && !crate::universal_card::was_middle_press_consumed(ui.ctx());
    if middle_clicked {
        crate::universal_card::mark_middle_press_consumed(ui.ctx());
    }
    CatalogTileResponse {
        rect: card_rect,
        clicked: clicked && !ctrl,
        middle_clicked,
        ctrl_clicked: clicked && ctrl,
    }
}

/// Renders a virtualized multi-column [`CatalogGrid`] of uniform [`CatalogTileSpec`] cards inside
/// an `egui::ScrollArea::show_viewport` closure using [`show_virtual_uniform_grid_rows`] and
/// [`ui_catalog_tile`], followed by an optional footer (such as `Load More`).
#[allow(clippy::too_many_arguments)]
pub fn ui_catalog_grid(
    ui: &mut Ui,
    rel_viewport: Rect,
    v_padding: f32,
    fallback_vp_h: f32,
    avail_w: f32,
    layout: &UniformGridLayout,
    metrics: CatalogCardMetrics,
    layout_mode: GalleryLayoutMode,
    tab_id: TabId,
    palette: &AppPalette,
    hint_mode: Option<&scry_core::HintModeState>,
    scroll_plan: &mut NonVirtualScrollPlan,
    tiles: &[CatalogTileSpec],
    load_more: Option<&CatalogLoadMoreTile>,
    footer: impl FnOnce(&mut Ui),
) -> Vec<CatalogGridEvent> {
    let mut events = Vec::new();
    let load_more_h = metrics.thumb_box.min(120.0);
    let _rendered = show_virtual_uniform_grid_rows(
        ui,
        rel_viewport,
        v_padding,
        fallback_vp_h,
        avail_w,
        layout,
        8,
        scroll_plan,
        |idx| {
            tiles
                .get(idx)
                .map(|t| t.item_key)
                .unwrap_or(scry_core::CATALOG_LOAD_MORE_ITEM_KEY)
        },
        |idx| {
            if let Some(t) = tiles.get(idx) {
                compute_catalog_tile_height(t, metrics, layout_mode)
            } else if idx == tiles.len() && load_more.is_some() {
                load_more_h
            } else {
                metrics.card_height
            }
        },
        |ui, idx| {
            if let Some(tile) = tiles.get(idx) {
                let resp = ui_catalog_tile(ui, tile, metrics, layout_mode, tab_id, palette);
                if let Some(badge) = hint_mode.and_then(|hm| {
                    tile.hint_id
                        .as_deref()
                        .and_then(|hid| hm.badge_for(hid))
                }) {
                    crate::hint_mode::paint_hint_corner_badge(ui, resp.rect, badge, palette);
                }
                if resp.middle_clicked || resp.ctrl_clicked {
                    events.push(CatalogGridEvent {
                        index: idx,
                        item_key: tile.item_key,
                        kind: CatalogTileClickKind::Background,
                    });
                } else if resp.clicked {
                    events.push(CatalogGridEvent {
                        index: idx,
                        item_key: tile.item_key,
                        kind: CatalogTileClickKind::Primary,
                    });
                }
                resp.rect
            } else if idx == tiles.len()
                && let Some(lm) = load_more
            {
                let btn_size = egui::vec2(metrics.outer_width, load_more_h);
                let (rect, resp) = ui.allocate_exact_size(
                    btn_size,
                    if lm.loading {
                        Sense::hover()
                    } else {
                        Sense::click()
                    },
                );
                let hovered = resp.hovered() && !lm.loading;
                ui.painter().rect(
                    rect,
                    CornerRadius::same(6),
                    if lm.is_focused || hovered {
                        palette.bg_card_hover
                    } else {
                        palette.bg_card
                    },
                    Stroke::new(
                        if lm.is_focused { 2.0 } else { 1.0 },
                        if lm.is_focused || hovered {
                            palette.accent
                        } else {
                            palette.border_subtle
                        },
                    ),
                    egui::StrokeKind::Inside,
                );
                let icon_id = if lm.loading {
                    scry_core::IconId::Spinner
                } else {
                    scry_core::IconId::Download
                };
                let icon_color = if lm.loading {
                    palette.text_muted
                } else {
                    palette.accent
                };
                let label_color = if lm.loading {
                    palette.text_muted
                } else {
                    palette.text_primary
                };
                let mut child = ui.new_child(
                    UiBuilder::new()
                        .max_rect(rect.shrink(8.0))
                        .layout(Layout::top_down(Align::Center)),
                );
                child.add_space(((load_more_h - 48.0) * 0.5).max(4.0));
                let (icon_rect, _) = child.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                crate::icons::paint_icon(&child, icon_rect, icon_id, icon_color);
                child.add_space(6.0);
                child.label(
                    RichText::new(&lm.label)
                        .size(metrics.title_font_pt)
                        .color(label_color),
                );
                if let Some(badge) = hint_mode.and_then(|hm| hm.badge_for("cat:load_more")) {
                    crate::hint_mode::paint_hint_corner_badge(ui, rect, badge, palette);
                }
                if resp.clicked() && !lm.loading {
                    events.push(CatalogGridEvent {
                        index: idx,
                        item_key: scry_core::CATALOG_LOAD_MORE_ITEM_KEY,
                        kind: CatalogTileClickKind::LoadMore,
                    });
                }
                rect
            } else {
                Rect::NOTHING
            }
        },
    );
    ui.add_space(12.0);
    footer(ui);
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::compute_catalog_card_metrics;

    #[test]
    fn ui_catalog_tile_renders_headlessly_for_text_only_and_blurred_specs() {
        let ctx = egui::Context::default();
        let pal = crate::theme::DARK_PALETTE;
        let metrics = compute_catalog_card_metrics(1.0);
        let tile = CatalogTileSpec {
            item_key: 1,
            thumbnail: None,
            thumbnail_dims: None,
            media_badge: None,
            sensitive_blurred: false,
            header_eyebrow: Some("@rustlang · 1h".to_string()),
            title: Some("Rust Systems".to_string()),
            title_normal_weight: false,
            flair: Some("Long-Form".to_string()),
            teaser: "Text-only catalog tile test".to_string(),
            teaser_is_link: false,
            stats_line: "42 replies · 318 RP · 2.5K likes".to_string(),
            is_focused: true,
            is_matched: false,
            is_selected: false,
            is_sticky: true,
            hint_id: None,
            ..Default::default()
        };
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let resp = ui_catalog_tile(ui, &tile, metrics, GalleryLayoutMode::Fixed, 1, &pal);
                assert!((resp.rect.width() - metrics.outer_width).abs() < 1.0);
                assert!((resp.rect.height() - metrics.card_height).abs() < 1.0);
                let tight_resp =
                    ui_catalog_tile(ui, &tile, metrics, GalleryLayoutMode::Tight, 1, &pal);
                assert!(tight_resp.rect.height() < metrics.card_height);
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn ui_catalog_grid_renders_inline_load_more_final_tile() {
        let ctx = egui::Context::default();
        let pal = crate::theme::DARK_PALETTE;
        let metrics = compute_catalog_card_metrics(1.0);
        let tiles = vec![CatalogTileSpec {
            item_key: 1,
            thumbnail: None,
            thumbnail_dims: None,
            media_badge: None,
            sensitive_blurred: false,
            header_eyebrow: Some("r/rust".to_string()),
            title: Some("Post 1".to_string()),
            title_normal_weight: true,
            flair: None,
            teaser: "example.com".to_string(),
            teaser_is_link: true,
            stats_line: "10 pts".to_string(),
            is_focused: true,
            is_matched: false,
            is_selected: false,
            is_sticky: false,
            hint_id: None,
            ..Default::default()
        }];
        let load_more = CatalogLoadMoreTile {
            label: "Load more".to_string(),
            loading: false,
            is_focused: true,
        };
        let load_more_h = metrics.thumb_box.min(120.0);
        let layout = UniformGridLayout::from_item_heights(
            tiles.len() + 1,
            800.0,
            metrics.outer_width,
            scry_core::GRID_CARD_GAP,
            scry_core::GRID_CARD_GAP,
            |idx| {
                if let Some(t) = tiles.get(idx) {
                    compute_catalog_tile_height(t, metrics, GalleryLayoutMode::Tight)
                } else {
                    load_more_h
                }
            },
        );
        let mut plan = NonVirtualScrollPlan::new(0.0, None, None);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let events = ui_catalog_grid(
                    ui,
                    Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0)),
                    scry_core::GRID_VIEWPORT_PADDING,
                    600.0,
                    800.0,
                    &layout,
                    metrics,
                    GalleryLayoutMode::Tight,
                    1,
                    &pal,
                    None,
                    &mut plan,
                    &tiles,
                    Some(&load_more),
                    |_| {},
                );
                assert!(events.is_empty());
            });
        });
        out.textures_delta.clear();
    }

    #[test]
    fn catalog_tile_border_follows_spec_precedence() {
        let pal = AppPalette::default();
        let mut tile = CatalogTileSpec {
            item_key: 1,
            thumbnail: None,
            thumbnail_dims: None,
            media_badge: None,
            sensitive_blurred: false,
            header_eyebrow: None,
            title: None,
            title_normal_weight: false,
            flair: None,
            teaser: String::new(),
            teaser_is_link: false,
            stats_line: String::new(),
            is_focused: false,
            is_matched: false,
            is_selected: false,
            is_sticky: false,
            hint_id: None,
            ..Default::default()
        };
        assert_eq!(catalog_tile_border(&tile, &pal), (pal.border_color, 1.0));
        tile.is_selected = true;
        assert_eq!(catalog_tile_border(&tile, &pal), (pal.accent, 1.5));
        tile.is_matched = true;
        assert_eq!(catalog_tile_border(&tile, &pal), (pal.match_highlight, 2.0));
        tile.is_focused = true;
        assert_eq!(catalog_tile_border(&tile, &pal), (pal.accent, 2.0));
    }
}
