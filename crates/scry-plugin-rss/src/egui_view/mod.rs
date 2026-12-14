//! `egui` `0.38` [`PluginView<RssCore>`] implementation (`RssEguiView`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{Frame, Margin, RichText, Stroke};
use scry_core::{
    CardWidthMode, TabId, TabViewCache, TimestampDisplayMode,
};
use scry_egui::{
    AppPalette, CardMediaGrid, CardMediaGridTile, CardSlotRects, CustomColorsExt, EguiViewContext,
    EguiVirtualStreamState, IntoRegisteredPlugin, OffscreenRenderOptions,
    OffscreenScreenshotRenderer, PluginSnapshot, PluginView, RegisteredPluginBundle,
    RenderedScreenshot, UniversalCard, compute_egui_stream_geometry_key,
    render_egui_offscreen_with_options, universal_card_colored_pill,
};
use scry_runtime::{MediaStore, ScrollIntent, SharedPrivateBytes};

use crate::core::{RssCore, RssMessage, RssScreenshotJob, RssTabSession};
use crate::model::{RssEntry, RssRoute};

#[derive(Default)]
struct RssEguiTabCache {
    stream: EguiVirtualStreamState<String>,
    article_scroll: scry_egui::EguiScrollSurface,
    last_viewport: Option<(f32, f32)>,
}

#[derive(Default)]
pub struct RssEguiView {
    tabs: TabViewCache<RssEguiTabCache>,
}

impl RssEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the per-tab [`EguiVirtualStreamState`] if this tab has been viewed.
    pub fn stream_state(&self, tab_id: TabId) -> Option<&EguiVirtualStreamState<String>> {
        self.tabs.get(tab_id).map(|t| &t.stream)
    }

    fn ensure_tab_mut(&mut self, tab_id: TabId, is_private: bool) -> &mut RssEguiTabCache {
        self.tabs
            .get_or_insert_with(tab_id, is_private, RssEguiTabCache::default)
    }

    fn compute_state_hash(
        route: &RssRoute,
        sess: &RssTabSession,
        timestamp_mode: TimestampDisplayMode,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        route.hash(&mut h);
        sess.unread_only.hash(&mut h);
        sess.filter_query.hash(&mut h);
        sess.entries.len().hash(&mut h);
        sess.subscriptions.len().hash(&mut h);
        let read_mask: u64 = sess.entries.iter().fold(0u64, |acc, e| {
            acc.rotate_left(1) ^ u64::from(e.is_read) ^ e.key
        });
        read_mask.hash(&mut h);
        sess.stream.layout_geometry_hash().hash(&mut h);
        timestamp_mode.hash(&mut h);
        h.finish()
    }
}

impl IntoRegisteredPlugin for RssCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, RssEguiView::new())
    }
}

use crate::core::card_spec::{
    RSS_CARD_PADDING, build_rss_entry_card_model, estimate_entry_height_px, rss_card_outer_width,
    rss_scaled_pt as scaled_pt,
};

fn egui_card_action_btn(
    ui: &mut egui::Ui,
    label: &str,
    font_size: f32,
    p: &AppPalette,
) -> egui::Response {
    let prev_pad = ui.spacing().button_padding;
    let prev_widgets = ui.visuals().widgets.clone();
    ui.spacing_mut().button_padding = egui::vec2(8.0, 4.0);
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
        w.active.weak_bg_fill = p.bg_card_hover;
        w.active.bg_fill = p.bg_card_hover;
        w.active.bg_stroke = Stroke::new(1.0, p.accent);
        w.active.fg_stroke.color = p.text_primary;
    }
    let resp = ui.add(
        egui::Button::new(RichText::new(label).size(font_size))
            .wrap_mode(egui::TextWrapMode::Extend)
            .corner_radius(egui::CornerRadius::same(4)),
    );
    ui.visuals_mut().widgets = prev_widgets;
    ui.spacing_mut().button_padding = prev_pad;
    resp
}

#[allow(clippy::too_many_arguments)]
fn render_egui_rss_entry_card(
    ui: &mut egui::Ui,
    tab_id: TabId,
    vis_idx: usize,
    entry: &RssEntry,
    sess: &RssTabSession,
    store: &MediaStore,
    outer_w: f32,
    font_scale: f32,
    timestamp_mode: TimestampDisplayMode,
    is_focused: bool,
    search_highlight_on: bool,
    full_article: bool,
    for_screenshot: bool,
    hint_mode: Option<&scry_core::HintModeState>,
    p: &AppPalette,
    emit: &mut dyn FnMut(RssMessage),
) -> CardSlotRects {
    let model = build_rss_entry_card_model(entry, font_scale, timestamp_mode, full_article);
    let badge_pt = model.badge_pt;
    let header_pt = model.header_pt;
    let title_pt = model.title_pt;
    let body_pt = model.body_pt;

    let title_color = if model.is_dimmed {
        p.text_muted
    } else {
        p.text_primary
    };
    let body_color = if model.is_dimmed {
        p.text_muted
    } else {
        p.text_secondary
    };

    let is_selected = !for_screenshot && !full_article && sess.stream.is_card_selected(entry.key);
    let is_matched = !for_screenshot
        && !full_article
        && search_highlight_on
        && sess.search_matches.binary_search(&vis_idx).is_ok();
    let semantic_border = (entry.is_read && !is_selected).then_some((p.border_subtle, 1.0));

    let pending_msgs: RefCell<Vec<RssMessage>> = RefCell::new(Vec::new());
    let pending_ref = &pending_msgs;

    let mut card = UniversalCard::new(vis_idx, p)
        .outer_width(Some(outer_w))
        .padding(RSS_CARD_PADDING)
        .font_scale(font_scale)
        .for_screenshot(for_screenshot)
        .semantic_border(semantic_border);

    if !for_screenshot {
        card = card
            .focused(is_focused && !full_article)
            .matched(is_matched);
        if !full_article {
            card = card.selectable(is_selected);
        }
    }

    let is_read = entry.is_read;
    let pill_label = model.read_badge_label;
    let is_unread_accent = model.is_unread_accent;
    let badge_w = model.read_badge_width;
    let author_opt = model.author;
    let timestamp_opt = model.timestamp_label;
    card = card.header_left(move |ui| {
        let (fill, stroke_col, fg) = if !is_unread_accent {
            (p.bg_input, p.border_subtle, p.text_muted)
        } else {
            (
                p.accent,
                p.accent,
                scry_egui::contrast_text_on_color(p, p.accent),
            )
        };
        ui.allocate_ui_with_layout(
            egui::vec2(badge_w, (18.0 * font_scale).round()),
            egui::Layout::centered_and_justified(egui::Direction::LeftToRight),
            |ui| {
                let _ = universal_card_colored_pill(
                    ui,
                    pill_label,
                    badge_pt,
                    egui::vec2(6.0, 2.0),
                    4,
                    fill,
                    Stroke::new(1.0, stroke_col),
                    fg,
                );
            },
        );
        if let Some(ref author) = author_opt {
            ui.label(
                RichText::new(author)
                    .size(header_pt)
                    .color(p.text_secondary),
            );
        }
        if let Some(ref formatted) = timestamp_opt {
            ui.label(RichText::new(formatted).size(header_pt).color(p.text_muted));
        }
    });

    let title_str = entry.title.clone();
    let body_text = model.body_text;
    card = card.body(move |ui| {
        ui.label(
            RichText::new(&title_str)
                .size(title_pt)
                .strong()
                .color(title_color),
        );
        if !body_text.trim().is_empty() {
            ui.add_space(4.0);
            ui.label(RichText::new(&body_text).size(body_pt).color(body_color));
        }
    });

    if let Some(ref media_url) = entry.media_url
        && let Some(mk) = sess.media_key_for_url(media_url)
    {
        let media_w = (outer_w - RSS_CARD_PADDING.left - RSS_CARD_PADDING.right - 2.0).max(200.0);
        let item_key = entry.key;
        let exp = sess.stream.media_expansion_mode(item_key, None);
        let kind = crate::core::rss_media_tile_kind(media_url);
        card = card.media_after_body(move |ui| {
            let tile = CardMediaGridTile::new()
                .thumbnail_maybe(Some(mk.clone()))
                .full_media_maybe(Some(mk))
                .kind(kind)
                .expansion_mode(exp);
            let grid = CardMediaGrid::for_item(item_key)
                .tab_id(Some(tab_id))
                .layout_bounds(media_w, 380.0)
                .after_body(true)
                .push_tile(tile);
            let g_resp = grid.show(ui, store, p);
            if !for_screenshot {
                for t_resp in g_resp.tiles {
                    if t_resp.toggle_zoom_clicked
                        && let Ok(mut q) = pending_ref.try_borrow_mut()
                    {
                        q.push(RssMessage::ToggleMediaZoom {
                            tab_id,
                            entry_key: item_key,
                        });
                    } else if t_resp.clicked
                        && let Ok(mut q) = pending_ref.try_borrow_mut()
                    {
                        q.push(RssMessage::ToggleMediaExpand {
                            tab_id,
                            entry_key: item_key,
                        });
                    }
                }
            }
        });
    }

    if !for_screenshot {
        let feed_url = entry.feed_url.clone();
        let entry_key = entry.key;
        let read_badge_owned = hint_mode
            .and_then(|hm| hm.badge_for(&format!("rss:read:{entry_key}")))
            .map(|b| (b.label.to_string(), b.matched_len, b.is_dimmed));
        let link_badge_owned = hint_mode
            .and_then(|hm| hm.badge_for(&format!("rss:link:{entry_key}")))
            .map(|b| (b.label.to_string(), b.matched_len, b.is_dimmed));
        let entry_id = entry.entry_id.clone();
        let link_opt = entry.link.clone();
        card = card.footer(move |ui| {
            ui.horizontal_wrapped(|ui| {
                if !full_article {
                    if let Some((ref lbl, matched_len, is_dimmed)) = read_badge_owned {
                        scry_egui::hint_mode::ui_inline_hint_badge(
                            ui,
                            scry_core::HintBadgeView {
                                label: lbl.as_str(),
                                matched_len,
                                is_dimmed,
                            },
                            p,
                        );
                    }
                    if egui_card_action_btn(ui, "Read Article", badge_pt, p).clicked()
                        && let Ok(mut q) = pending_ref.try_borrow_mut()
                    {
                        q.push(RssMessage::OpenArticle {
                            tab_id,
                            feed_url: feed_url.clone(),
                            entry_id: entry_id.clone(),
                        });
                    }
                } else if egui_card_action_btn(ui, "Back to Feed", badge_pt, p).clicked()
                    && let Ok(mut q) = pending_ref.try_borrow_mut()
                {
                    q.push(RssMessage::OpenFeed {
                        tab_id,
                        url: feed_url.clone(),
                    });
                }

                if let Some(ref link) = link_opt
                    && !link.trim().is_empty()
                {
                    if let Some((ref lbl, matched_len, is_dimmed)) = link_badge_owned {
                        scry_egui::hint_mode::ui_inline_hint_badge(
                            ui,
                            scry_core::HintBadgeView {
                                label: lbl.as_str(),
                                matched_len,
                                is_dimmed,
                            },
                            p,
                        );
                    }
                    let link_label = if full_article {
                        "Open in Browser"
                    } else {
                        "Open Link"
                    };
                    if egui_card_action_btn(ui, link_label, badge_pt, p).clicked()
                        && let Ok(mut q) = pending_ref.try_borrow_mut()
                    {
                        q.push(RssMessage::OpenExternalUrl {
                            tab_id,
                            url: link.clone(),
                        });
                    }
                }

                let toggle_label = if is_read { "Mark Unread" } else { "Mark Read" };
                if egui_card_action_btn(ui, toggle_label, badge_pt, p).clicked()
                    && let Ok(mut q) = pending_ref.try_borrow_mut()
                {
                    q.push(RssMessage::ToggleEntryRead {
                        tab_id,
                        feed_url: feed_url.clone(),
                        entry_id: entry_id.clone(),
                    });
                }
            });
        });
    }

    let resp = card.show(ui);
    let emitted_inner = !pending_msgs.borrow().is_empty();
    for msg in pending_msgs.into_inner() {
        emit(msg);
    }
    if !for_screenshot && !full_article {
        if resp.selection_toggled {
            emit(RssMessage::ToggleEntrySelection {
                tab_id,
                entry_key: entry.key,
            });
        } else if !emitted_inner && resp.clicked {
            emit(RssMessage::FocusEntry {
                tab_id,
                index: vis_idx,
            });
        }
    }

    CardSlotRects {
        card_rect: resp.card_rect,
        body_rect: resp.body_rect,
        media_rect: resp.media_rect,
    }
}

impl PluginView<RssCore> for RssEguiView {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &RssCore,
        tab_id: TabId,
        route: &RssRoute,
        snap: PluginSnapshot<'_, RssRoute, RssTabSession, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(RssMessage),
    ) {
        let p = ctx.palette;
        let font_scale = scry_core::post_font_scale(ctx.post_font_size);
        let sess = snap.tab(tab_id).unwrap_or(&core.default_session);
        let is_priv = ctx.is_private || snap.is_tab_private(tab_id);

        let title = sess
            .feed
            .as_ref()
            .map(|f| f.title.clone())
            .unwrap_or_else(|| route.default_title());
        let unread_count = sess.entries.iter().filter(|e| !e.is_read).count();

        // Top toolbar
        let mut toolbar_msgs: Vec<RssMessage> = Vec::new();
        let entries_pill = format!("{} entries", sess.entries.len());
        let unread_pill = (unread_count > 0).then(|| format!("{unread_count} unread"));
        let refreshed_pill = sess.formatted_refreshed_pill(ctx.timestamp_display_mode);
        scry_egui::ui_responsive_toolbar(
            ui,
            ("rss_toolbar", tab_id),
            &p,
            &mut toolbar_msgs,
            |ui, msgs| {
                let (_, _, _, title_pt) = scry_egui::ui_chrome_font_sizes(ui);
                ui.label(RichText::new(&title).size(title_pt).color(p.text_primary));
                let _ = scry_egui::ui_toolbar_pill(ui, &entries_pill, &p);
                if let Some(ref unread) = unread_pill {
                    let _ = scry_egui::ui_toolbar_pill(ui, unread, &p);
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
                    msgs.push(RssMessage::RefreshTab(tab_id));
                }
                if matches!(route, RssRoute::Subscriptions | RssRoute::Feed { .. }) {
                    if scry_egui::ui_toolbar_toggle_button(ui, "Unread Only", sess.unread_only, &p)
                        .clicked()
                    {
                        msgs.push(RssMessage::ToggleUnreadOnly(tab_id));
                    }
                    if scry_egui::ui_toolbar_button(ui, "Mark All Read", &p).clicked() {
                        msgs.push(RssMessage::MarkFeedAllRead(tab_id));
                    }
                    if sess.stream.selected_count() > 0 || sess.stream.is_selected_only() {
                        let sel_n = sess.stream.selected_count();
                        if scry_egui::icons::egui_toolbar_icon_toggle_button(
                            ui,
                            scry_core::IconId::Check,
                            &format!("Selected ({sel_n})"),
                            sess.stream.is_selected_only(),
                            &p,
                        )
                        .clicked()
                        {
                            msgs.push(RssMessage::ToggleSelectedOnly(tab_id));
                        }
                        if scry_egui::icons::egui_toolbar_icon_label_button(
                            ui,
                            scry_core::IconId::Xmark,
                            "Clear",
                            &p,
                        )
                        .clicked()
                        {
                            msgs.push(RssMessage::ClearEntrySelection(tab_id));
                        }
                    }
                }
                match route {
                    RssRoute::Feed { .. } => {
                        if !is_priv
                            && sess.feed.is_some()
                            && scry_egui::ui_toolbar_button(ui, "Subscribe", &p).clicked()
                        {
                            msgs.push(RssMessage::SubscribeCurrentFeed(tab_id));
                        }
                    }
                    RssRoute::Article { feed_url, .. } => {
                        if scry_egui::ui_toolbar_button(ui, "Back to Feed", &p).clicked() {
                            msgs.push(RssMessage::OpenFeed {
                                tab_id,
                                url: feed_url.clone(),
                            });
                        }
                        if let Some(link) = sess.entries.first().and_then(|e| e.link.clone())
                            && scry_egui::ui_toolbar_button(ui, "Open in Browser", &p).clicked()
                        {
                            msgs.push(RssMessage::OpenExternalUrl { tab_id, url: link });
                        }
                    }
                    RssRoute::Subscriptions => {}
                }
            },
            |ui, msgs| {
                match route {
                    RssRoute::Subscriptions => {
                        if !is_priv {
                            if scry_egui::ui_toolbar_button(ui, "Import OPML", &p).clicked() {
                                msgs.push(RssMessage::RequestImportOpmlDialog);
                            }
                            if scry_egui::ui_toolbar_button(ui, "Export OPML", &p).clicked() {
                                msgs.push(RssMessage::RequestExportOpmlDialog);
                            }
                        }
                    }
                    RssRoute::Feed { .. } | RssRoute::Article { .. } => {
                        if let Some(action) = scry_egui::ui_archive_toolbar_controls(
                            ui,
                            sess.archive_state,
                            is_priv,
                            sess.has_missing_archive_media(),
                            &p,
                        ) {
                            match action {
                                scry_egui::ArchiveToolbarAction::ToggleArchive => {
                                    msgs.push(RssMessage::ToggleArchiveFeed(tab_id));
                                }
                                scry_egui::ArchiveToolbarAction::ArchiveFullMedia => {
                                    msgs.push(RssMessage::ArchiveFeedFullMedia(tab_id));
                                }
                            }
                        }
                    }
                }

                if let Some(query) = scry_egui::ui_toolbar_filter_input(
                    ui,
                    egui::Id::unique(("rss_filter_input", tab_id)),
                    &sess.filter_query,
                    "Filter",
                    &p,
                ) {
                    msgs.push(RssMessage::SetFilterQuery { tab_id, query });
                }
            },
        );
        for msg in toolbar_msgs {
            emit(msg);
        }

        if let Some(ref err) = sess.error_message {
            Frame::NONE
                .inner_margin(Margin::symmetric(16, 6))
                .show(ui, |ui| {
                    ui.label(RichText::new(err).color(p.danger));
                });
        }

        // Subscriptions chips strip on Subscriptions route
        if matches!(route, RssRoute::Subscriptions) {
            Frame::NONE
                .inner_margin(Margin::symmetric(16, 6))
                .show(ui, |ui| {
                    if sess.subscriptions.is_empty() && !sess.loading {
                        ui.label(
                            RichText::new(
                                "No subscriptions yet. Open a feed URL or import an OPML file.",
                            )
                            .size(scaled_pt(12.0, font_scale))
                            .color(p.text_muted),
                        );
                    } else if !sess.subscriptions.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            let chip_pt = scaled_pt(11.0, font_scale);
                            for sub in &sess.subscriptions {
                                let label = if sub.title.trim().is_empty() {
                                    sub.feed_url.as_str()
                                } else {
                                    sub.title.as_str()
                                };
                                if egui_card_action_btn(ui, label, chip_pt, &p).clicked() {
                                    emit(RssMessage::OpenFeed {
                                        tab_id,
                                        url: sub.feed_url.clone(),
                                    });
                                }
                                if !is_priv && egui_card_action_btn(ui, "×", chip_pt, &p).clicked()
                                {
                                    emit(RssMessage::UnsubscribeFeed {
                                        tab_id,
                                        feed_url: sub.feed_url.clone(),
                                    });
                                }
                            }
                        });
                    }
                });
        }

        let vp_rect = ui.available_rect_before_wrap();
        let vp_w = vp_rect.width().max(320.0);
        let vp_h = vp_rect.height().max(240.0);
        let stream_avail_w = (vp_w - 32.0).max(240.0);
        let width_mode = core.settings.card_width_mode;
        let max_card_w = core.settings.max_card_width as f32;
        let card_outer_w = rss_card_outer_width(width_mode, max_card_w, stream_avail_w);

        if matches!(route, RssRoute::Article { .. }) {
            let tab_cache = self.ensure_tab_mut(tab_id, is_priv);
            for op in tab_cache.stream.drain_pending_scroll_ops() {
                tab_cache.article_scroll.push_op(op);
            }
            let out = tab_cache.article_scroll.show(
                ui,
                ("rss_egui_article", tab_id),
                ctx.smooth_keyboard_scrolling,
                ctx.scroll.focus_alignment,
                &p,
                |ui, _plan| {
                    Frame::NONE
                        .inner_margin(Margin::same(16))
                        .show(ui, |ui| {
                            if let Some(entry) = sess.entries.first() {
                                let _ = render_egui_rss_entry_card(
                                    ui,
                                    tab_id,
                                    0,
                                    entry,
                                    sess,
                                    snap.media,
                                    stream_avail_w,
                                    font_scale,
                                    ctx.timestamp_display_mode,
                                    false,
                                    false,
                                    true,
                                    false,
                                    ctx.hint_mode,
                                    &p,
                                    emit,
                                );
                            } else if !sess.loading {
                                ui.label(
                                    RichText::new(
                                        "Article not loaded yet. Click Refresh to fetch.",
                                    )
                                    .size(scaled_pt(13.0, font_scale))
                                    .color(p.text_muted),
                                );
                            }
                        });
                },
            );
            let new_y = out.scroll_y;
            let new_vp_h = out.viewport_rect.height().max(1.0);
            tab_cache.stream.stream.scroll_y = new_y;
            tab_cache.stream.stream.viewport_height = new_vp_h;
            let prev = tab_cache
                .last_viewport
                .unwrap_or((sess.stream.scroll_y, sess.stream.viewport_height));
            if (prev.0 - new_y).abs() > 0.5 || (prev.1 - new_vp_h).abs() > 0.5 {
                tab_cache.last_viewport = Some((new_y, new_vp_h));
                emit(RssMessage::SyncViewport {
                    tab_id,
                    scroll_y: new_y,
                    viewport_width: out.viewport_rect.width().max(0.0),
                    viewport_height: new_vp_h,
                    content_height: tab_cache.stream.stream.content_height.max(0.0),
                });
            }
            return;
        }

        let visible_indices = sess.visible_entry_indices();
        if visible_indices.is_empty() && !sess.loading {
            Frame::NONE.inner_margin(Margin::same(16)).show(ui, |ui| {
                ui.label(
                    RichText::new("No RSS entries to display.")
                        .size(scaled_pt(13.0, font_scale))
                        .color(p.text_muted),
                );
            });
            return;
        }

        let state_hash = Self::compute_state_hash(route, sess, ctx.timestamp_display_mode);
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
        let tab_cache = self.ensure_tab_mut(tab_id, is_priv);
        let (last_y, last_vp_h) = tab_cache
            .last_viewport
            .unwrap_or((sess.stream.scroll_y, sess.stream.viewport_height));

        let vstate = &mut tab_cache.stream;
        vstate.set_scroll_prefs(ctx.scroll);
        vstate.ensure_geometry_keys(width_key, filter_key);
        let total_items = visible_indices.len();
        vstate.stream.focused_idx = sess.stream.focused_idx.min(total_items.saturating_sub(1));

        let focused_idx = vstate.stream.focused_idx;
        vstate.show_virtual_cards_estimated(
            ui,
            ("rss_egui_stream", tab_id),
            filter_key,
            state_hash,
            total_items,
            |vis_idx| {
                visible_indices
                    .get(vis_idx)
                    .and_then(|&ei| sess.entries.get(ei))
                    .map_or(vis_idx as u64, |e| e.key)
            },
            |vis_idx, _| {
                if let Some(&ei) = visible_indices.get(vis_idx)
                    && let Some(entry) = sess.entries.get(ei)
                {
                    estimate_entry_height_px(entry, card_outer_w, font_scale)
                } else {
                    96.0
                }
            },
            16.0,
            16.0,
            8.0,
            &p,
            |ui, vis_idx| {
                if let Some(&ei) = visible_indices.get(vis_idx)
                    && let Some(entry) = sess.entries.get(ei)
                {
                    let slots = render_egui_rss_entry_card(
                        ui,
                        tab_id,
                        vis_idx,
                        entry,
                        sess,
                        snap.media,
                        card_outer_w,
                        font_scale,
                        ctx.timestamp_display_mode,
                        vis_idx == focused_idx,
                        ctx.search
                            .is_some_and(|s| s.highlight_enabled && !s.query.trim().is_empty()),
                        false,
                        false,
                        ctx.hint_mode,
                        &p,
                        emit,
                    );
                    (entry.key, slots)
                } else {
                    let rect = ui.available_rect_before_wrap();
                    (
                        vis_idx as u64,
                        CardSlotRects {
                            card_rect: rect,
                            body_rect: rect,
                            media_rect: None,
                        },
                    )
                }
            },
        );

        let new_y = vstate.stream.scroll_y.max(0.0);
        let new_h = vstate.stream.viewport_height.max(0.0);
        tab_cache.last_viewport = Some((new_y, new_h));
        if (new_y - last_y).abs() > 1.0 || (new_h - last_vp_h).abs() > 1.0 {
            emit(RssMessage::SyncViewport {
                tab_id,
                scroll_y: new_y,
                viewport_width: vstate.stream.viewport_width.max(0.0),
                viewport_height: new_h,
                content_height: vstate.stream.content_height.max(0.0),
            });
        }
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(Arc::new(|payload, private_bytes| {
            let job = payload
                .downcast_ref::<RssScreenshotJob>()
                .ok_or_else(|| "Invalid RssScreenshotJob payload".to_string())?;
            render_rss_screenshot_job(job, private_bytes)
        }))
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        let is_priv = self.tabs.is_private(intent.tab_id);
        self.ensure_tab_mut(intent.tab_id, is_priv)
            .stream
            .queue_scroll_intent(intent);
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        if let Some(tab) = self.tabs.get_mut(tab_id) {
            tab.article_scroll.cancel_autoscroll();
            tab.article_scroll.clear_pending_ops();
        }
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
}

/// Renders a toolkit-free [`RssScreenshotJob`] to a chrome-free PNG offscreen via `scry-egui`'s
/// `wgpu` offscreen rasterizer.
pub fn render_rss_screenshot_job(
    job: &RssScreenshotJob,
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    if job.captured_entries.is_empty() {
        return Err("No RSS entries to capture".to_string());
    }
    let palette = job.effective_theme.to_palette();
    let media_store = MediaStore::with_shared_private_bytes(private_bytes.clone());
    let scale = job.font_scale.clamp(0.5, 3.0);
    let vp_w = job.render_width.max(240.0);
    let width_mode = if job.full_article {
        CardWidthMode::Expand
    } else {
        job.settings.card_width_mode
    };
    let max_card_w = job.settings.max_card_width as f32;
    let stream_avail_w = (vp_w - 24.0).max(240.0);
    let card_outer_w = rss_card_outer_width(width_mode, max_card_w, stream_avail_w);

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
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let mut noop = |_msg: RssMessage| {};
                    for (idx, entry) in job.captured_entries.iter().enumerate() {
                        let _ = render_egui_rss_entry_card(
                            ui,
                            job.tab_id,
                            idx,
                            entry,
                            &job.tab_state,
                            &media_store,
                            card_outer_w,
                            scale,
                            TimestampDisplayMode::SystemTime,
                            false,
                            false,
                            job.full_article,
                            true,
                            None,
                            &palette,
                            &mut noop,
                        );
                    }
                });
            });
    })
}
