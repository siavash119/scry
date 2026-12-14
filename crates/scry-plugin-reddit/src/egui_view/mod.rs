//! `egui` `0.37` [`PluginView<RedditCore>`] implementation (`RedditEguiView`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{CornerRadius, Frame, Margin, RichText, Stroke};
use scry_core::{
    CardMediaTileKind, CardPadding, CardWidthMode, MIN_NESTED_CARD_WIDTH_PX,
    NESTED_CARD_RAIL_INDENT_PX, NestedCardWidthTree, TabId, TabViewCache, TimestampDisplayMode,
    VIRTUAL_STREAM_CARD_SPACING, VIRTUAL_STREAM_SENTINEL_START, child_nested_avail_width,
    compute_nested_card_outer_width, nested_card_rail_overhead,
};
use scry_egui::{
    AppPalette, AuthRecoveryBanner, CardMediaGrid, CardMediaGridTile, CardSlotRects,
    CustomColorsExt, EguiViewContext, EguiVirtualStreamState, IntoRegisteredPlugin,
    OffscreenRenderOptions, OffscreenScreenshotRenderer, PluginSnapshot, PluginView,
    RegisteredPluginBundle, RenderedScreenshot, UniversalCard, compute_egui_stream_geometry_key,
    render_egui_offscreen_with_options, show_nested_card_rail, show_nested_card_rail_with_indent,
};
use scry_runtime::{MediaStore, ScrollIntent, SharedPrivateBytes};

use crate::core::card_spec::{
    RedditCardSpec, RedditCardTone, RedditHeaderItem, RedditMediaGrid, RedditNestedCardNode,
    min_readable_nested_comment_width_px,
};
use crate::core::{RedditCore, RedditMessage, RedditScreenshotJob, RedditTabSession};
use crate::model::route::{
    RedditCommentSort, RedditListingSort, RedditRoute, RedditSearchSort, RedditTimeRange,
    RedditUserTab,
};

const LOAD_MORE_ITEM_KEY: u64 = VIRTUAL_STREAM_SENTINEL_START - 1;

#[derive(Default)]
struct RedditEguiTabCache {
    stream: EguiVirtualStreamState<String>,
    catalog_scroll: scry_egui::EguiScrollSurface,
    last_viewport: Option<(f32, f32)>,
}

#[derive(Default)]
pub struct RedditEguiView {
    tabs: TabViewCache<RedditEguiTabCache>,
}

impl RedditEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the per-tab [`EguiVirtualStreamState`] if this tab has been viewed.
    pub fn stream_state(&self, tab_id: TabId) -> Option<&EguiVirtualStreamState<String>> {
        self.tabs.get(tab_id).map(|t| &t.stream)
    }

    fn ensure_tab_mut(&mut self, tab_id: TabId, is_private: bool) -> &mut RedditEguiTabCache {
        self.tabs
            .get_or_insert_with(tab_id, is_private, RedditEguiTabCache::default)
    }

    fn compute_state_hash(
        core: &RedditCore,
        route: &RedditRoute,
        sess: &RedditTabSession,
        timestamp_mode: TimestampDisplayMode,
        has_load_more: bool,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        route.hash(&mut h);
        let mode_tag: u8 = match sess.effective_thread_view_mode(&core.settings) {
            crate::model::RedditThreadViewMode::Threaded => 0,
            crate::model::RedditThreadViewMode::Flat => 1,
        };
        mode_tag.hash(&mut h);
        core.settings.max_comment_indent_depth.hash(&mut h);
        sess.filter_query.hash(&mut h);
        sess.collapsed_comments.len().hash(&mut h);
        let collapsed_xor: u64 = sess.collapsed_comments.iter().fold(0u64, |acc, id| {
            let mut ih = std::collections::hash_map::DefaultHasher::new();
            id.hash(&mut ih);
            acc ^ ih.finish()
        });
        collapsed_xor.hash(&mut h);
        sess.flat_expanded_replies_hash().hash(&mut h);
        sess.revealed_sensitive.len().hash(&mut h);
        sess.revealed_stubs.len().hash(&mut h);
        sess.stream.layout_geometry_hash().hash(&mut h);
        timestamp_mode.hash(&mut h);
        has_load_more.hash(&mut h);
        if let Some(ref tree) = sess.thread {
            tree.submission.id.hash(&mut h);
            tree.roots.len().hash(&mut h);
        }
        if let Some(ref page) = sess.listing {
            page.submissions.len().hash(&mut h);
        }
        h.finish()
    }
}

impl IntoRegisteredPlugin for RedditCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, RedditEguiView::new())
    }
}

fn scaled_pt(base: f32, font_scale: f32) -> f32 {
    (base * font_scale).clamp(8.0, 48.0)
}

fn tone_color(tone: RedditCardTone, p: &AppPalette) -> egui::Color32 {
    match tone {
        RedditCardTone::Primary => p.text_primary,
        RedditCardTone::Secondary => p.text_secondary,
        RedditCardTone::Muted | RedditCardTone::Neutral => p.text_muted,
        RedditCardTone::Accent => p.accent,
        RedditCardTone::Success => p.accent_green,
        RedditCardTone::Warning => p.accent_orange,
        RedditCardTone::Danger => p.danger,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_reddit_media_grid(
    ui: &mut egui::Ui,
    tab_id: TabId,
    item_key: u64,
    grid: &RedditMediaGrid,
    sess: &RedditTabSession,
    store: &MediaStore,
    avail_w: f32,
    p: &AppPalette,
    emit: &mut dyn FnMut(RedditMessage),
) {
    let mut card_grid = CardMediaGrid::for_item(item_key)
        .tab_id(Some(tab_id))
        .layout_bounds(avail_w.max(200.0), 520.0)
        .after_body(true);
    let mut tile_meta: Vec<(String, bool, bool)> = Vec::new();
    for tile in grid.tiles.iter().take(4) {
        let tk = sess.media_key_for_url(&tile.thumb_key);
        let fk = tile
            .full_key
            .as_deref()
            .and_then(|u| sess.media_key_for_url(u))
            .or_else(|| tk.clone());
        let kind = if tile.is_video {
            CardMediaTileKind::Video
        } else if tile.is_gif {
            CardMediaTileKind::Gif
        } else {
            CardMediaTileKind::Image
        };
        let dims = tile.width.zip(tile.height);
        let full_url = tile
            .full_key
            .clone()
            .unwrap_or_else(|| tile.thumb_key.clone());
        tile_meta.push((full_url, tile.is_video, tile.is_external_link));
        let mut t = CardMediaGridTile::new()
            .thumbnail_maybe(tk)
            .full_media_maybe(fk)
            .thumbnail_dims(dims)
            .natural_dims(dims)
            .kind(kind)
            .expansion_mode(grid.expansion_mode)
            .sensitive_blurred(grid.sensitive_blurred);
        if let Some(badge) = &tile.badge {
            t = t.badge_label(badge.clone());
        }
        card_grid = card_grid.push_tile(t);
    }

    let g_resp = card_grid.show(ui, store, p);
    for (idx, tile_resp) in g_resp.tiles.iter().enumerate() {
        if tile_resp.reveal_sensitive_clicked {
            emit(RedditMessage::RevealSensitive {
                tab_id,
                submission_id: grid.submission_id.clone(),
            });
        } else if tile_resp.toggle_zoom_clicked
            && let Some((full_url, false, false)) = tile_meta.get(idx)
        {
            emit(RedditMessage::ToggleMediaZoom {
                tab_id,
                item_key,
                full_url: full_url.clone(),
            });
        } else if tile_resp.clicked
            && let Some((full_url, is_video, is_external_link)) = tile_meta.get(idx)
        {
            if *is_external_link {
                emit(RedditMessage::OpenLink {
                    tab_id,
                    target: crate::RedditLinkTarget::ExternalUrl(full_url.clone()),
                });
            } else {
                emit(RedditMessage::ActivateMediaTile {
                    tab_id,
                    item_key,
                    full_url: full_url.clone(),
                    is_video: *is_video,
                });
            }
        }
    }
}

const ROOT_CARD_PADDING: CardPadding = CardPadding {
    top: 10.0,
    right: 12.0,
    bottom: 10.0,
    left: 12.0,
};

const NESTED_CARD_PADDING: CardPadding = CardPadding {
    top: 8.0,
    right: 10.0,
    bottom: 8.0,
    left: 10.0,
};

fn egui_reddit_card_outer_width(spec: &RedditCardSpec, stream_avail_w: f32, font_scale: f32) -> f32 {
    let indent_px = (f32::from(spec.nesting_depth) * NESTED_CARD_RAIL_INDENT_PX).min(120.0);
    let avail_w = child_nested_avail_width(stream_avail_w, indent_px);
    let own_tight_w = if spec.width_mode == CardWidthMode::Tight {
        spec.tight_width_px(avail_w, font_scale)
    } else {
        0.0
    };
    compute_nested_card_outer_width(
        spec.width_mode,
        spec.max_width_px,
        avail_w,
        own_tight_w,
        0.0,
        0.0,
    )
}

fn resolve_egui_reddit_nested_widths(
    root: &RedditNestedCardNode,
    stream_avail_w: f32,
    max_visual_depth: u16,
    font_scale: f32,
) -> NestedCardWidthTree {
    let root_rail_overhead =
        nested_card_rail_overhead(ROOT_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    let nested_rail_overhead =
        nested_card_rail_overhead(NESTED_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    crate::core::card_spec::resolve_reddit_nested_tree_widths(
        root,
        stream_avail_w,
        max_visual_depth,
        root_rail_overhead,
        nested_rail_overhead,
        font_scale,
    )
}

fn render_egui_reddit_header_items(
    ui: &mut egui::Ui,
    header_items: &[RedditHeaderItem],
    badge_pt: f32,
    header_pt: f32,
    p: &AppPalette,
) {
    for item in header_items {
        match item {
            RedditHeaderItem::Badge { label, tone } => {
                scry_egui::universal_card_colored_pill(
                    ui,
                    label,
                    badge_pt,
                    egui::vec2(8.0, 4.0),
                    4,
                    p.bg_input,
                    Stroke::new(1.0, p.border_color),
                    tone_color(*tone, p),
                );
            }
            RedditHeaderItem::Text { text, tone, bold } => {
                let mut rt = RichText::new(text)
                    .size(header_pt)
                    .color(tone_color(*tone, p));
                if *bold {
                    rt = rt.strong();
                }
                ui.label(rt);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_reddit_body_spans(
    ui: &mut egui::Ui,
    tab_id: TabId,
    item_key: u64,
    spans: &[scry_core::RichTextSpan<crate::core::card_spec::RedditLinkTarget>],
    body_pt: f32,
    for_screenshot: bool,
    p: &AppPalette,
    pending_msgs: &RefCell<Vec<RedditMessage>>,
) {
    let widget_id = egui::Id::unique(("reddit_rich_body", tab_id, item_key));
    if let Some(scry_egui::RichTextInteraction::PrimaryClick(target)) =
        scry_egui::show_selectable_rich_text::<u64, crate::core::card_spec::RedditLinkTarget>(
            ui,
            widget_id,
            None,
            None,
            item_key,
            0,
            body_pt,
            p,
            !for_screenshot,
            false,
            for_screenshot,
            |wrap_w, eff_pt| {
                scry_egui::build_rich_text_layout_job(spans, wrap_w, eff_pt, p.text_primary, p)
            },
        )
        && let Ok(mut q) = pending_msgs.try_borrow_mut()
    {
        q.push(RedditMessage::OpenLink { tab_id, target });
    }
}

fn egui_scaled_card_button(
    ui: &mut egui::Ui,
    label: &str,
    font_size: f32,
    pad: egui::Vec2,
    p: &AppPalette,
) -> egui::Response {
    let prev_widgets = ui.visuals().widgets.clone();
    let prev_pad = ui.spacing().button_padding;
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = p.bg_card;
        w.inactive.bg_fill = p.bg_card;
        w.inactive.bg_stroke = Stroke::new(1.0, p.border_color);
        w.inactive.fg_stroke.color = p.text_primary;
        w.hovered.weak_bg_fill = p.bg_card_hover;
        w.hovered.bg_fill = p.bg_card_hover;
        w.hovered.bg_stroke = Stroke::new(1.0, p.accent);
        w.hovered.fg_stroke.color = p.text_primary;
        w.hovered.expansion = 0.0;
        w.active.weak_bg_fill = p.bg_card_hover;
        w.active.bg_fill = p.bg_card_hover;
        w.active.bg_stroke = Stroke::new(1.0, p.accent);
        w.active.fg_stroke.color = p.text_primary;
        w.active.expansion = 0.0;
    }
    ui.spacing_mut().button_padding = pad;
    let resp = ui.add(
        egui::Button::new(RichText::new(label).size(font_size))
            .corner_radius(CornerRadius::same(4)),
    );
    ui.visuals_mut().widgets = prev_widgets;
    ui.spacing_mut().button_padding = prev_pad;
    resp
}

#[allow(clippy::too_many_arguments)]
fn render_egui_reddit_footer(
    ui: &mut egui::Ui,
    tab_id: TabId,
    item_key: u64,
    spec: &RedditCardSpec,
    sess: &RedditTabSession,
    badge_pt: f32,
    quote_meta_pt: f32,
    quote_body_pt: f32,
    for_screenshot: bool,
    p: &AppPalette,
    pending_msgs: &RefCell<Vec<RedditMessage>>,
) {
    let save_media_action = if !for_screenshot {
        spec.media_grid.as_ref().and_then(|grid| {
            let active_idx = sess.stream.active_root_attachment(item_key, grid.tiles.len());
            let tile = grid.tiles.get(active_idx).or_else(|| grid.tiles.first())?;
            let url = tile
                .full_key
                .clone()
                .unwrap_or_else(|| tile.thumb_key.clone());
            let suggested_name = crate::core::suggested_media_filename(
                &grid.subreddit,
                &grid.submission_id,
                active_idx,
                &url,
            );
            Some((url, suggested_name))
        })
    } else {
        None
    };

    if let Some(quote) = &spec.embedded_quote {
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new(&quote.author_label)
                            .size(quote_meta_pt)
                            .color(p.accent),
                    );
                    if !quote.timestamp_label.is_empty() {
                        ui.label(
                            RichText::new(&quote.timestamp_label)
                                .size(quote_meta_pt)
                                .color(p.text_muted),
                        );
                    }
                });
                if !quote.body_spans.is_empty()
                    && let Some(scry_egui::RichTextInteraction::PrimaryClick(target)) =
                        scry_egui::show_selectable_rich_text::<
                            u64,
                            crate::core::card_spec::RedditLinkTarget,
                        >(
                            ui,
                            egui::Id::unique(("reddit_rich_quote", tab_id, item_key)),
                            None,
                            None,
                            item_key,
                            0,
                            quote_body_pt,
                            p,
                            !for_screenshot,
                            false,
                            for_screenshot,
                            |wrap_w, eff_pt| {
                                scry_egui::build_rich_text_layout_job(
                                    &quote.body_spans,
                                    wrap_w,
                                    eff_pt,
                                    p.text_secondary,
                                    p,
                                )
                            },
                        )
                    && let Ok(mut q) = pending_msgs.try_borrow_mut()
                {
                    q.push(RedditMessage::OpenLink { tab_id, target });
                }
                if let Some(meta) = &quote.meta_label {
                    ui.label(
                        RichText::new(meta)
                            .size(quote_meta_pt)
                            .color(p.text_muted),
                    );
                }
            });
        if !spec.footer_pills.is_empty() || save_media_action.is_some() {
            ui.add_space(4.0);
        }
    }

    if !spec.footer_pills.is_empty() || save_media_action.is_some() {
        ui.horizontal_wrapped(|ui| {
            for pill in &spec.footer_pills {
                if let Some(target) = &pill.action
                    && !for_screenshot
                {
                    if egui_scaled_card_button(
                        ui,
                        &pill.label,
                        badge_pt,
                        egui::vec2(8.0, 4.0),
                        p,
                    )
                    .clicked()
                        && let Ok(mut q) = pending_msgs.try_borrow_mut()
                    {
                        q.push(RedditMessage::OpenLink {
                            tab_id,
                            target: target.clone(),
                        });
                    }
                } else {
                    let _ = scry_egui::universal_card_colored_pill(
                        ui,
                        &pill.label,
                        badge_pt,
                        egui::vec2(8.0, 4.0),
                        4,
                        p.bg_input,
                        Stroke::new(1.0, p.border_color),
                        p.text_secondary,
                    );
                }
            }
            if let Some((url, suggested_name)) = save_media_action
                && scry_egui::icons::egui_ghost_icon_button(
                    ui,
                    scry_core::IconId::Download,
                    badge_pt,
                    p,
                    None,
                    "Save Media As…",
                )
                .clicked()
                && let Ok(mut q) = pending_msgs.try_borrow_mut()
            {
                q.push(RedditMessage::SaveMedia {
                    tab_id,
                    url,
                    suggested_name,
                    save_as: true,
                });
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_reddit_card(
    ui: &mut egui::Ui,
    tab_id: TabId,
    item_key: u64,
    spec: &RedditCardSpec,
    sess: &RedditTabSession,
    store: &MediaStore,
    font_scale: f32,
    for_screenshot: bool,
    hint_mode: Option<&scry_core::HintModeState>,
    p: &AppPalette,
    emit: &mut dyn FnMut(RedditMessage),
) -> CardSlotRects {
    let badge_pt = scaled_pt(11.0, font_scale);
    let header_pt = scaled_pt(12.0, font_scale);
    let body_pt = scaled_pt(13.0, font_scale);
    let quote_meta_pt = scaled_pt(11.0, font_scale);
    let quote_body_pt = scaled_pt(12.0, font_scale);
    let indent_px = (f32::from(spec.nesting_depth) * NESTED_CARD_RAIL_INDENT_PX).min(120.0);
    let avail_w = ui.available_width().max(MIN_NESTED_CARD_WIDTH_PX);
    let outer_w = egui_reddit_card_outer_width(spec, avail_w, font_scale);
    let semantic_border = if spec.is_selected && !for_screenshot {
        Some((p.accent_green, 1.0))
    } else {
        None
    };

    let pending_msgs: RefCell<Vec<RedditMessage>> = RefCell::new(Vec::new());
    let pending_ref = &pending_msgs;

    let mut card = UniversalCard::new(item_key as usize, p)
        .outer_width(Some(outer_w))
        .padding(ROOT_CARD_PADDING)
        .font_scale(font_scale)
        .focused(spec.is_focused)
        .for_screenshot(for_screenshot)
        .semantic_border(semantic_border);

    if !spec.header_items.is_empty() {
        let header_items = &spec.header_items;
        card = card.header_left(move |ui| {
            render_egui_reddit_header_items(ui, header_items, badge_pt, header_pt, p);
        });
    }

    if !spec.body_spans.is_empty() {
        let mut link_idx = 0usize;
        let hinted_spans = scry_core::inject_hint_badges_in_spans(
            spec.body_spans.clone(),
            (!for_screenshot).then_some(hint_mode).flatten(),
            |_| {
                let id = format!("reddit:span:{item_key}:{link_idx}");
                link_idx += 1;
                Some(id)
            },
        );
        card = card.body(move |ui| {
            render_egui_reddit_body_spans(
                ui,
                tab_id,
                item_key,
                &hinted_spans,
                body_pt,
                for_screenshot,
                p,
                pending_ref,
            );
        });
    }

    if let Some(grid) = &spec.media_grid {
        let media_w = (outer_w - ROOT_CARD_PADDING.left - ROOT_CARD_PADDING.right - 2.0).max(200.0);
        card = card.media_after_body(move |ui| {
            let mut push_msg = |m: RedditMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            render_egui_reddit_media_grid(
                ui,
                tab_id,
                item_key,
                grid,
                sess,
                store,
                media_w,
                p,
                &mut push_msg,
            );
        });
    }

    let has_save_media =
        !for_screenshot && spec.media_grid.as_ref().is_some_and(|g| !g.tiles.is_empty());
    if spec.embedded_quote.is_some() || !spec.footer_pills.is_empty() || has_save_media {
        card = card.footer(move |ui| {
            render_egui_reddit_footer(
                ui,
                tab_id,
                item_key,
                spec,
                sess,
                badge_pt,
                quote_meta_pt,
                quote_body_pt,
                for_screenshot,
                p,
                pending_ref,
            );
        });
    }

    let resp = if indent_px > 0.0 {
        show_nested_card_rail_with_indent(
            ui,
            indent_px,
            spec.is_focused,
            for_screenshot,
            p,
            |ui| card.show(ui),
        )
        .inner
    } else {
        card.show(ui)
    };

    for msg in pending_msgs.into_inner() {
        emit(msg);
    }

    CardSlotRects {
        card_rect: resp.card_rect,
        body_rect: resp.body_rect,
        media_rect: resp.media_rect,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_nested_node(
    ui: &mut egui::Ui,
    tab_id: TabId,
    row_idx: usize,
    node: &RedditNestedCardNode,
    width_tree: Option<&NestedCardWidthTree>,
    sess: &RedditTabSession,
    store: &MediaStore,
    visual_depth: u16,
    max_visual_depth: u16,
    avail_width: f32,
    nested_slots: &mut Vec<(u64, CardSlotRects)>,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    emit: &mut dyn FnMut(RedditMessage),
) -> CardSlotRects {
    let badge_pt = scaled_pt(11.0, font_scale);
    let header_pt = scaled_pt(12.0, font_scale);
    let body_pt = scaled_pt(13.0, font_scale);
    let quote_meta_pt = scaled_pt(11.0, font_scale);
    let quote_body_pt = scaled_pt(12.0, font_scale);

    let avail_w = avail_width.max(MIN_NESTED_CARD_WIDTH_PX);
    let computed_tree = if width_tree.is_none() {
        Some(resolve_egui_reddit_nested_widths(
            node,
            avail_w,
            max_visual_depth.saturating_sub(visual_depth),
            font_scale,
        ))
    } else {
        None
    };
    let active_tree = width_tree.or(computed_tree.as_ref());
    let outer_w = active_tree.map_or_else(
        || egui_reddit_card_outer_width(&node.spec, avail_w, font_scale),
        |t| t.outer_width,
    );

    let is_nested = visual_depth > 0;
    let padding = if is_nested {
        NESTED_CARD_PADDING
    } else {
        ROOT_CARD_PADDING
    };
    let bg_override = if !is_nested {
        None
    } else if visual_depth.is_multiple_of(2) {
        Some(p.bg_input_alt)
    } else {
        Some(p.bg_input)
    };
    let depth_border_col = match node.raw_depth % 4 {
        1 => p.accent,
        2 => p.accent_orange,
        3 => p.accent_green,
        _ => p.border_subtle,
    };
    let semantic_border = if node.spec.is_selected && !for_screenshot {
        Some((p.accent_green, 1.0))
    } else if is_nested {
        Some((depth_border_col, 1.0))
    } else {
        None
    };

    let rail_overhead = nested_card_rail_overhead(padding, NESTED_CARD_RAIL_INDENT_PX);
    let min_readable_w = min_readable_nested_comment_width_px(font_scale);
    let can_indent_children =
        visual_depth < max_visual_depth && (avail_w - rail_overhead) >= min_readable_w;

    let pending_msgs: RefCell<Vec<RedditMessage>> = RefCell::new(Vec::new());
    let pending_ref = &pending_msgs;
    let child_slots: RefCell<Vec<(u64, CardSlotRects)>> = RefCell::new(Vec::new());
    let child_slots_ref = &child_slots;

    let mut card = UniversalCard::new(row_idx, p)
        .outer_width(Some(outer_w))
        .padding(padding)
        .font_scale(font_scale)
        .focused(node.spec.is_focused)
        .for_screenshot(for_screenshot)
        .background_override(bg_override)
        .semantic_border(semantic_border);

    if !node.spec.header_items.is_empty() {
        let header_items = &node.spec.header_items;
        card = card.header_left(move |ui| {
            render_egui_reddit_header_items(ui, header_items, badge_pt, header_pt, p);
        });
    }

    if !node.spec.body_spans.is_empty() {
        let body_spans = &node.spec.body_spans;
        let body_item_key = node.item_key;
        card = card.body(move |ui| {
            render_egui_reddit_body_spans(
                ui,
                tab_id,
                body_item_key,
                body_spans,
                body_pt,
                for_screenshot,
                p,
                pending_ref,
            );
        });
    }

    if let Some(grid) = &node.spec.media_grid {
        let media_w = (outer_w - padding.left - padding.right - 2.0).max(200.0);
        let item_key = node.item_key;
        card = card.media_after_body(move |ui| {
            let mut push_msg = |m: RedditMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            render_egui_reddit_media_grid(
                ui,
                tab_id,
                item_key,
                grid,
                sess,
                store,
                media_w,
                p,
                &mut push_msg,
            );
        });
    }

    let has_save_media = !for_screenshot
        && node
            .spec
            .media_grid
            .as_ref()
            .is_some_and(|g| !g.tiles.is_empty());
    if node.spec.embedded_quote.is_some() || !node.spec.footer_pills.is_empty() || has_save_media {
        let spec_ref = &node.spec;
        let item_key = node.item_key;
        card = card.footer(move |ui| {
            render_egui_reddit_footer(
                ui,
                tab_id,
                item_key,
                spec_ref,
                sess,
                badge_pt,
                quote_meta_pt,
                quote_body_pt,
                for_screenshot,
                p,
                pending_ref,
            );
        });
    }

    if !node.children.is_empty() && can_indent_children {
        let children = &node.children;
        let child_avail = child_nested_avail_width(avail_w, rail_overhead);
        card = card.extra_children(move |ui| {
            let mut local_slots: Vec<(u64, CardSlotRects)> = Vec::new();
            let mut push_msg = |m: RedditMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            for (child_idx, child) in children.iter().enumerate() {
                if child_idx > 0 {
                    ui.add_space(6.0);
                }
                let child_wt = active_tree.and_then(|t| t.children.get(child_idx));
                let _ = show_nested_card_rail(
                    ui,
                    child.spec.is_focused,
                    for_screenshot,
                    p,
                    |ui| {
                        render_egui_nested_node(
                            ui,
                            tab_id,
                            child.item_key as usize,
                            child,
                            child_wt,
                            sess,
                            store,
                            visual_depth.saturating_add(1),
                            max_visual_depth,
                            child_avail,
                            &mut local_slots,
                            font_scale,
                            for_screenshot,
                            p,
                            &mut push_msg,
                        )
                    },
                );
            }
            if let Ok(mut slots) = child_slots_ref.try_borrow_mut() {
                slots.extend(local_slots);
            }
        });
    }

    let resp = card.show(ui);

    for msg in pending_msgs.into_inner() {
        emit(msg);
    }
    nested_slots.extend(child_slots.into_inner());

    let own_slots = CardSlotRects {
        card_rect: resp.card_rect,
        body_rect: resp.body_rect,
        media_rect: resp.media_rect,
    };
    if is_nested {
        nested_slots.push((node.item_key, own_slots));
    }

    let mut total_rect = resp.card_rect;
    if !node.children.is_empty() && !can_indent_children {
        ui.add_space(6.0);
        for (idx, child) in node.children.iter().enumerate() {
            if idx > 0 {
                ui.add_space(6.0);
            }
            let child_slots = render_egui_nested_node(
                ui,
                tab_id,
                child.item_key as usize,
                child,
                None,
                sess,
                store,
                visual_depth,
                max_visual_depth,
                avail_w,
                nested_slots,
                font_scale,
                for_screenshot,
                p,
                emit,
            );
            total_rect = total_rect.union(child_slots.card_rect);
        }
    }

    CardSlotRects {
        card_rect: total_rect,
        body_rect: own_slots.body_rect,
        media_rect: own_slots.media_rect,
    }
}

impl PluginView<RedditCore> for RedditEguiView {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &RedditCore,
        tab_id: TabId,
        route: &RedditRoute,
        snap: PluginSnapshot<'_, RedditRoute, RedditTabSession, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(RedditMessage),
    ) {
        let p = ctx.palette;
        let font_scale = scry_core::post_font_scale(ctx.post_font_size);
        let sess = snap.tab(tab_id).unwrap_or(&core.default_session);
        let is_priv = ctx.is_private || snap.is_tab_private(tab_id);

        // Top toolbar (shared responsive toolbar matching Iced chrome)
        let mut toolbar_msgs: Vec<RedditMessage> = Vec::new();
        let count_pill = if let Some(tree) = &sess.thread {
            Some(format!("{} comments", tree.submission.num_comments))
        } else {
            sess.listing
                .as_ref()
                .map(|page| format!("{} posts", page.submissions.len()))
        };
        let refreshed_pill = sess.formatted_refreshed_pill(ctx.timestamp_display_mode);
        scry_egui::ui_responsive_toolbar(
            ui,
            ("reddit_toolbar", tab_id),
            &p,
            &mut toolbar_msgs,
            |ui, msgs| {
                ui.label(
                    RichText::new(format!("Reddit · {}", route.default_title()))
                        .size(14.0)
                        .strong()
                        .color(p.text_primary),
                );
                if let Some(ref count) = count_pill {
                    let _ = scry_egui::ui_toolbar_pill(ui, count, &p);
                }
                if let Some(ref refreshed) = refreshed_pill {
                    let _ = scry_egui::ui_toolbar_pill(ui, refreshed, &p);
                }
                if scry_egui::ui_toolbar_refresh_button(
                    ui,
                    scry_core::RefreshWave::from_active(sess.loading),
                    &p,
                )
                .clicked()
                {
                    msgs.push(RedditMessage::RefreshTab(tab_id));
                }
                if let Some(ref shot_status) = sess.screenshot_status {
                    let _ = scry_egui::ui_toolbar_pill(ui, shot_status, &p);
                }
                match route {
                    RedditRoute::Subreddit { sort, time, .. } => {
                        for s in RedditListingSort::ALL {
                            if scry_egui::ui_toolbar_toggle_button(ui, s.label(), *sort == s, &p)
                                .clicked()
                            {
                                msgs.push(RedditMessage::SelectListingSort { tab_id, sort: s });
                            }
                        }
                        if *sort == RedditListingSort::Top {
                            let cur_t = time.unwrap_or_default();
                            for t in RedditTimeRange::ALL {
                                if scry_egui::ui_toolbar_toggle_button(
                                    ui,
                                    t.label(),
                                    cur_t == t,
                                    &p,
                                )
                                .clicked()
                                {
                                    msgs.push(RedditMessage::SelectTimeRange { tab_id, time: t });
                                }
                            }
                        }
                    }
                    RedditRoute::Thread { sort, .. } => {
                        let cur_s = sort.unwrap_or(core.settings.default_comment_sort);
                        for s in [
                            RedditCommentSort::Best,
                            RedditCommentSort::Top,
                            RedditCommentSort::New,
                        ] {
                            if scry_egui::ui_toolbar_toggle_button(ui, s.label(), cur_s == s, &p)
                                .clicked()
                            {
                                msgs.push(RedditMessage::SelectCommentSort { tab_id, sort: s });
                            }
                        }
                    }
                    RedditRoute::User {
                        tab, sort, time, ..
                    } => {
                        for t in RedditUserTab::ALL {
                            if scry_egui::ui_toolbar_toggle_button(ui, t.label(), *tab == t, &p)
                                .clicked()
                            {
                                msgs.push(RedditMessage::SelectUserTab { tab_id, tab: t });
                            }
                        }
                        if *sort == RedditListingSort::Top {
                            let cur_t = time.unwrap_or_default();
                            for tr in RedditTimeRange::ALL {
                                if scry_egui::ui_toolbar_toggle_button(
                                    ui,
                                    tr.label(),
                                    cur_t == tr,
                                    &p,
                                )
                                .clicked()
                                {
                                    msgs.push(RedditMessage::SelectTimeRange { tab_id, time: tr });
                                }
                            }
                        }
                    }
                    RedditRoute::Search { sort, time, .. } => {
                        for s in [
                            RedditSearchSort::Relevance,
                            RedditSearchSort::Top,
                            RedditSearchSort::New,
                        ] {
                            if scry_egui::ui_toolbar_toggle_button(ui, s.label(), *sort == s, &p)
                                .clicked()
                            {
                                msgs.push(RedditMessage::SelectSearchSort { tab_id, sort: s });
                            }
                        }
                        let cur_t = time.unwrap_or_default();
                        for tr in RedditTimeRange::ALL {
                            if scry_egui::ui_toolbar_toggle_button(ui, tr.label(), cur_t == tr, &p)
                                .clicked()
                            {
                                msgs.push(RedditMessage::SelectTimeRange { tab_id, time: tr });
                            }
                        }
                    }
                }
            },
            |ui, msgs| {
                let selected_count = sess.stream.selected_count();
                if selected_count > 0 || sess.stream.is_selected_only() {
                    if scry_egui::ui_toolbar_toggle_button(
                        ui,
                        &format!("Selected ({selected_count})"),
                        sess.stream.is_selected_only(),
                        &p,
                    )
                    .clicked()
                    {
                        msgs.push(RedditMessage::ToggleSelectedOnly(tab_id));
                    }
                    if scry_egui::ui_toolbar_button(ui, "Clear", &p).clicked() {
                        msgs.push(RedditMessage::ClearSelection(tab_id));
                    }
                    if scry_egui::ui_toolbar_button(ui, "Screenshot", &p).clicked() {
                        msgs.push(RedditMessage::ScreenshotSelected(tab_id));
                    }
                }
                if route.supports_catalog_view() {
                    let is_cat = sess.effective_listing_view_mode(&core.settings)
                        == scry_core::ListingViewMode::Catalog;
                    if scry_egui::icons::egui_toolbar_icon_toggle_button(
                        ui,
                        scry_core::IconId::WindowRestore,
                        "Catalog",
                        is_cat,
                        &p,
                    )
                    .clicked()
                    {
                        msgs.push(RedditMessage::ToggleListingViewMode(tab_id));
                    }
                    if scry_egui::icons::egui_toolbar_icon_toggle_button(
                        ui,
                        scry_core::IconId::Image,
                        "Media Only",
                        sess.media_only,
                        &p,
                    )
                    .clicked()
                    {
                        msgs.push(RedditMessage::ToggleMediaOnly(tab_id));
                    }
                }
                if matches!(route, RedditRoute::Thread { .. }) {
                    let thread_mode = sess.effective_thread_view_mode(&core.settings);
                    let is_flat = thread_mode == crate::model::RedditThreadViewMode::Flat;
                    if scry_egui::ui_toolbar_toggle_button_sized(
                        ui,
                        if is_flat { "≡ Flat" } else { "↳ Threaded" },
                        is_flat,
                        92.0,
                        &p,
                    )
                    .clicked()
                    {
                        msgs.push(RedditMessage::ToggleThreadViewMode(tab_id));
                    }
                    if let Some(action) = scry_egui::ui_archive_toolbar_controls(
                        ui,
                        sess.archive_state,
                        is_priv,
                        sess.has_missing_archive_media(),
                        &p,
                    ) {
                        match action {
                            scry_egui::ArchiveToolbarAction::ToggleArchive => {
                                msgs.push(RedditMessage::ToggleArchiveThread(tab_id));
                            }
                            scry_egui::ArchiveToolbarAction::ArchiveFullMedia => {
                                msgs.push(RedditMessage::ArchiveThreadFullMedia(tab_id));
                            }
                        }
                    }
                }

                if let Some(query) = scry_egui::ui_toolbar_filter_input(
                    ui,
                    egui::Id::unique(("reddit_filter_input", tab_id)),
                    &sess.filter_query,
                    "Filter",
                    &p,
                ) {
                    msgs.push(RedditMessage::SetFilterQuery { tab_id, query });
                }
            },
        );
        for msg in toolbar_msgs {
            emit(msg);
        }

        // Auth recovery & error banners above the virtual stream
        if sess.auth_recovery.is_some() || sess.error_message.is_some() {
            Frame::NONE
                .inner_margin(Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if let Some(ref rec) = sess.auth_recovery {
                        let active_src = core.cookies.cookie_import_source();
                        let src_opts = core.cookies.available_import_sources();
                        let resp = AuthRecoveryBanner::new(rec, &p)
                            .id_salt(("reddit_egui_recovery", tab_id))
                            .font_scale(font_scale)
                            .import_source(&active_src, &src_opts)
                            .show(ui);
                        if let Some(action) = resp.action {
                            emit(RedditMessage::AuthRecoveryAction { tab_id, action });
                        }
                        if sess.error_message.is_some() {
                            ui.add_space(6.0);
                        }
                    }
                    if let Some(ref err) = sess.error_message {
                        ui.label(
                            RichText::new(err)
                                .size(scaled_pt(12.0, font_scale))
                                .color(p.danger),
                        );
                    }
                });
        }

        let vp_rect = ui.available_rect_before_wrap();
        let vp_w = vp_rect.width().max(320.0);
        let vp_h = vp_rect.height().max(240.0);
        let stream_avail_w = (vp_w - 32.0).max(240.0);
        let width_mode = core.settings.card_width_mode;
        let max_card_w = core.settings.max_card_width_px as f32;
        let has_load_more = sess.listing.as_ref().is_some_and(|pg| pg.after.is_some());
        let state_hash = Self::compute_state_hash(
            core,
            route,
            sess,
            ctx.timestamp_display_mode,
            has_load_more,
        );
        let width_key = compute_egui_stream_geometry_key(
            vp_w,
            vp_h,
            font_scale,
            width_mode,
            max_card_w,
            0,
            false,
        );
        let filter_key = compute_egui_stream_geometry_key(
            vp_w,
            vp_h,
            font_scale,
            width_mode,
            max_card_w,
            state_hash,
            true,
        );

        let tab_cache = self.ensure_tab_mut(tab_id, snap.is_tab_private(tab_id));
        let (last_y, last_vp_h) = tab_cache
            .last_viewport
            .unwrap_or((sess.stream.scroll_y, sess.stream.viewport_height));
        let vstate = &mut tab_cache.stream;
        vstate.set_scroll_prefs(ctx.scroll);
        vstate.ensure_geometry_keys(width_key, filter_key);
        vstate.stream.expanded_media = sess.stream.expanded_media.clone();
        vstate.stream.zoomed_media = sess.stream.zoomed_media.clone();
        vstate.stream.revealed_sensitive_media = sess.stream.revealed_sensitive_media.clone();
        vstate.stream.expanded_filter_stubs = sess.stream.expanded_filter_stubs.clone();
        vstate.stream.selection = sess.stream.selection.clone();

        let mut synced_viewport = false;
        if let Some((op_card, comment_roots)) =
            sess.project_thread_tree(&core.settings, ctx.timestamp_display_mode)
        {
            let max_visual_depth = core.settings.max_comment_indent_depth.clamp(1, 5);
            let total_items = 1 + comment_roots.len();
            let focused_vis_idx = if sess.stream.focused_idx == 0 || comment_roots.is_empty() {
                0
            } else {
                let target_key = sess.stream.focused_idx as u64;
                let root_idx = comment_roots
                    .partition_point(|n| n.item_key <= target_key)
                    .saturating_sub(1);
                1 + root_idx
            };
            vstate.stream.focused_idx = focused_vis_idx;

            let mut nested_slots: Vec<(u64, CardSlotRects)> = Vec::new();
            vstate.show_virtual_cards_estimated(
                ui,
                ("reddit_egui_stream", tab_id),
                filter_key,
                state_hash,
                total_items,
                |idx| {
                    if idx == 0 {
                        0
                    } else {
                        comment_roots
                            .get(idx - 1)
                            .map_or(idx as u64, |n| n.item_key)
                    }
                },
                |idx, _| {
                    if idx == 0 {
                        op_card.estimate_height_px(stream_avail_w, font_scale)
                    } else if let Some(root) = comment_roots.get(idx - 1) {
                        root.estimate_subtree_height_px(
                            stream_avail_w,
                            max_visual_depth,
                            font_scale,
                        )
                    } else {
                        80.0
                    }
                },
                16.0,
                16.0,
                8.0,
                &p,
                |ui, idx| {
                    if idx == 0 {
                        let slots = render_egui_reddit_card(
                            ui,
                            tab_id,
                            0,
                            &op_card,
                            sess,
                            snap.media,
                            font_scale,
                            false,
                            ctx.hint_mode,
                            &p,
                            emit,
                        );
                        (0, slots)
                    } else if let Some(root_node) = comment_roots.get(idx - 1) {
                        let slots = render_egui_nested_node(
                            ui,
                            tab_id,
                            idx,
                            root_node,
                            None,
                            sess,
                            snap.media,
                            0,
                            max_visual_depth,
                            stream_avail_w,
                            &mut nested_slots,
                            font_scale,
                            false,
                            &p,
                            emit,
                        );
                        (root_node.item_key, slots)
                    } else {
                        let rect = ui.available_rect_before_wrap();
                        (
                            idx as u64,
                            CardSlotRects {
                                card_rect: rect,
                                body_rect: rect,
                                media_rect: None,
                            },
                        )
                    }
                },
            );
            for (child_key, slots) in nested_slots {
                vstate.record_slot_rects(child_key, None, slots);
            }
            synced_viewport = true;
        } else if sess.effective_listing_view_mode(&core.settings)
            == scry_core::ListingViewMode::Catalog
        {
            let match_set: std::collections::HashSet<usize> =
                sess.search_matches.iter().copied().collect();
            let projected = sess.project_catalog_tiles(
                &core.settings,
                ctx.timestamp_display_mode,
                &match_set,
            );
            if projected.is_empty() && !sess.loading && !has_load_more {
                Frame::NONE.inner_margin(Margin::same(16)).show(ui, |ui| {
                    ui.label(
                        RichText::new("No Reddit items loaded yet. Click Refresh to fetch.")
                            .size(scaled_pt(13.0, font_scale))
                            .color(p.text_muted),
                    );
                });
            } else {
                let (routes, mut tiles): (Vec<RedditRoute>, Vec<scry_core::CatalogTileSpec>) =
                    projected.into_iter().unzip();
                for tile in &mut tiles {
                    if tile.thumbnail_dims.is_none()
                        && let Some(ref k) = tile.thumbnail
                    {
                        tile.thumbnail_dims = snap.media.resolve_full_dimensions(k.clone());
                    }
                }
                let metrics = scry_core::compute_catalog_card_metrics(font_scale);
                let layout_mode = core.settings.gallery_layout_mode;
                let pad_i8 = scry_core::GRID_VIEWPORT_PADDING.round() as i8;
                let mut events = Vec::new();
                let mut load_more_clicked = false;
                vstate.clear_pending_ops();
                let surf = tab_cache.catalog_scroll.show_viewport(
                    ui,
                    ("reddit_egui_catalog_scroll", tab_id),
                    ctx.scroll.smooth_keyboard,
                    ctx.scroll.focus_alignment,
                    &p,
                    |ui, rel_viewport, scroll_plan| {
                        Frame::NONE
                            .inner_margin(Margin::same(pad_i8))
                            .show(ui, |ui| {
                                let avail_w = ui.available_width().max(metrics.outer_width);
                                let load_more_tile = has_load_more.then(|| {
                                    scry_egui::catalog::CatalogLoadMoreTile {
                                        label: if sess.loading_more {
                                            "Loading more…".to_string()
                                        } else {
                                            "Load more".to_string()
                                        },
                                        loading: sess.loading_more,
                                        is_focused: sess.stream.focused_idx == tiles.len(),
                                    }
                                });
                                let load_more_h = metrics.thumb_box.min(120.0);
                                let total_grid_items =
                                    tiles.len() + usize::from(load_more_tile.is_some());
                                let grid_layout = scry_core::UniformGridLayout::from_item_heights(
                                    total_grid_items,
                                    avail_w,
                                    metrics.outer_width,
                                    scry_core::GRID_CARD_GAP,
                                    scry_core::GRID_CARD_GAP,
                                    |idx| {
                                        if let Some(tile) = tiles.get(idx) {
                                            scry_core::compute_catalog_tile_height(
                                                tile,
                                                metrics,
                                                layout_mode,
                                            )
                                        } else {
                                            load_more_h
                                        }
                                    },
                                );
                                events = scry_egui::catalog::ui_catalog_grid(
                                    ui,
                                    rel_viewport,
                                    scry_core::GRID_VIEWPORT_PADDING,
                                    vp_h,
                                    avail_w,
                                    &grid_layout,
                                    metrics,
                                    layout_mode,
                                    tab_id,
                                    &p,
                                    ctx.hint_mode,
                                    scroll_plan,
                                    &tiles,
                                    load_more_tile.as_ref(),
                                    |_| {},
                                );
                            });
                    },
                );
                for ev in events {
                    if ev.kind == scry_egui::catalog::CatalogTileClickKind::LoadMore {
                        load_more_clicked = true;
                    } else if let Some(route) = routes.get(ev.index).cloned() {
                        emit(RedditMessage::OpenSubmissionThread {
                            tab_id,
                            route,
                            background: ev.kind
                                == scry_egui::catalog::CatalogTileClickKind::Background,
                        });
                    }
                }
                if load_more_clicked {
                    emit(RedditMessage::LoadMoreListing(tab_id));
                }
                if (surf.scroll_y - sess.stream.scroll_y).abs() >= 1.0
                    || (surf.viewport_rect.width() - sess.stream.viewport_width).abs() >= 1.0
                    || (surf.viewport_rect.height() - sess.stream.viewport_height).abs() >= 1.0
                {
                    emit(RedditMessage::SyncViewport {
                        tab_id,
                        scroll_y: surf.scroll_y,
                        viewport_width: surf.viewport_rect.width(),
                        viewport_height: surf.viewport_rect.height(),
                        content_height: surf.content_height,
                    });
                }
            }
        } else {
            tab_cache.catalog_scroll.clear_pending_ops();
            let cards = sess.project_cards(&core.settings, ctx.timestamp_display_mode);
            if cards.is_empty() && !sess.loading && !has_load_more {
                Frame::NONE.inner_margin(Margin::same(16)).show(ui, |ui| {
                    ui.label(
                        RichText::new("No Reddit items loaded yet. Click Refresh to fetch.")
                            .size(scaled_pt(13.0, font_scale))
                            .color(p.text_muted),
                    );
                });
            } else if !cards.is_empty() || has_load_more {
                let total_items = cards.len() + usize::from(has_load_more);
                vstate.stream.focused_idx = if cards.is_empty() {
                    0
                } else {
                    sess.stream.focused_idx.min(cards.len() - 1)
                };

                vstate.show_virtual_cards_estimated(
                    ui,
                    ("reddit_egui_stream", tab_id),
                    filter_key,
                    state_hash,
                    total_items,
                    |idx| {
                        if idx < cards.len() {
                            idx as u64
                        } else {
                            LOAD_MORE_ITEM_KEY
                        }
                    },
                    |idx, _| {
                        if let Some((_, spec)) = cards.get(idx) {
                            spec.estimate_height_px(stream_avail_w, font_scale)
                        } else {
                            44.0
                        }
                    },
                    16.0,
                    16.0,
                    8.0,
                    &p,
                    |ui, idx| {
                        if let Some((_, spec)) = cards.get(idx) {
                            let slots = render_egui_reddit_card(
                                ui,
                                tab_id,
                                idx as u64,
                                spec,
                                sess,
                                snap.media,
                                font_scale,
                                false,
                                ctx.hint_mode,
                                &p,
                                emit,
                            );
                            (idx as u64, slots)
                        } else {
                            let lbl = if sess.loading_more {
                                "Loading more…"
                            } else {
                                "Load more"
                            };
                            let btn_resp = egui_scaled_card_button(
                                ui,
                                lbl,
                                scaled_pt(12.0, font_scale),
                                egui::vec2(16.0, 8.0),
                                &p,
                            );
                            if btn_resp.clicked() {
                                emit(RedditMessage::LoadMoreListing(tab_id));
                            }
                            let rect = btn_resp.rect;
                            (
                                LOAD_MORE_ITEM_KEY,
                                CardSlotRects {
                                    card_rect: rect,
                                    body_rect: rect,
                                    media_rect: None,
                                },
                            )
                        }
                    },
                );
                synced_viewport = true;
            }
        }

        if synced_viewport {
            let new_y = vstate.stream.scroll_y.max(0.0);
            let new_h = vstate.stream.viewport_height.max(0.0);
            tab_cache.last_viewport = Some((new_y, new_h));
            if (new_y - last_y).abs() > 1.0 || (new_h - last_vp_h).abs() > 1.0 {
                emit(RedditMessage::SyncViewport {
                    tab_id,
                    scroll_y: new_y,
                    viewport_width: vstate.stream.viewport_width.max(0.0),
                    viewport_height: new_h,
                    content_height: vstate.stream.content_height.max(0.0),
                });
            }
        }
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        let is_priv = self.tabs.is_private(intent.tab_id);
        let tab = self.ensure_tab_mut(intent.tab_id, is_priv);
        tab.stream.queue_scroll_intent(intent);
        tab.catalog_scroll.push_op(intent.op.clone());
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        self.tabs.stash(tab_id, is_private);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.tabs.remove(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.tabs.reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.tabs.prune_closed(retained_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.tabs.purge_all_private();
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(Arc::new(|payload, private_bytes| {
            let job = payload
                .downcast_ref::<RedditScreenshotJob>()
                .ok_or_else(|| "Invalid RedditScreenshotJob payload".to_string())?;
            render_reddit_screenshot_job(job, private_bytes)
        }))
    }
}

/// Renders a toolkit-free [`RedditScreenshotJob`] to a chrome-free PNG offscreen via `scry-egui`'s
/// `wgpu` offscreen rasterizer.
pub fn render_reddit_screenshot_job(
    job: &RedditScreenshotJob,
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    if job.captured_cards.is_empty() {
        return Err("No Reddit stream cards to capture".to_string());
    }
    let palette = job.effective_theme.to_palette();
    let media_store = MediaStore::with_shared_private_bytes(private_bytes.clone());
    let scale = job.font_scale.clamp(0.5, 3.0);

    let mut opts = OffscreenRenderOptions::new(
        (job.render_width.round() as u32).clamp(240, 8192),
        palette.bg_base,
    );
    opts.palette = Some(palette);
    opts.crop_to_content_width = job.crop_to_content_width;

    let nested_roots =
        crate::core::card_spec::build_nested_nodes_from_captured_cards(&job.captured_cards);
    let stream_avail_w = (job.render_width - 24.0).max(240.0);
    let max_visual_depth = 5u16;

    render_egui_offscreen_with_options(&opts, private_bytes.clone(), |ui| {
        Frame::NONE
            .fill(palette.bg_base)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = VIRTUAL_STREAM_CARD_SPACING;
                    let mut noop_emit = |_msg: RedditMessage| {};
                    let mut nested_slots = Vec::new();
                    for node in &nested_roots {
                        let _ = render_egui_nested_node(
                            ui,
                            job.tab_id,
                            node.item_key as usize,
                            node,
                            None,
                            &job.tab_state,
                            &media_store,
                            0,
                            max_visual_depth,
                            stream_avail_w,
                            &mut nested_slots,
                            scale,
                            true,
                            &palette,
                            &mut noop_emit,
                        );
                    }
                });
            });
    })
}
