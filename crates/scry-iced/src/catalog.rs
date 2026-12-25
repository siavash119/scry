//! Shared virtualized 2D [`CatalogGrid`] / [`CatalogTileSpec`] renderer for `scry-iced`.

use std::sync::{Arc, RwLock};

use iced::widget::text::{Ellipsis, Wrapping};
use iced::widget::{column, container, image, mouse_area, row, stack, text};
use iced::{Alignment, ContentFit, Element, Length, Widget};
use scry_core::{
    CatalogCardMetrics, CatalogTileSpec, GRID_VIEWPORT_PADDING, GalleryLayoutMode,
    UniformGridLayout, VirtualStream, compute_catalog_tile_height,
};

use crate::media::MediaCache;
use crate::theme::{AppPalette, contrast_text_on_color};
use crate::virtual_stream::{MeasuredLayoutCache, VirtualGridSpec, view_virtual_grid};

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

fn catalog_tile_border(spec: &CatalogTileSpec, p: &AppPalette) -> (iced::Color, f32) {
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

/// Renders a single uniform [`CatalogTileSpec`] card for `scry-iced`.
///
/// - When `spec.thumbnail` is `Some(key)`, renders a centered `metrics.thumb_box × metrics.thumb_box`
///   thumbnail with optional media-type badge and sensitive-blur overlay.
/// - When `spec.thumbnail` is `None`, omits the image slot cleanly so title and teaser fill the card.
#[allow(clippy::too_many_arguments)]
pub fn view_catalog_tile<'a, Message: 'a + Clone>(
    spec: &CatalogTileSpec,
    metrics: CatalogCardMetrics,
    layout_mode: GalleryLayoutMode,
    media: &'a MediaCache,
    palette: &AppPalette,
    hint_badge: Option<scry_core::HintBadgeView<'_>>,
    on_click: Message,
    on_middle_click: Option<Message>,
) -> Element<'a, Message> {
    let card_h = compute_catalog_tile_height(spec, metrics, layout_mode);
    let p = *palette;
    let (border_color, border_width) = catalog_tile_border(spec, &p);

    let mut body_col = column![]
        .spacing(4)
        .width(Length::Fixed(metrics.inner_width))
        .height(Length::Fill);

    // 1. Optional eyebrow + sticky/flair row
    let inline_stats_icons =
        spec.header_eyebrow.is_none() && spec.flair.is_none() && !spec.stats_line.trim().is_empty();
    let show_eyebrow_row = spec.header_eyebrow.is_some()
        || spec.flair.is_some()
        || (spec.is_sticky && !inline_stats_icons);
    if show_eyebrow_row {
        let mut top_row = row![].spacing(4).align_y(Alignment::Center);
        if spec.is_sticky {
            top_row = top_row.push(crate::icons::icon(
                scry_core::IconId::Thumbtack,
                (metrics.eyebrow_font_pt - 0.5).max(8.5),
                p.accent_orange,
            ));
        }
        if let Some(ref eyebrow) = spec.header_eyebrow {
            top_row = top_row.push(
                text(eyebrow.clone())
                    .size(metrics.eyebrow_font_pt)
                    .color(p.text_muted)
                    .wrapping(Wrapping::None)
                    .ellipsis(Ellipsis::End)
                    .width(Length::Fill)
                    .boxed(),
            );
        }
        if let Some(ref flair) = spec.flair {
            let fg = contrast_text_on_color(&p, p.bg_input);
            top_row = top_row.push(
                container(
                    text(truncate_chars(flair, 16))
                        .size((metrics.eyebrow_font_pt - 1.0).max(8.5))
                        .color(fg)
                        .wrapping(Wrapping::None),
                )
                .padding([1, 4])
                .style(move |_| container::Style {
                    background: Some(p.bg_input.into()),
                    border: iced::Border {
                        radius: 3.0.into(),
                        width: 1.0,
                        color: p.border_subtle,
                    },
                    ..Default::default()
                })
                .boxed(),
            );
        }
        body_col = body_col.push(top_row.width(Length::Fill).boxed());
    }

    // 2. Optional thumbnail slot (cleanly omitted for text-only posts unless placeholder_thumbnail)
    let has_thumb = spec.thumbnail.is_some() || spec.placeholder_thumbnail;
    if let Some(ref thumb_key) = spec.thumbnail {
        let thumb_box = metrics.thumb_box;
        let thumb_widget: Element<'a, Message> = if spec.sensitive_blurred {
            let (slot_w, slot_h) = scry_core::compute_catalog_thumb_slot_size(
                thumb_box,
                spec.thumbnail_dims,
                layout_mode,
            );
            let blur_fg = contrast_text_on_color(&p, p.bg_input);
            container(
                text("Sensitive")
                    .size(metrics.stats_font_pt)
                    .color(blur_fg),
            )
            .width(Length::Fixed(slot_w))
            .height(Length::Fixed(slot_h))
            .center_x(Length::Fixed(slot_w))
            .center_y(Length::Fixed(slot_h))
            .style(move |_| container::Style {
                background: Some(p.bg_input.into()),
                border: iced::Border {
                    radius: 4.0.into(),
                    width: 1.0,
                    color: p.border_subtle,
                },
                ..Default::default()
            })
            .boxed()
        } else {
            let handle = media.resolve_handle_nonblocking(thumb_key);
            let dims = spec
                .thumbnail_dims
                .or_else(|| crate::media::handle_pixel_dimensions(&handle));
            let (slot_w, slot_h) =
                scry_core::compute_catalog_thumb_slot_size(thumb_box, dims, layout_mode);
            let img_el = image(handle)
                .width(Length::Fixed(slot_w))
                .height(Length::Fixed(slot_h))
                .content_fit(ContentFit::Contain);
            let base = container(img_el)
                .width(Length::Fixed(slot_w))
                .height(Length::Fixed(slot_h))
                .center_x(Length::Fixed(slot_w))
                .center_y(Length::Fixed(slot_h))
                .boxed();
            if let Some(ref badge) = spec.media_badge {
                let badge_bg = iced::Color {
                    a: 0.85,
                    ..p.bg_base
                };
                let badge_fg = contrast_text_on_color(&p, p.bg_base);
                let badge_el = container(
                    container(
                        text(badge.clone())
                            .size((metrics.stats_font_pt * 0.9).clamp(8.0, 24.0))
                            .color(badge_fg)
                            .wrapping(Wrapping::None),
                    )
                    .padding([1, 5])
                    .style(move |_| container::Style {
                        background: Some(badge_bg.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            width: 1.0,
                            color: p.border_color,
                        },
                        ..Default::default()
                    }),
                )
                .width(Length::Fixed(slot_w))
                .height(Length::Fixed(slot_h))
                .align_x(iced::alignment::Horizontal::Left)
                .align_y(iced::alignment::Vertical::Bottom)
                .padding(3)
                .boxed();
                stack![base, badge_el]
                    .width(Length::Fixed(slot_w))
                    .height(Length::Fixed(slot_h))
                    .boxed()
            } else {
                base
            }
        };
        body_col = body_col.push(
            container(thumb_widget)
                .width(Length::Fill)
                .center_x(Length::Fill)
                .boxed(),
        );
    } else if spec.placeholder_thumbnail {
        let (slot_w, slot_h) = scry_core::compute_catalog_thumb_slot_size(
            metrics.thumb_box,
            spec.thumbnail_dims,
            layout_mode,
        );
        let placeholder = container(crate::icons::icon(
            scry_core::IconId::Image,
            18.0,
            p.text_muted,
        ))
        .width(Length::Fixed(slot_w))
        .height(Length::Fixed(slot_h))
        .center_x(Length::Fixed(slot_w))
        .center_y(Length::Fixed(slot_h))
        .style(move |_| container::Style {
            background: Some(p.bg_input.into()),
            border: iced::Border {
                radius: 4.0.into(),
                width: 1.0,
                color: p.border_subtle,
            },
            ..Default::default()
        })
        .boxed();
        body_col = body_col.push(
            container(placeholder)
                .width(Length::Fill)
                .center_x(Length::Fill)
                .boxed(),
        );
    }

    // 3. Title + teaser inside a clipped fill container so wrapped text never overlaps stats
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
    let mut text_col = column![].spacing(3).width(Length::Fill);
    if let Some(ref title) = spec.title
        && !title.trim().is_empty()
    {
        let title_color = if spec.title_accent {
            p.accent
        } else {
            p.text_primary
        };
        let mut title_widget = text(truncate_chars(title, title_max_chars))
            .size(metrics.title_font_pt)
            .color(title_color)
            .wrapping(Wrapping::WordOrGlyph)
            .width(Length::Fill);
        if !spec.title_normal_weight {
            title_widget = title_widget.font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            });
        }
        text_col = text_col.push(title_widget.boxed());
    }
    let teaser_color = if spec.teaser_is_link {
        p.accent
    } else {
        p.text_secondary
    };
    if !spec.teaser_spans.is_empty() {
        let truncated = scry_core::truncate_rich_spans_chars(&spec.teaser_spans, teaser_max_chars);
        let spans = crate::rich_text::build_iced_rich_text_spans(
            &truncated,
            teaser_color,
            &p,
            false,
        );
        text_col = text_col.push(crate::rich_text::wrap_snapped_rich_text(
            spans,
            metrics.teaser_font_pt,
            teaser_color,
            Wrapping::WordOrGlyph,
            |w| w.width(Length::Fill).boxed(),
        ));
    } else if !spec.teaser.trim().is_empty() {
        text_col = text_col.push(
            text(truncate_chars(&spec.teaser, teaser_max_chars))
                .size(metrics.teaser_font_pt)
                .color(teaser_color)
                .wrapping(Wrapping::WordOrGlyph)
                .width(Length::Fill)
                .boxed(),
        );
    }
    body_col = body_col.push(crate::rich_text::clip_layer(
        container(text_col)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .boxed(),
    ));

    // 4. Bottom stats line (with inline sticky when eyebrow is omitted, plus closed/match indicators)
    if !spec.stats_line.trim().is_empty() {
        let show_sticky_inline = !show_eyebrow_row && spec.is_sticky;
        if show_sticky_inline || spec.is_closed || spec.is_matched {
            let mut stats_row = row![].spacing(4).align_y(Alignment::Center);
            if show_sticky_inline {
                stats_row = stats_row.push(crate::icons::icon(
                    scry_core::IconId::Thumbtack,
                    (metrics.stats_font_pt - 0.5).max(8.5),
                    p.accent_orange,
                ));
            }
            if spec.is_closed {
                stats_row = stats_row.push(crate::icons::icon(
                    scry_core::IconId::Lock,
                    (metrics.stats_font_pt - 0.5).max(8.5),
                    p.danger,
                ));
            }
            stats_row = stats_row.push(
                text(spec.stats_line.clone())
                    .size(metrics.stats_font_pt)
                    .color(p.text_muted)
                    .wrapping(Wrapping::None)
                    .ellipsis(Ellipsis::End)
                    .width(Length::Fill)
                    .boxed(),
            );
            if spec.is_matched {
                let match_fg = contrast_text_on_color(&p, p.match_highlight);
                stats_row = stats_row.push(
                    container(
                        text("MATCH")
                            .size((metrics.stats_font_pt * 0.82).clamp(8.0, 22.0))
                            .color(match_fg)
                            .wrapping(Wrapping::None),
                    )
                    .padding([1, 4])
                    .style(move |_| container::Style {
                        background: Some(p.match_highlight.into()),
                        border: iced::Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    })
                    .boxed(),
                );
            }
            body_col = body_col.push(stats_row.width(Length::Fill).boxed());
        } else {
            body_col = body_col.push(
                text(spec.stats_line.clone())
                    .size(metrics.stats_font_pt)
                    .color(p.text_muted)
                    .wrapping(Wrapping::None)
                    .ellipsis(Ellipsis::End)
                    .width(Length::Fill)
                    .boxed(),
            );
        }
    }

    let card_btn = iced::widget::button(body_col)
        .width(Length::Fixed(metrics.outer_width))
        .height(Length::Fixed(card_h))
        .padding(8)
        .clip(true)
        .style(move |_, status| {
            let bg = if matches!(
                status,
                iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
            ) {
                p.bg_card_hover
            } else {
                p.bg_card
            };
            iced::widget::button::Style {
                background: Some(bg.into()),
                border: iced::Border {
                    color: border_color,
                    width: border_width,
                    radius: 6.0.into(),
                },
                ..Default::default()
            }
        })
        .on_press(on_click);

    let base_card = if let Some(mid) = on_middle_click {
        mouse_area(card_btn).on_middle_press(mid).boxed()
    } else {
        card_btn.boxed()
    };

    if let Some(badge) = hint_badge {
        let badge_overlay = container(crate::hint_mode::view_hint_badge(badge, palette))
            .width(Length::Fixed(metrics.outer_width))
            .height(Length::Fixed(card_h))
            .align_x(iced::alignment::Horizontal::Left)
            .align_y(iced::alignment::Vertical::Top)
            .padding(4)
            .boxed();
        stack![base_card, badge_overlay]
            .width(Length::Fixed(metrics.outer_width))
            .height(Length::Fixed(card_h))
            .boxed()
    } else {
        base_card
    }
}

/// Optional clickable/keyboard-focusable pagination tile appended as the final tile in
/// [`view_catalog_grid`].
pub struct CatalogLoadMoreTile<Message> {
    pub label: String,
    pub loading: bool,
    pub is_focused: bool,
    pub on_press: Option<Message>,
}

/// Configuration for [`view_catalog_grid`].
pub struct CatalogGridViewSpec<'s, 'a, Message, SubKey = ()> {
    pub layout: &'s UniformGridLayout,
    pub metrics: CatalogCardMetrics,
    pub layout_mode: GalleryLayoutMode,
    pub stream: &'s VirtualStream<SubKey>,
    pub cache: &'s Arc<RwLock<MeasuredLayoutCache>>,
    pub geometry_key: u64,
    pub scroller_id: iced::widget::Id,
    pub autoscroll_scope_key: u64,
    pub viewport_height: f32,
    pub focused_item_idx: Option<usize>,
    pub smooth_wheel_scrolling: bool,
    pub header: Option<Element<'a, Message>>,
    pub footer: Option<Element<'a, Message>>,
    pub load_more: Option<CatalogLoadMoreTile<Message>>,
    pub hint_mode: Option<&'s scry_core::HintModeState>,
}

/// Renders a virtualized multi-column [`CatalogGrid`] of uniform [`CatalogTileSpec`] cards using
/// [`view_virtual_grid`] and [`view_catalog_tile`].
///
/// `tile_id` attaches a deterministic `iced::widget::Id` to each tile so `ScrollOp::AlignItem`
/// can scroll to any focused tile on keyboard navigation.
#[allow(clippy::too_many_arguments)]
pub fn view_catalog_grid<'s, 'a, Message: 'a + Clone, SubKey>(
    spec: CatalogGridViewSpec<'s, 'a, Message, SubKey>,
    tiles: &'s [CatalogTileSpec],
    media: &'a MediaCache,
    palette: &AppPalette,
    tile_id: impl Fn(usize, u64) -> iced::widget::Id + 'a,
    on_click: impl Fn(usize, u64) -> Message + 'a,
    on_middle_click: impl Fn(usize, u64) -> Option<Message> + 'a,
    on_scroll: impl Fn(iced::widget::scrollable::Viewport) -> Message + 'a,
) -> Element<'a, Message> {
    let metrics = spec.metrics;
    let layout_mode = spec.layout_mode;
    let p = *palette;
    let load_more = spec.load_more;
    let hint_mode_ref = spec.hint_mode;
    let hint_hash = hint_mode_ref.map_or(0u64, scry_core::HintModeState::state_hash);
    view_virtual_grid(
        VirtualGridSpec {
            layout: spec.layout,
            stream: spec.stream,
            cache: spec.cache,
            geometry_key: spec.geometry_key,
            scroller_id: spec.scroller_id,
            autoscroll_scope_key: spec.autoscroll_scope_key,
            viewport_height: spec.viewport_height,
            overscan_px: 600.0,
            padding: GRID_VIEWPORT_PADDING,
            focused_item_idx: spec.focused_item_idx,
            unvirtualized_row_threshold: 8,
            cache_row_layouts: true,
            center_rows: false,
            smooth_wheel_scrolling: spec.smooth_wheel_scrolling,
            header: spec.header,
            footer: spec.footer,
        },
        |idx| {
            tiles
                .get(idx)
                .map(|t| t.item_key)
                .unwrap_or(scry_core::CATALOG_LOAD_MORE_ITEM_KEY)
        },
        |idx| {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            hint_hash.hash(&mut h);
            if let Some(t) = tiles.get(idx) {
                t.item_key.hash(&mut h);
                t.is_focused.hash(&mut h);
                t.is_matched.hash(&mut h);
                t.is_selected.hash(&mut h);
                t.sensitive_blurred.hash(&mut h);
                t.is_sticky.hash(&mut h);
                t.is_closed.hash(&mut h);
                t.placeholder_thumbnail.hash(&mut h);
                t.title.hash(&mut h);
                t.title_normal_weight.hash(&mut h);
                t.title_accent.hash(&mut h);
                t.teaser.hash(&mut h);
                t.teaser_spans.hash(&mut h);
                t.teaser_is_link.hash(&mut h);
                t.stats_line.hash(&mut h);
                t.header_eyebrow.hash(&mut h);
                t.flair.hash(&mut h);
                t.media_badge.hash(&mut h);
                t.thumbnail.is_some().hash(&mut h);
                let resolved_dims = if let Some(ref key) = t.thumbnail {
                    key.hash(&mut h);
                    t.thumbnail_dims.or_else(|| {
                        media.resolve_full_dimensions(key.clone()).or_else(|| {
                            let handle = media.resolve_handle_nonblocking(key);
                            crate::media::handle_pixel_dimensions(&handle)
                        })
                    })
                } else {
                    t.thumbnail_dims
                };
                resolved_dims.hash(&mut h);
            } else if idx == tiles.len()
                && let Some(lm) = load_more.as_ref()
            {
                lm.label.hash(&mut h);
                lm.loading.hash(&mut h);
                lm.is_focused.hash(&mut h);
            }
            h.finish()
        },
        |idx| {
            if let Some(tile) = tiles.get(idx) {
                let hint_badge = hint_mode_ref.and_then(|hm| {
                    tile.hint_id
                        .as_deref()
                        .and_then(|hid| hm.badge_for(hid))
                });
                let card = view_catalog_tile(
                    tile,
                    metrics,
                    layout_mode,
                    media,
                    &p,
                    hint_badge,
                    on_click(idx, tile.item_key),
                    on_middle_click(idx, tile.item_key),
                );
                container(card).id(tile_id(idx, tile.item_key)).boxed()
            } else if idx == tiles.len()
                && let Some(lm) = load_more.as_ref()
            {
                let icon_el = crate::icons::icon(
                    if lm.loading {
                        scry_core::IconId::Spinner
                    } else {
                        scry_core::IconId::Download
                    },
                    18.0,
                    if lm.loading { p.text_muted } else { p.accent },
                );
                let label_el = text(lm.label.clone())
                    .size(metrics.title_font_pt)
                    .color(if lm.loading { p.text_muted } else { p.text_primary });
                let inner = container(
                    column![icon_el, label_el]
                        .spacing(8)
                        .align_x(iced::Alignment::Center),
                )
                .width(Length::Fixed(metrics.outer_width))
                .height(Length::Fixed(metrics.thumb_box.min(120.0)))
                .center_x(Length::Fixed(metrics.outer_width))
                .center_y(Length::Fixed(metrics.thumb_box.min(120.0)));
                let lm_loading = lm.loading;
                let lm_focused = lm.is_focused;
                let btn = iced::widget::button(inner)
                    .padding(0)
                    .style(move |_theme, status| {
                        let hovered = matches!(status, iced::widget::button::Status::Hovered);
                        iced::widget::button::Style {
                            background: Some(iced::Background::Color(
                                if lm_focused || (hovered && !lm_loading) {
                                    p.bg_card_hover
                                } else {
                                    p.bg_card
                                },
                            )),
                            text_color: p.text_primary,
                            border: iced::Border {
                                color: if lm_focused || (hovered && !lm_loading) {
                                    p.accent
                                } else {
                                    p.border_subtle
                                },
                                width: if lm_focused { 2.0 } else { 1.0 },
                                radius: 6.0.into(),
                            },
                            ..Default::default()
                        }
                    })
                    .on_press_maybe(if lm_loading { None } else { lm.on_press.clone() });
                let lm_card: Element<'a, Message> = if let Some(badge) =
                    hint_mode_ref.and_then(|hm| hm.badge_for("cat:load_more"))
                {
                    let lm_h = metrics.thumb_box.min(120.0);
                    let badge_overlay = container(crate::hint_mode::view_hint_badge(badge, &p))
                        .width(Length::Fixed(metrics.outer_width))
                        .height(Length::Fixed(lm_h))
                        .align_x(iced::alignment::Horizontal::Left)
                        .align_y(iced::alignment::Vertical::Top)
                        .padding(4)
                        .boxed();
                    stack![btn, badge_overlay]
                        .width(Length::Fixed(metrics.outer_width))
                        .height(Length::Fixed(lm_h))
                        .boxed()
                } else {
                    btn.boxed()
                };
                container(lm_card)
                    .id(tile_id(idx, scry_core::CATALOG_LOAD_MORE_ITEM_KEY))
                    .boxed()
            } else {
                iced::widget::Space::new().boxed()
            }
        },
        on_scroll,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use scry_core::compute_catalog_card_metrics;

    #[test]
    fn view_catalog_tile_builds_for_media_and_text_only_specs() {
        let media = MediaCache::new();
        let pal = crate::theme::DARK_PALETTE;
        let metrics = compute_catalog_card_metrics(1.0);
        let text_tile = CatalogTileSpec {
            item_key: 1,
            thumbnail: None,
            thumbnail_dims: None,
            media_badge: None,
            sensitive_blurred: false,
            header_eyebrow: Some("r/rust · 1h".to_string()),
            title: Some("Text-only post".to_string()),
            title_normal_weight: true,
            flair: Some("Discussion".to_string()),
            teaser: "Long body snippet without a thumbnail.".to_string(),
            teaser_is_link: false,
            stats_line: "▲ 120 · 14 comments".to_string(),
            is_focused: true,
            is_matched: false,
            is_selected: false,
            is_sticky: true,
            hint_id: None,
            ..Default::default()
        };
        let _el = view_catalog_tile(
            &text_tile,
            metrics,
            GalleryLayoutMode::Tight,
            &media,
            &pal,
            None,
            1u64,
            Some(2u64),
        );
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

    #[test]
    fn catalog_grid_relayouts_when_thumbnail_replaces_placeholder_or_decodes_without_focus_change() {
        use iced::advanced::Widget as _;
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::Headless;
        use iced::advanced::widget::Tree;
        use iced::Size;

        fn collect_leaf_sizes(node: &Tree, out: &mut Vec<(f32, f32)>) {
            if node.children.is_empty() {
                out.push((node.size.width, node.size.height));
            } else {
                for child in &node.children {
                    collect_leaf_sizes(child, out);
                }
            }
        }

        let renderer = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            None,
        ))
        .expect("headless iced renderer");
        let pal = crate::theme::DARK_PALETTE;
        let metrics = compute_catalog_card_metrics(1.0);
        let cache = Arc::new(RwLock::new(MeasuredLayoutCache::default()));
        let stream: VirtualStream<()> = VirtualStream::default();

        let key2 = scry_core::MediaKey::ephemeral("repro_thumb_2");
        // Build 40 tiles (> unvirtualized_row_threshold = 8 rows at 4 cols) so KeyedVirtualColumn
        // runs with `cache_row_layouts: true`, matching real Chan catalogs (150+ threads).
        let mut tiles: Vec<CatalogTileSpec> = (0..40u64)
            .map(|i| CatalogTileSpec {
                item_key: 1000 + i,
                thumbnail: (i == 2).then(|| key2.clone()),
                placeholder_thumbnail: i != 2,
                thumbnail_dims: (i != 2).then_some((250, 140)),
                title: Some(format!("Thread #{i}")),
                teaser: "Some catalog body teaser text".to_string(),
                stats_line: "R: 12 / I: 4".to_string(),
                is_focused: i == 0,
                ..Default::default()
            })
            .collect();

        let media = MediaCache::new();
        let make_grid = |tiles: &[CatalogTileSpec], focused_idx: usize| -> Element<'_, u64> {
            let layout = UniformGridLayout::from_item_heights(
                tiles.len(),
                800.0,
                metrics.outer_width,
                scry_core::GRID_CARD_GAP,
                scry_core::GRID_CARD_GAP,
                |idx| compute_catalog_tile_height(&tiles[idx], metrics, GalleryLayoutMode::Tight),
            );
            view_catalog_grid(
                CatalogGridViewSpec {
                    layout: &layout,
                    metrics,
                    layout_mode: GalleryLayoutMode::Tight,
                    stream: &stream,
                    cache: &cache,
                    geometry_key: 42,
                    scroller_id: iced::widget::Id::new("repro_cat_scroller"),
                    autoscroll_scope_key: 1,
                    viewport_height: 900.0,
                    focused_item_idx: Some(focused_idx),
                    smooth_wheel_scrolling: false,
                    header: None,
                    footer: None,
                    load_more: None,
                    hint_mode: None,
                },
                tiles,
                &media,
                &pal,
                |_, k| iced::widget::Id::from(format!("tile_{k}")),
                |_, k| k,
                |_, _| None,
                |_| 0u64,
            )
        };

        let limits = Limits::new(Size::ZERO, Size::new(832.0, 900.0));
        let mut tree = Tree::empty();

        // Frame 1: tile 1 has placeholder_thumbnail = true (18x18 icon leaf);
        // tile 2 has thumbnail = Some(key2) with thumbnail_dims = None and no decoded bytes yet.
        {
            let mut el = make_grid(&tiles, 0);
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
        }

        // Now both thumbnails finish downloading and decode to 250x140 (slot 150x84).
        let png_bytes = {
            let img = ::image::RgbaImage::from_pixel(250, 140, ::image::Rgba([200, 50, 50, 255]));
            let mut buf = Vec::new();
            ::image::DynamicImage::ImageRgba8(img)
                .write_to(&mut std::io::Cursor::new(&mut buf), ::image::ImageFormat::Png)
                .expect("encode png");
            buf
        };
        let key1 = scry_core::MediaKey::ephemeral("repro_thumb_1");
        if let Ok(mut guard) = media.store().private_bytes().write() {
            guard.insert("repro_thumb_1".to_string(), Arc::from(png_bytes.clone()));
            guard.insert("repro_thumb_2".to_string(), Arc::from(png_bytes));
        }
        media.invalidate_handle(key2.clone());
        let _ = media.resolve_handle(&key1);
        let _ = media.resolve_handle(&key2);
        tiles[1].thumbnail = Some(key1);
        tiles[1].placeholder_thumbnail = false;

        // Frame 2: thumbnails arrived, focus has NOT moved yet (still on tile 0).
        let leaves_frame2 = {
            let mut el = make_grid(&tiles, 0);
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
            let mut leaves = Vec::new();
            collect_leaf_sizes(&tree, &mut leaves);
            leaves
        };

        // Both tile 1 and tile 2 MUST already have their full 150x84 thumbnail layout on Frame 2!
        let full_thumb_count = leaves_frame2
            .iter()
            .filter(|&&(w, h)| (w - 150.0).abs() < 0.5 && (h - 84.0).abs() < 1.0)
            .count();
        assert_eq!(
            full_thumb_count, 2,
            "Both tile 1 (placeholder->thumb) and tile 2 (decoded dims) must immediately lay out at 150x84 before j/k focus change"
        );

        // Frame 3: press `j` -> focus moves from tile 0 to tile 1; no thumbnail may change size!
        tiles[0].is_focused = false;
        tiles[1].is_focused = true;
        let leaves_frame3 = {
            let mut el = make_grid(&tiles, 1);
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
            let mut leaves = Vec::new();
            collect_leaf_sizes(&tree, &mut leaves);
            leaves
        };

        assert_eq!(
            leaves_frame2, leaves_frame3,
            "Thumbnails must not change size when pressing j/k to focus another tile"
        );

        // Frame 4: sensitive_blurred landscape tile in Tight mode must use fitted 150x84 slot
        // matching compute_catalog_tile_height (never hardcoded 150x150).
        tiles[1].sensitive_blurred = true;
        tiles[1].is_focused = false;
        tiles[0].is_focused = true;
        let leaves_frame4 = {
            let mut el = make_grid(&tiles, 0);
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
            let mut leaves = Vec::new();
            collect_leaf_sizes(&tree, &mut leaves);
            leaves
        };
        assert!(
            !leaves_frame4
                .iter()
                .any(|&(w, h)| (w - 150.0).abs() < 0.5 && (h - 150.0).abs() < 0.5),
            "Landscape sensitive_blurred tile in Tight mode must not inflate to 150x150"
        );

        // Frame 5: live refresh mutates stats_line & title on col 1 while col 0 stays pinned
        // (same total_count, same geometry_key) -> row_key must invalidate and re-layout text!
        tiles[1].sensitive_blurred = false;
        tiles[1].title = Some(
            "Updated Long Title After Live Refresh That Wraps Across Two Visual Lines".to_string(),
        );
        tiles[1].stats_line = "R: 350 / I: 99".to_string();
        let leaves_frame5 = {
            let mut el = make_grid(&tiles, 0);
            tree.diff(&mut el);
            el.layout(&mut tree, &renderer, &limits);
            let mut leaves = Vec::new();
            collect_leaf_sizes(&tree, &mut leaves);
            leaves
        };
        assert_ne!(
            leaves_frame2, leaves_frame5,
            "Live catalog refresh updating title/stats_line must re-layout row without focus change"
        );
    }

    #[test]
    fn catalog_tile_underlined_teaser_never_bleeds_into_stats_line() {
        use iced::advanced::Widget as _;
        use iced::advanced::layout::Limits;
        use iced::advanced::renderer::{self, Headless};
        use iced::advanced::widget::Tree;
        use iced::{Rectangle, Size};

        let mut renderer = iced::futures::executor::block_on(<iced::Renderer as Headless>::new(
            iced::advanced::renderer::Settings::default(),
            Some("vello-cpu"),
        ))
        .expect("headless iced vello-cpu renderer");
        let media = MediaCache::new();
        let pal = crate::theme::DARK_PALETTE;
        let metrics = compute_catalog_card_metrics(1.0);
        let quote_col = crate::rich_text::rich_quote_link_color(&pal);
        let [qr, qg, qb, _] = quote_col.into_rgba8();

        // Build overflowing teaser_spans packed with underlined QuoteLink lines so the text
        // overflows past the teaser box into the stats_line band at the bottom of the tile.
        let mut teaser_spans = Vec::new();
        for i in 0..10 {
            if i > 0 {
                teaser_spans.push(scry_core::RichTextSpan::plain("\n"));
            }
            teaser_spans.push(
                scry_core::RichTextSpan::styled(
                    format!(">>12345678{i} https://example.com/long/{i}"),
                    scry_core::RichTextStyle::QuoteLink,
                )
                .with_underline(true),
            );
        }
        let tile = CatalogTileSpec {
            item_key: 42,
            placeholder_thumbnail: true,
            title: Some("Subject Line".to_string()),
            title_accent: true,
            teaser: ">>123456780\n".repeat(10),
            teaser_spans,
            stats_line: "R: 42 / I: 12".to_string(),
            ..Default::default()
        };

        for mode in [GalleryLayoutMode::Fixed, GalleryLayoutMode::Tight] {
            let card_h = compute_catalog_tile_height(&tile, metrics, mode);
            let vp = Size::new(metrics.outer_width.ceil(), card_h.ceil());
            let mut el = view_catalog_tile(&tile, metrics, mode, &media, &pal, None, 1u64, None);
            let mut tree = Tree::empty();
            tree.diff(&mut el);
            let limits = Limits::new(Size::ZERO, vp);
            el.layout(&mut tree, &renderer, &limits);
            let layout = iced::advanced::Layout::new(tree.size);
            let bounds = Rectangle::with_size(vp);
            el.draw(
                &tree,
                &mut renderer,
                &iced::Theme::Dark,
                &renderer::Style {
                    text_color: pal.text_primary,
                },
                layout,
                iced::advanced::mouse::Cursor::Unavailable,
                &bounds,
            );
            let rgba = renderer.screenshot(
                iced::Size::new(vp.width as u32, vp.height as u32),
                1.0,
                pal.bg_card,
            );
            let w = vp.width as usize;
            let h = vp.height as usize;
            // Positive control: underlined QuoteLink spans must actually render inside the teaser
            // region above `stats_y_start`, while zero quote-colored pixels may bleed into the
            // bottom `stats_line` band.
            let count_quote_px = |y_range: std::ops::Range<usize>| -> usize {
                let mut count = 0usize;
                for y in y_range {
                    for x in 4..w.saturating_sub(4) {
                        let idx = (y * w + x) * 4;
                        let (r, g, b) = (rgba[idx], rgba[idx + 1], rgba[idx + 2]);
                        if r.abs_diff(qr) <= 35 && g.abs_diff(qg) <= 35 && b.abs_diff(qb) <= 35 {
                            count += 1;
                        }
                    }
                }
                count
            };
            let stats_y_start = h.saturating_sub(24);
            let stats_y_end = h.saturating_sub(6);
            let quote_px_in_teaser = count_quote_px((metrics.thumb_box as usize)..stats_y_start);
            assert!(
                quote_px_in_teaser > 50,
                "mode={mode:?}: positive control failed — expected >50 quote-colored pixels in teaser band, got {quote_px_in_teaser}"
            );
            let quote_px_in_stats = count_quote_px(stats_y_start..stats_y_end);
            assert_eq!(
                quote_px_in_stats, 0,
                "mode={mode:?}: underlined teaser spans must NOT bleed into stats_line band (found {quote_px_in_stats} quote-colored pixels in y={stats_y_start}..{stats_y_end})"
            );
        }
    }
}
