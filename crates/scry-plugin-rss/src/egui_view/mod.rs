//! `egui` `0.38` [`PluginView<RssCore>`] implementation (`RssEguiView`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{Frame, Margin, RichText, Stroke};
use scry_core::{
    CardMediaTileKind, CardPadding, CardWidthMode, TabId, TabViewCache, TimestampDisplayMode,
};
use scry_egui::{
    AppPalette, CardMediaGrid, CardMediaGridTile, CardSlotRects, CustomColorsExt, EguiViewContext,
    EguiVirtualStreamState, IntoRegisteredPlugin, OffscreenRenderOptions,
    OffscreenScreenshotRenderer, PluginSnapshot, PluginView, RegisteredPluginBundle,
    RenderedScreenshot, UniversalCard, compute_egui_stream_geometry_key,
    render_egui_offscreen_with_options, universal_card_colored_pill,
};
use scry_runtime::{MediaStore, ScrollIntent, SharedPrivateBytes, format_post_timestamp};

use crate::core::{RssCore, RssMessage, RssScreenshotJob, RssTabSession};
use crate::model::{RssEntry, RssRoute};

#[derive(Default)]
struct RssEguiTabCache {
    stream: EguiVirtualStreamState<String>,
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

const RSS_CARD_PADDING: CardPadding = CardPadding {
    top: 10.0,
    right: 12.0,
    bottom: 10.0,
    left: 12.0,
};

fn scaled_pt(base: f32, font_scale: f32) -> f32 {
    (base * font_scale).clamp(8.0, 48.0)
}

fn rss_card_outer_width(mode: CardWidthMode, max_card_width: f32, stream_avail_w: f32) -> f32 {
    let avail = stream_avail_w.max(240.0);
    match mode {
        CardWidthMode::Expand => avail,
        CardWidthMode::Fixed | CardWidthMode::Tight => {
            if max_card_width > 0.0 {
                avail.min(max_card_width.max(280.0))
            } else {
                avail
            }
        }
    }
}

fn entry_snippet(entry: &RssEntry, max_chars: usize) -> String {
    let raw = if !entry.summary.trim().is_empty() {
        entry.summary.trim()
    } else {
        entry.content_text.trim()
    };
    if raw.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (idx, ch) in raw.chars().enumerate() {
        if idx >= max_chars {
            out.push('…');
            break;
        }
        out.push(ch);
    }
    out
}

fn estimate_entry_height_px(entry: &RssEntry, outer_w: f32, font_scale: f32) -> f32 {
    let inner_w = (outer_w - RSS_CARD_PADDING.left - RSS_CARD_PADDING.right).max(180.0);
    let chars_per_line = (inner_w / (7.5 * font_scale)).max(24.0);
    let title_lines = ((entry.title.chars().count() as f32) / chars_per_line)
        .ceil()
        .clamp(1.0, 4.0);
    let snippet = entry_snippet(entry, 320);
    let body_lines = if snippet.is_empty() {
        0.0
    } else {
        ((snippet.chars().count() as f32) / chars_per_line)
            .ceil()
            .clamp(1.0, 6.0)
    };
    let media_h = if entry.media_url.is_some() { 180.0 } else { 0.0 };
    (68.0 + title_lines * 20.0 * font_scale + body_lines * 18.0 * font_scale + media_h).max(88.0)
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
    full_article: bool,
    for_screenshot: bool,
    p: &AppPalette,
    emit: &mut dyn FnMut(RssMessage),
) -> CardSlotRects {
    let badge_pt = scaled_pt(11.0, font_scale);
    let header_pt = scaled_pt(12.0, font_scale);
    let title_pt = scaled_pt(if full_article { 17.0 } else { 14.0 }, font_scale);
    let body_pt = scaled_pt(13.0, font_scale);

    let title_color = if entry.is_read && !full_article {
        p.text_muted
    } else {
        p.text_primary
    };
    let body_color = if entry.is_read && !full_article {
        p.text_muted
    } else {
        p.text_secondary
    };

    let semantic_border = if entry.is_read {
        Some((p.border_subtle, 1.0))
    } else {
        Some((p.border_color, 1.0))
    };

    let pending_msgs: RefCell<Vec<RssMessage>> = RefCell::new(Vec::new());
    let pending_ref = &pending_msgs;

    let mut card = UniversalCard::new(vis_idx, p)
        .outer_width(Some(outer_w))
        .padding(RSS_CARD_PADDING)
        .font_scale(font_scale)
        .for_screenshot(for_screenshot)
        .background_override(Some(p.bg_card))
        .semantic_border(semantic_border);

    if !for_screenshot {
        card = card.focused(is_focused && !full_article);
        if !full_article {
            card = card.selectable(sess.stream.is_card_selected(entry.key));
        }
    }

    let is_read = entry.is_read;
    let author_opt = entry.author.clone();
    let published_ts = entry.published_ts;
    card = card.header_left(move |ui| {
        let (pill_label, fill, stroke_col, fg) = if is_read {
            ("Read", p.bg_input, p.border_subtle, p.text_muted)
        } else {
            (
                "Unread",
                p.accent,
                p.accent,
                scry_egui::contrast_text_on_color(p, p.accent),
            )
        };
        ui.allocate_ui_with_layout(
            egui::vec2((58.0 * font_scale).round(), (18.0 * font_scale).round()),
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
        if let Some(ref author) = author_opt
            && !author.trim().is_empty()
        {
            ui.label(
                RichText::new(author)
                    .size(header_pt)
                    .color(p.text_secondary),
            );
        }
        if let Some(ts) = published_ts
            && ts > 0
        {
            let formatted = format_post_timestamp(ts, timestamp_mode, None);
            ui.label(RichText::new(formatted).size(header_pt).color(p.text_muted));
        }
    });

    let title_str = entry.title.clone();
    let body_text = if full_article {
        entry.body_text().to_string()
    } else {
        entry_snippet(entry, 320)
    };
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
        card = card.media_after_body(move |ui| {
            let tile = CardMediaGridTile::new()
                .thumbnail_maybe(Some(mk.clone()))
                .full_media_maybe(Some(mk))
                .kind(CardMediaTileKind::Image);
            let grid = CardMediaGrid::for_item(item_key)
                .tab_id(Some(tab_id))
                .layout_bounds(media_w, 380.0)
                .after_body(true)
                .push_tile(tile);
            let _ = grid.show(ui, store, p);
        });
    }

    if !for_screenshot {
        let feed_url = entry.feed_url.clone();
        let entry_id = entry.entry_id.clone();
        let link_opt = entry.link.clone();
        card = card.footer(move |ui| {
            ui.horizontal_wrapped(|ui| {
                if !full_article {
                    if ui
                        .small_button(RichText::new("Read Article").size(badge_pt))
                        .clicked()
                        && let Ok(mut q) = pending_ref.try_borrow_mut()
                    {
                        q.push(RssMessage::OpenArticle {
                            tab_id,
                            feed_url: feed_url.clone(),
                            entry_id: entry_id.clone(),
                        });
                    }
                } else if ui
                    .small_button(RichText::new("Back to Feed").size(badge_pt))
                    .clicked()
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
                    let link_label = if full_article {
                        "Open in Browser"
                    } else {
                        "Open Link"
                    };
                    if ui
                        .small_button(RichText::new(link_label).size(badge_pt))
                        .clicked()
                        && let Ok(mut q) = pending_ref.try_borrow_mut()
                    {
                        q.push(RssMessage::OpenExternalUrl {
                            tab_id,
                            url: link.clone(),
                        });
                    }
                }

                let toggle_label = if is_read { "Mark Unread" } else { "Mark Read" };
                if ui
                    .small_button(RichText::new(toggle_label).size(badge_pt))
                    .clicked()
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
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .inner_margin(Margin::symmetric(12, 8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(title)
                            .size(14.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.label(
                        RichText::new(format!("{} entries", sess.entries.len()))
                            .size(11.0)
                            .color(p.text_muted),
                    );
                    if unread_count > 0 {
                        ui.label(
                            RichText::new(format!("{unread_count} unread"))
                                .size(11.0)
                                .color(p.accent),
                        );
                    }
                    if let Some(refreshed) =
                        sess.formatted_refreshed_pill(ctx.timestamp_display_mode)
                    {
                        ui.label(RichText::new(refreshed).size(11.0).color(p.text_muted));
                    }

                    match route {
                        RssRoute::Subscriptions => {
                            if ui
                                .selectable_label(sess.unread_only, "Unread Only")
                                .clicked()
                            {
                                emit(RssMessage::ToggleUnreadOnly(tab_id));
                            }
                            if ui.button("Mark All Read").clicked() {
                                emit(RssMessage::MarkFeedAllRead(tab_id));
                            }
                            if sess.stream.selected_count() > 0 || sess.stream.is_selected_only() {
                                let sel_n = sess.stream.selected_count();
                                if ui
                                    .selectable_label(
                                        sess.stream.is_selected_only(),
                                        format!("☑ Selected ({sel_n})"),
                                    )
                                    .clicked()
                                {
                                    emit(RssMessage::ToggleSelectedOnly(tab_id));
                                }
                                if ui.button("✕ Clear").clicked() {
                                    emit(RssMessage::ClearEntrySelection(tab_id));
                                }
                            }
                            if !is_priv {
                                if ui.button("Import OPML").clicked() {
                                    emit(RssMessage::RequestImportOpmlDialog);
                                }
                                if ui.button("Export OPML").clicked() {
                                    emit(RssMessage::RequestExportOpmlDialog);
                                }
                            }
                        }
                        RssRoute::Feed { .. } => {
                            if ui
                                .selectable_label(sess.unread_only, "Unread Only")
                                .clicked()
                            {
                                emit(RssMessage::ToggleUnreadOnly(tab_id));
                            }
                            if ui.button("Mark All Read").clicked() {
                                emit(RssMessage::MarkFeedAllRead(tab_id));
                            }
                            if sess.stream.selected_count() > 0 || sess.stream.is_selected_only() {
                                let sel_n = sess.stream.selected_count();
                                if ui
                                    .selectable_label(
                                        sess.stream.is_selected_only(),
                                        format!("☑ Selected ({sel_n})"),
                                    )
                                    .clicked()
                                {
                                    emit(RssMessage::ToggleSelectedOnly(tab_id));
                                }
                                if ui.button("✕ Clear").clicked() {
                                    emit(RssMessage::ClearEntrySelection(tab_id));
                                }
                            }
                            if !is_priv && sess.feed.is_some() && ui.button("Subscribe").clicked() {
                                emit(RssMessage::SubscribeCurrentFeed(tab_id));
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
                                        emit(RssMessage::ToggleArchiveFeed(tab_id));
                                    }
                                    scry_egui::ArchiveToolbarAction::ArchiveFullMedia => {
                                        emit(RssMessage::ArchiveFeedFullMedia(tab_id));
                                    }
                                }
                            }
                        }
                        RssRoute::Article { feed_url, .. } => {
                            if ui.button("Back to Feed").clicked() {
                                emit(RssMessage::OpenFeed {
                                    tab_id,
                                    url: feed_url.clone(),
                                });
                            }
                            if let Some(link) = sess.entries.first().and_then(|e| e.link.clone())
                                && ui.button("Open in Browser").clicked()
                            {
                                emit(RssMessage::OpenExternalUrl { tab_id, url: link });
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
                                        emit(RssMessage::ToggleArchiveFeed(tab_id));
                                    }
                                    scry_egui::ArchiveToolbarAction::ArchiveFullMedia => {
                                        emit(RssMessage::ArchiveFeedFullMedia(tab_id));
                                    }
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
                        emit(RssMessage::SetFilterQuery {
                            tab_id,
                            query: filter_draft,
                        });
                    }
                    if scry_egui::ui_toolbar_refresh_button(
                        ui,
                        scry_core::RefreshWave::from_active(sess.loading),
                        &p,
                    )
                    .clicked()
                    {
                        emit(RssMessage::RefreshTab(tab_id));
                    }
                });
            });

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
                            for sub in &sess.subscriptions {
                                let label = if sub.title.trim().is_empty() {
                                    sub.feed_url.as_str()
                                } else {
                                    sub.title.as_str()
                                };
                                if ui.small_button(label).clicked() {
                                    emit(RssMessage::OpenFeed {
                                        tab_id,
                                        url: sub.feed_url.clone(),
                                    });
                                }
                                if !is_priv && ui.small_button("×").clicked() {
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
            let pending_ops = tab_cache.stream.drain_pending_scroll_ops();
            let smooth_kb = ctx.smooth_keyboard_scrolling;
            let scroll_id_salt = ("rss_egui_article", tab_id);
            let scroll_id = ui.make_persistent_id(scroll_id_salt);
            let known_max_y = scry_egui::load_known_max_scroll_y(ui.ctx(), scroll_id);
            let cur_y = tab_cache.stream.stream.scroll_y;
            let mut scroll_plan = scry_egui::NonVirtualScrollPlan::new(cur_y, known_max_y, None);
            scroll_plan.focus_scroll_alignment = ctx.scroll.focus_alignment;
            for op in &pending_ops {
                scroll_plan.apply_op(op, smooth_kb);
            }
            let mut scroll_area = egui::ScrollArea::vertical()
                .id_salt(scroll_id_salt)
                .animated(smooth_kb)
                .auto_shrink([false, false]);
            if let Some(y) = scroll_plan.override_y {
                scroll_area = scroll_area.vertical_scroll_offset(y);
            }
            let scroll_y = &mut tab_cache.stream.stream.scroll_y;
            let autoscroll = &mut tab_cache.stream.autoscroll;
            let sa_out = autoscroll.show_scroll_area(
                ui,
                scroll_area,
                !pending_ops.is_empty(),
                scroll_y,
                &p,
                |ui| {
                    scroll_plan.begin_content(ui);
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
                                    true,
                                    false,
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
                    scroll_plan.end_content(ui, smooth_kb);
                },
            );
            let _ = scry_egui::store_known_max_scroll_y(
                ui.ctx(),
                scroll_id,
                sa_out.content_size.y,
                sa_out.inner_rect.height(),
            );
            let new_y = sa_out.state.clamped_offset().y.max(0.0);
            let new_vp_h = sa_out.inner_rect.height().max(1.0);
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
                    viewport_height: new_vp_h,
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
                        false,
                        false,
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
                viewport_height: new_h,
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
                            job.full_article,
                            true,
                            &palette,
                            &mut noop,
                        );
                    }
                });
            });
    })
}
