//! `egui` `0.37` [`PluginView<RedditCore>`] implementation (`RedditEguiView`).

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};

use egui::{CornerRadius, Frame, Margin, RichText, Stroke};
use scry_core::{CardMediaTileKind, TabId, TimestampDisplayMode, VIRTUAL_STREAM_SENTINEL_START};
use scry_egui::{
    AppPalette, CardMediaGrid, CardMediaGridTile, CardSlotRects, EguiViewContext,
    EguiVirtualStreamState, IntoRegisteredPlugin, PluginSnapshot, PluginView,
    RegisteredPluginBundle, compute_egui_stream_geometry_key,
};
use scry_runtime::{MediaStore, ScrollIntent};

use crate::core::card_spec::{
    RedditCardSpec, RedditCardTone, RedditHeaderItem, RedditMediaGrid, RedditNestedCardNode,
};
use crate::core::{RedditCore, RedditMessage, RedditTabSession};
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

#[allow(clippy::too_many_arguments)]
fn render_egui_reddit_card(
    ui: &mut egui::Ui,
    tab_id: TabId,
    item_key: u64,
    spec: &RedditCardSpec,
    sess: &RedditTabSession,
    store: &MediaStore,
    font_scale: f32,
    p: &AppPalette,
    emit: &mut dyn FnMut(RedditMessage),
) -> egui::Rect {
    let badge_pt = scaled_pt(11.0, font_scale);
    let header_pt = scaled_pt(12.0, font_scale);
    let body_pt = scaled_pt(13.0, font_scale);
    let quote_meta_pt = scaled_pt(11.0, font_scale);
    let quote_body_pt = scaled_pt(12.0, font_scale);
    let indent_px = f32::from(spec.nesting_depth) * 16.0;
    let border_col = if spec.is_focused {
        p.accent
    } else if spec.is_selected {
        p.accent_green
    } else {
        p.border_subtle
    };

    let avail_w = ui.available_width().max(240.0);
    let cap_w = if spec.max_width_px > 0.0 {
        (spec.max_width_px - indent_px).max(280.0).min(avail_w)
    } else {
        avail_w
    };
    Frame::NONE
        .inner_margin(Margin {
            left: indent_px.round().clamp(0.0, 120.0) as i8,
            right: 0,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            Frame::NONE
                .fill(p.bg_card)
                .stroke(Stroke::new(if spec.is_focused { 1.5 } else { 1.0 }, border_col))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    let target_w = match spec.width_mode {
                        scry_core::CardWidthMode::Expand => avail_w,
                        scry_core::CardWidthMode::Fixed => cap_w,
                        scry_core::CardWidthMode::Tight => spec.tight_width_px(avail_w, font_scale),
                    };
                    ui.set_min_width(target_w);
                    ui.set_max_width(target_w);
                if !spec.header_items.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for item in &spec.header_items {
                            match item {
                                RedditHeaderItem::Badge { label, tone } => {
                                    ui.label(
                                        RichText::new(format!("[{label}]"))
                                            .size(badge_pt)
                                            .strong()
                                            .color(tone_color(*tone, p)),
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
                    });
                }

                if !spec.body_spans.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for span in &spec.body_spans {
                            let mut rt = RichText::new(&span.text).size(body_pt);
                            if span.bold {
                                rt = rt.strong();
                            }
                            if span.link.is_some() {
                                rt = rt.color(p.accent);
                                if ui.link(rt).clicked()
                                    && let Some(target) = span.link.clone()
                                {
                                    emit(RedditMessage::OpenLink { tab_id, target });
                                }
                            } else {
                                let styled = match span.style {
                                    scry_core::RichTextStyle::Quote => rt.color(p.accent_green),
                                    scry_core::RichTextStyle::InlineCode
                                    | scry_core::RichTextStyle::BlockCode => {
                                        rt.monospace().background_color(p.bg_surface).color(p.text_primary)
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

                if let Some(grid) = &spec.media_grid {
                    ui.add_space(4.0);
                    render_egui_reddit_media_grid(
                        ui,
                        tab_id,
                        item_key,
                        grid,
                        sess,
                        store,
                        (target_w - 24.0).max(200.0),
                        p,
                        emit,
                    );
                }

                if let Some(quote) = &spec.embedded_quote {
                    ui.add_space(4.0);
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
                                    if ui
                                        .link(
                                            RichText::new(&span.text)
                                                .size(quote_body_pt)
                                                .color(p.accent),
                                        )
                                        .clicked()
                                    {
                                        emit(RedditMessage::OpenLink { tab_id, target });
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
                }

                if !spec.footer_pills.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for pill in &spec.footer_pills {
                            if let Some(target) = pill.action.clone() {
                                if ui
                                    .button(RichText::new(&pill.label).size(badge_pt))
                                    .clicked()
                                {
                                    emit(RedditMessage::OpenLink { tab_id, target });
                                }
                            } else {
                                ui.label(
                                    RichText::new(&pill.label)
                                        .size(badge_pt)
                                        .color(p.text_secondary),
                                );
                            }
                        }
                    });
                }
            });
    })
    .response
    .rect
}

const MIN_NESTED_CARD_WIDTH: f32 = 280.0;
const NESTED_INDENT_STEP: f32 = 14.0;

#[allow(clippy::too_many_arguments)]
fn render_egui_nested_node(
    ui: &mut egui::Ui,
    tab_id: TabId,
    node: &RedditNestedCardNode,
    sess: &RedditTabSession,
    store: &MediaStore,
    visual_depth: u16,
    max_visual_depth: u16,
    nested_slots: &mut Vec<(u64, CardSlotRects)>,
    font_scale: f32,
    p: &AppPalette,
    emit: &mut dyn FnMut(RedditMessage),
) -> egui::Rect {
    let badge_pt = scaled_pt(11.0, font_scale);
    let header_pt = scaled_pt(12.0, font_scale);
    let body_pt = scaled_pt(13.0, font_scale);
    let is_nested = visual_depth > 0;
    let bg_color = if !is_nested {
        p.bg_card
    } else if visual_depth.is_multiple_of(2) {
        p.bg_input_alt
    } else {
        p.bg_input
    };
    let border_col = if node.spec.is_focused {
        p.accent
    } else if node.spec.is_selected {
        p.accent_green
    } else {
        p.border_subtle
    };

    let avail_w = ui.available_width().max(240.0);
    let can_indent_children = visual_depth < max_visual_depth
        && (avail_w - NESTED_INDENT_STEP) >= MIN_NESTED_CARD_WIDTH;
    let left_pad: i8 = if is_nested { 12 } else { 0 };
    let inner_avail = (avail_w - f32::from(left_pad)).max(240.0);
    let cap_w = if !is_nested && node.spec.max_width_px > 0.0 {
        node.spec.max_width_px.max(280.0).min(inner_avail)
    } else {
        inner_avail
    };
    let rail_col = if node.spec.is_focused {
        p.accent
    } else {
        match node.raw_depth % 4 {
            1 => p.accent,
            2 => p.accent_orange,
            3 => p.accent_green,
            _ => p.border_subtle,
        }
    };

    let card_resp = Frame::NONE
        .inner_margin(Margin {
            left: left_pad,
            right: 0,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            Frame::NONE
                .fill(bg_color)
                .stroke(Stroke::new(if node.spec.is_focused { 1.5 } else { 1.0 }, border_col))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(if is_nested {
                    Margin::symmetric(10, 8)
                } else {
                    Margin::symmetric(12, 10)
                })
                .show(ui, |ui| {
                    let target_w = if is_nested {
                        inner_avail
                    } else {
                        match node.spec.width_mode {
                            scry_core::CardWidthMode::Expand => inner_avail,
                            scry_core::CardWidthMode::Fixed => cap_w,
                            scry_core::CardWidthMode::Tight => {
                                node.tight_width_px(inner_avail, max_visual_depth, font_scale)
                            }
                        }
                    };
                    ui.set_min_width(target_w);
                    ui.set_max_width(target_w);

                if !node.spec.header_items.is_empty() {
                    ui.horizontal_wrapped(|ui| {
                        for item in &node.spec.header_items {
                            match item {
                                RedditHeaderItem::Badge { label, tone } => {
                                    ui.label(
                                        RichText::new(format!("[{label}]"))
                                            .size(badge_pt)
                                            .color(tone_color(*tone, p)),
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
                    });
                }

                if !node.spec.body_spans.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for span in &node.spec.body_spans {
                            let mut rt = RichText::new(&span.text).size(body_pt);
                            if span.bold {
                                rt = rt.strong();
                            }
                            if span.link.is_some() {
                                rt = rt.color(p.accent);
                                if ui.link(rt).clicked()
                                    && let Some(target) = span.link.clone()
                                {
                                    emit(RedditMessage::OpenLink { tab_id, target });
                                }
                            } else {
                                let styled = match span.style {
                                    scry_core::RichTextStyle::Quote => rt.color(p.accent_green),
                                    scry_core::RichTextStyle::InlineCode
                                    | scry_core::RichTextStyle::BlockCode => rt
                                        .monospace()
                                        .background_color(p.bg_surface)
                                        .color(p.text_primary),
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

                if let Some(grid) = &node.spec.media_grid {
                    ui.add_space(4.0);
                    render_egui_reddit_media_grid(
                        ui,
                        tab_id,
                        node.item_key,
                        grid,
                        sess,
                        store,
                        (cap_w - 24.0).max(200.0),
                        p,
                        emit,
                    );
                }

                if !node.spec.footer_pills.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for pill in &node.spec.footer_pills {
                            if let Some(target) = &pill.action {
                                if ui
                                    .small_button(RichText::new(&pill.label).size(badge_pt))
                                    .clicked()
                                {
                                    emit(RedditMessage::OpenLink {
                                        tab_id,
                                        target: target.clone(),
                                    });
                                }
                            } else {
                                ui.label(
                                    RichText::new(&pill.label)
                                        .size(badge_pt)
                                        .color(tone_color(pill.tone, p)),
                                );
                            }
                        }
                    });
                }

                if !node.children.is_empty() && can_indent_children {
                    ui.add_space(6.0);
                    for child in &node.children {
                        render_egui_nested_node(
                            ui,
                            tab_id,
                            child,
                            sess,
                            store,
                            visual_depth.saturating_add(1),
                            max_visual_depth,
                            nested_slots,
                            font_scale,
                            p,
                            emit,
                        );
                        ui.add_space(6.0);
                    }
                }
            });
    });

    let mut total_rect = card_resp.response.rect;
    if is_nested {
        let r = card_resp.response.rect;
        let rail_x = r.left() + 4.0;
        ui.painter().line_segment(
            [egui::pos2(rail_x, r.top() + 4.0), egui::pos2(rail_x, r.bottom() - 4.0)],
            Stroke::new(2.0, rail_col),
        );
        nested_slots.push((
            node.item_key,
            CardSlotRects {
                card_rect: r,
                body_rect: r,
                media_rect: None,
            },
        ));
    }

    if !node.children.is_empty() && !can_indent_children {
        ui.add_space(6.0);
        for child in &node.children {
            let child_rect = render_egui_nested_node(
                ui,
                tab_id,
                child,
                sess,
                store,
                visual_depth,
                max_visual_depth,
                nested_slots,
                font_scale,
                p,
                emit,
            );
            total_rect = total_rect.union(child_rect);
            ui.add_space(6.0);
        }
    }
    total_rect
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
                            if !is_priv {
                                let lbl = if sess.is_archived {
                                    "💾 Archived"
                                } else {
                                    "💾 Archive"
                                };
                                if ui.selectable_label(sess.is_archived, lbl).clicked() {
                                    emit(RedditMessage::ToggleArchiveThread(tab_id));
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
                        let rect = render_egui_reddit_card(
                            ui,
                            tab_id,
                            0,
                            &op_card,
                            sess,
                            snap.media,
                            font_scale,
                            &p,
                            emit,
                        );
                        (
                            0,
                            CardSlotRects {
                                card_rect: rect,
                                body_rect: rect,
                                media_rect: None,
                            },
                        )
                    } else if let Some(root_node) = comment_roots.get(idx - 1) {
                        let rect = render_egui_nested_node(
                            ui,
                            tab_id,
                            root_node,
                            sess,
                            snap.media,
                            0,
                            max_visual_depth,
                            &mut nested_slots,
                            font_scale,
                            &p,
                            emit,
                        );
                        (
                            root_node.item_key,
                            CardSlotRects {
                                card_rect: rect,
                                body_rect: rect,
                                media_rect: None,
                            },
                        )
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
                            let rect = render_egui_reddit_card(
                                ui,
                                tab_id,
                                idx as u64,
                                spec,
                                sess,
                                snap.media,
                                font_scale,
                                &p,
                                emit,
                            );
                            (
                                idx as u64,
                                CardSlotRects {
                                    card_rect: rect,
                                    body_rect: rect,
                                    media_rect: None,
                                },
                            )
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
}
