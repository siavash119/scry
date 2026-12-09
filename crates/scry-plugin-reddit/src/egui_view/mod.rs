//! `egui` `0.37` [`PluginView<RedditCore>`] implementation (`RedditEguiView`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{CornerRadius, Frame, Margin, RichText, Stroke};
use scry_core::{
    CardMediaTileKind, CardPadding, CardWidthMode, MIN_NESTED_CARD_WIDTH_PX,
    NESTED_CARD_RAIL_INDENT_PX, NestedCardWidthTree, TabId, TimestampDisplayMode,
    VIRTUAL_STREAM_CARD_SPACING, VIRTUAL_STREAM_SENTINEL_START, child_nested_avail_width,
    compute_nested_card_outer_width, nested_card_rail_overhead, resolve_nested_tree_outer_widths,
};
use scry_egui::{
    AppPalette, CardMediaGrid, CardMediaGridTile, CardSlotRects, CustomColorsExt, EguiViewContext,
    EguiVirtualStreamState, IntoRegisteredPlugin, OffscreenRenderOptions,
    OffscreenScreenshotRenderer, PluginSnapshot, PluginView, RegisteredPluginBundle,
    RenderedScreenshot, UniversalCard, compute_egui_stream_geometry_key,
    render_egui_offscreen_with_options, show_nested_card_rail, show_nested_card_rail_with_indent,
};
use scry_runtime::{MediaStore, ScrollIntent, SharedPrivateBytes};

use crate::core::card_spec::{
    RedditCardSpec, RedditCardTone, RedditHeaderItem, RedditMediaGrid, RedditNestedCardNode,
};
use crate::core::{RedditCore, RedditMessage, RedditScreenshotJob, RedditTabSession};
use crate::model::route::{
    RedditCommentSort, RedditListingSort, RedditRoute, RedditSearchSort, RedditTimeRange,
    RedditUserTab,
};

const LOAD_MORE_ITEM_KEY: u64 = VIRTUAL_STREAM_SENTINEL_START - 1;

#[derive(Default)]
pub struct RedditEguiView {
    streams: HashMap<TabId, EguiVirtualStreamState<String>>,
    last_viewport: HashMap<TabId, (f32, f32)>,
    private_tabs: HashSet<TabId>,
}

impl RedditEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the per-tab [`EguiVirtualStreamState`] if this tab has been viewed.
    pub fn stream_state(&self, tab_id: TabId) -> Option<&EguiVirtualStreamState<String>> {
        self.streams.get(&tab_id)
    }

    fn ensure_stream_mut(&mut self, tab_id: TabId) -> &mut EguiVirtualStreamState<String> {
        self.streams.entry(tab_id).or_default()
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
        sess.revealed_sensitive.len().hash(&mut h);
        sess.revealed_stubs.len().hash(&mut h);
        sess.downloaded_media.len().hash(&mut h);
        sess.stream.expanded_media.len().hash(&mut h);
        sess.stream.zoomed_media.len().hash(&mut h);
        sess.stream.selection.state_hash().hash(&mut h);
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
    let mut tile_meta: Vec<(String, bool)> = Vec::new();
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
        tile_meta.push((full_url, tile.is_video));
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
            && let Some((full_url, _)) = tile_meta.get(idx)
        {
            emit(RedditMessage::ToggleMediaZoom {
                tab_id,
                item_key,
                full_url: full_url.clone(),
            });
        } else if tile_resp.clicked
            && let Some((full_url, is_video)) = tile_meta.get(idx)
        {
            emit(RedditMessage::ActivateMediaTile {
                tab_id,
                item_key,
                full_url: full_url.clone(),
                is_video: *is_video,
            });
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
    font_scale: f32,
) -> NestedCardWidthTree {
    let rail_overhead = nested_card_rail_overhead(ROOT_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    resolve_nested_tree_outer_widths(
        root,
        root.spec.width_mode,
        root.spec.max_width_px,
        stream_avail_w,
        rail_overhead,
        &|n: &RedditNestedCardNode| n.children.as_slice(),
        &|n: &RedditNestedCardNode, avail_w: f32| n.spec.tight_width_px(avail_w, font_scale),
    )
}

fn render_egui_reddit_header_items(
    ui: &mut egui::Ui,
    header_items: &[RedditHeaderItem],
    badge_pt: f32,
    header_pt: f32,
    strong_badges: bool,
    p: &AppPalette,
) {
    for item in header_items {
        match item {
            RedditHeaderItem::Badge { label, tone } => {
                let mut rt = RichText::new(format!("[{label}]"))
                    .size(badge_pt)
                    .color(tone_color(*tone, p));
                if strong_badges {
                    rt = rt.strong();
                }
                ui.label(rt);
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

fn render_egui_reddit_body_spans(
    ui: &mut egui::Ui,
    tab_id: TabId,
    spans: &[scry_core::RichTextSpan<crate::core::card_spec::RedditLinkTarget>],
    body_pt: f32,
    for_screenshot: bool,
    p: &AppPalette,
    pending_msgs: &RefCell<Vec<RedditMessage>>,
) {
    ui.horizontal_wrapped(|ui| {
        for span in spans {
            let mut rt = RichText::new(&span.text).size(body_pt);
            if span.bold {
                rt = rt.strong();
            }
            if span.link.is_some() {
                rt = rt.color(p.accent);
                if for_screenshot {
                    ui.label(rt);
                } else if ui.link(rt).clicked()
                    && let Some(target) = span.link.clone()
                    && let Ok(mut q) = pending_msgs.try_borrow_mut()
                {
                    q.push(RedditMessage::OpenLink { tab_id, target });
                }
            } else {
                let styled = match span.style {
                    scry_core::RichTextStyle::Quote => rt.color(p.accent_green),
                    scry_core::RichTextStyle::InlineCode | scry_core::RichTextStyle::BlockCode => {
                        rt.monospace()
                            .background_color(p.bg_surface)
                            .color(p.text_primary)
                    }
                    scry_core::RichTextStyle::Spoiler { revealed: false } => {
                        rt.background_color(p.text_muted).color(p.text_muted)
                    }
                    scry_core::RichTextStyle::Muted => rt.color(p.text_muted),
                    scry_core::RichTextStyle::Accent => rt.color(p.accent),
                    _ => rt.color(p.text_primary),
                };
                ui.label(styled);
            }
        }
    });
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
    compact_buttons: bool,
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
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} · {}",
                        quote.author_label, quote.timestamp_label
                    ))
                    .size(quote_meta_pt)
                    .color(p.text_muted),
                );
                for span in &quote.body_spans {
                    if let Some(target) = span.link.clone() {
                        let rt = RichText::new(&span.text)
                            .size(quote_body_pt)
                            .color(p.accent);
                        if for_screenshot {
                            ui.label(rt);
                        } else if ui.link(rt).clicked()
                            && let Ok(mut q) = pending_msgs.try_borrow_mut()
                        {
                            q.push(RedditMessage::OpenLink { tab_id, target });
                        }
                    } else {
                        ui.label(
                            RichText::new(&span.text)
                                .size(quote_body_pt)
                                .color(p.text_secondary),
                        );
                    }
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
                    let clicked = if compact_buttons {
                        ui.small_button(RichText::new(&pill.label).size(badge_pt))
                            .clicked()
                    } else {
                        ui.button(RichText::new(&pill.label).size(badge_pt))
                            .clicked()
                    };
                    if clicked && let Ok(mut q) = pending_msgs.try_borrow_mut() {
                        q.push(RedditMessage::OpenLink {
                            tab_id,
                            target: target.clone(),
                        });
                    }
                } else {
                    let color = if compact_buttons {
                        tone_color(pill.tone, p)
                    } else {
                        p.text_secondary
                    };
                    ui.label(RichText::new(&pill.label).size(badge_pt).color(color));
                }
            }
            if let Some((url, suggested_name)) = save_media_action {
                let clicked = if compact_buttons {
                    ui.small_button(RichText::new("💾").size(badge_pt)).clicked()
                } else {
                    ui.button(RichText::new("💾").size(badge_pt)).clicked()
                };
                if clicked && let Ok(mut q) = pending_msgs.try_borrow_mut() {
                    q.push(RedditMessage::SaveMedia {
                        tab_id,
                        url,
                        suggested_name,
                        save_as: true,
                    });
                }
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
        Some((p.border_subtle, 1.0))
    };

    let pending_msgs: RefCell<Vec<RedditMessage>> = RefCell::new(Vec::new());
    let pending_ref = &pending_msgs;

    let mut card = UniversalCard::new(item_key as usize, p)
        .outer_width(Some(outer_w))
        .padding(ROOT_CARD_PADDING)
        .font_scale(font_scale)
        .focused(spec.is_focused)
        .for_screenshot(for_screenshot)
        .background_override(Some(p.bg_card))
        .semantic_border(semantic_border);

    if !spec.header_items.is_empty() {
        let header_items = &spec.header_items;
        card = card.header_left(move |ui| {
            render_egui_reddit_header_items(ui, header_items, badge_pt, header_pt, true, p);
        });
    }

    if !spec.body_spans.is_empty() {
        let body_spans = &spec.body_spans;
        card = card.body(move |ui| {
            render_egui_reddit_body_spans(
                ui,
                tab_id,
                body_spans,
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
                false,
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
    node: &RedditNestedCardNode,
    width_tree: Option<&NestedCardWidthTree>,
    sess: &RedditTabSession,
    store: &MediaStore,
    visual_depth: u16,
    max_visual_depth: u16,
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

    let avail_w = ui.available_width().max(MIN_NESTED_CARD_WIDTH_PX);
    let computed_tree = if width_tree.is_none() {
        Some(resolve_egui_reddit_nested_widths(node, avail_w, font_scale))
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
    let bg_color = if !is_nested {
        p.bg_card
    } else if visual_depth.is_multiple_of(2) {
        p.bg_input_alt
    } else {
        p.bg_input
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
        Some((p.border_subtle, 1.0))
    };

    let rail_overhead = nested_card_rail_overhead(padding, NESTED_CARD_RAIL_INDENT_PX);
    let can_indent_children = visual_depth < max_visual_depth
        && (outer_w - rail_overhead) >= MIN_NESTED_CARD_WIDTH_PX;

    let pending_msgs: RefCell<Vec<RedditMessage>> = RefCell::new(Vec::new());
    let pending_ref = &pending_msgs;
    let child_slots: RefCell<Vec<(u64, CardSlotRects)>> = RefCell::new(Vec::new());
    let child_slots_ref = &child_slots;

    let mut card = UniversalCard::new(node.item_key as usize, p)
        .outer_width(Some(outer_w))
        .padding(padding)
        .font_scale(font_scale)
        .focused(node.spec.is_focused)
        .for_screenshot(for_screenshot)
        .background_override(Some(bg_color))
        .semantic_border(semantic_border);

    if !node.spec.header_items.is_empty() {
        let header_items = &node.spec.header_items;
        card = card.header_left(move |ui| {
            render_egui_reddit_header_items(ui, header_items, badge_pt, header_pt, false, p);
        });
    }

    if !node.spec.body_spans.is_empty() {
        let body_spans = &node.spec.body_spans;
        card = card.body(move |ui| {
            render_egui_reddit_body_spans(
                ui,
                tab_id,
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
                true,
                for_screenshot,
                p,
                pending_ref,
            );
        });
    }

    if !node.children.is_empty() && can_indent_children {
        let children = &node.children;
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
                            child,
                            child_wt,
                            sess,
                            store,
                            visual_depth.saturating_add(1),
                            max_visual_depth,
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
                child,
                None,
                sess,
                store,
                visual_depth,
                max_visual_depth,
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

        // Top toolbar
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!("Reddit · {}", route.default_title()))
                            .size(14.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    if let Some(refreshed) = sess.formatted_refreshed_pill(ctx.timestamp_display_mode)
                    {
                        ui.label(RichText::new(refreshed).size(11.0).color(p.text_muted));
                    }

                    match route {
                        RedditRoute::Subreddit { sort, time, .. } => {
                            for s in RedditListingSort::ALL {
                                if ui.selectable_label(*sort == s, s.label()).clicked() {
                                    emit(RedditMessage::SelectListingSort { tab_id, sort: s });
                                }
                            }
                            if *sort == RedditListingSort::Top {
                                let cur_t = time.unwrap_or_default();
                                for t in RedditTimeRange::ALL {
                                    if ui.selectable_label(cur_t == t, t.label()).clicked() {
                                        emit(RedditMessage::SelectTimeRange { tab_id, time: t });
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
                                if ui.selectable_label(cur_s == s, s.label()).clicked() {
                                    emit(RedditMessage::SelectCommentSort { tab_id, sort: s });
                                }
                            }
                            let thread_mode = sess.effective_thread_view_mode(&core.settings);
                            let is_flat = thread_mode == crate::model::RedditThreadViewMode::Flat;
                            if ui
                                .selectable_label(
                                    is_flat,
                                    if is_flat { "≡ Flat" } else { "↳ Threaded" },
                                )
                                .clicked()
                            {
                                emit(RedditMessage::ToggleThreadViewMode(tab_id));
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
                                        emit(RedditMessage::ToggleArchiveThread(tab_id));
                                    }
                                    scry_egui::ArchiveToolbarAction::ArchiveFullMedia => {
                                        emit(RedditMessage::ArchiveThreadFullMedia(tab_id));
                                    }
                                }
                            }
                        }
                        RedditRoute::User {
                            tab, sort, time, ..
                        } => {
                            for t in RedditUserTab::ALL {
                                if ui.selectable_label(*tab == t, t.label()).clicked() {
                                    emit(RedditMessage::SelectUserTab { tab_id, tab: t });
                                }
                            }
                            if *sort == RedditListingSort::Top {
                                let cur_t = time.unwrap_or_default();
                                for tr in RedditTimeRange::ALL {
                                    if ui.selectable_label(cur_t == tr, tr.label()).clicked() {
                                        emit(RedditMessage::SelectTimeRange { tab_id, time: tr });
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
                                if ui.selectable_label(*sort == s, s.label()).clicked() {
                                    emit(RedditMessage::SelectSearchSort { tab_id, sort: s });
                                }
                            }
                            let cur_t = time.unwrap_or_default();
                            for tr in RedditTimeRange::ALL {
                                if ui.selectable_label(cur_t == tr, tr.label()).clicked() {
                                    emit(RedditMessage::SelectTimeRange { tab_id, time: tr });
                                }
                            }
                        }
                    }

                    let mut filter_draft = sess.filter_query.clone();
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut filter_draft)
                                .hint_text("Filter…")
                                .desired_width(130.0),
                        )
                        .changed()
                    {
                        emit(RedditMessage::SetFilterQuery {
                            tab_id,
                            query: filter_draft,
                        });
                    }
                    if ui
                        .button(if sess.loading { "…" } else { "↻ Refresh" })
                        .clicked()
                    {
                        emit(RedditMessage::RefreshTab(tab_id));
                    }
                    let selected_count = sess.stream.selected_count();
                    if selected_count > 0 || sess.stream.is_selected_only() {
                        if ui
                            .selectable_label(
                                sess.stream.is_selected_only(),
                                format!("Selected ({selected_count})"),
                            )
                            .clicked()
                        {
                            emit(RedditMessage::ToggleSelectedOnly(tab_id));
                        }
                        if ui.button("Clear").clicked() {
                            emit(RedditMessage::ClearSelection(tab_id));
                        }
                        if ui.button("Screenshot").clicked() {
                            emit(RedditMessage::ScreenshotSelected(tab_id));
                        }
                    }
                    if let Some(ref shot_status) = sess.screenshot_status {
                        ui.label(RichText::new(shot_status).size(11.0).color(p.text_muted));
                    }
                });
            });

        // Auth recovery & error banners above the virtual stream
        if sess.auth_recovery.is_some() || sess.error_message.is_some() {
            Frame::NONE
                .inner_margin(Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    if let Some(ref rec) = sess.auth_recovery {
                        Frame::NONE
                            .fill(p.bg_card)
                            .stroke(Stroke::new(1.0, p.accent_orange))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::same(10))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(crate::client::auth_recovery_title(rec.kind))
                                        .strong()
                                        .color(p.accent_orange),
                                );
                                if let Some(ref detail) = rec.detail {
                                    ui.label(RichText::new(detail).color(p.text_secondary));
                                }
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    if ui.button("Import Cookies").clicked() {
                                        emit(RedditMessage::AuthRecoveryAction {
                                            tab_id,
                                            action: scry_core::AuthRecoveryAction::ImportFromBrowser,
                                        });
                                    }
                                    if ui.button("Open in Browser").clicked() {
                                        emit(RedditMessage::AuthRecoveryAction {
                                            tab_id,
                                            action: scry_core::AuthRecoveryAction::OpenBrowser,
                                        });
                                    }
                                    if ui.button("Retry").clicked() {
                                        emit(RedditMessage::AuthRecoveryAction {
                                            tab_id,
                                            action: scry_core::AuthRecoveryAction::Retry,
                                        });
                                    }
                                });
                                if let Some(ref fb) = rec.status_feedback {
                                    ui.label(RichText::new(fb).size(11.0).color(p.text_muted));
                                }
                            });
                        if sess.error_message.is_some() {
                            ui.add_space(6.0);
                        }
                    }
                    if let Some(ref err) = sess.error_message {
                        ui.label(RichText::new(err).color(p.danger));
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

        let (last_y, last_vp_h) = self
            .last_viewport
            .get(&tab_id)
            .copied()
            .unwrap_or((sess.stream.scroll_y, sess.stream.viewport_height));

        if snap.is_tab_private(tab_id) {
            self.private_tabs.insert(tab_id);
        }
        let vstate = self.ensure_stream_mut(tab_id);
        vstate.set_smooth_keyboard_scrolling(ctx.smooth_keyboard_scrolling);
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
                            &p,
                            emit,
                        );
                        (0, slots)
                    } else if let Some(root_node) = comment_roots.get(idx - 1) {
                        let slots = render_egui_nested_node(
                            ui,
                            tab_id,
                            root_node,
                            None,
                            sess,
                            snap.media,
                            0,
                            max_visual_depth,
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
        } else {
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
                            let btn_resp = ui.button(lbl);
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
            self.last_viewport.insert(tab_id, (new_y, new_h));
            if (new_y - last_y).abs() > 1.0 || (new_h - last_vp_h).abs() > 1.0 {
                emit(RedditMessage::SyncViewport {
                    tab_id,
                    scroll_y: new_y,
                    viewport_height: new_h,
                });
            }
        }
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        self.ensure_stream_mut(intent.tab_id)
            .queue_scroll_intent(intent);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.streams.remove(&tab_id);
        self.last_viewport.remove(&tab_id);
        self.private_tabs.remove(&tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.streams.remove(&tab_id);
        self.last_viewport.remove(&tab_id);
    }

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.streams.retain(|tid, _| retained_ids.contains(tid));
        self.last_viewport
            .retain(|tid, _| retained_ids.contains(tid));
        self.private_tabs.retain(|tid| retained_ids.contains(tid));
    }

    fn on_all_private_closed(&mut self) {
        for tid in self.private_tabs.drain() {
            self.streams.remove(&tid);
            self.last_viewport.remove(&tid);
        }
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

    render_egui_offscreen_with_options(&opts, private_bytes.clone(), |ui| {
        Frame::NONE
            .fill(palette.bg_base)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = VIRTUAL_STREAM_CARD_SPACING;
                    let mut noop_emit = |_msg: RedditMessage| {};
                    for (idx, (_, spec)) in job.captured_cards.iter().enumerate() {
                        let _ = render_egui_reddit_card(
                            ui,
                            job.tab_id,
                            idx as u64,
                            spec,
                            &job.tab_state,
                            &media_store,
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
