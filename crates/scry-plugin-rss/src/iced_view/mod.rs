//! `iced` `0.15-dev` [`PluginView<RssCore>`] implementation (`RssIcedView`).

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use iced::widget::{Id, Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length, Task, Widget};
use scry_core::{CardWidthMode, TabId, TimestampDisplayMode};
use scry_iced::{
    AppPalette, CardMediaGrid, CardMediaGridTile, CoreUpdateContext, CustomColorsExt,
    IntoRegisteredPlugin, KeyedVirtualColumn, MeasuredLayoutCache, MediaCache,
    OffscreenScreenshotRenderer, PageLayout, PluginSnapshot, PluginStateRef, PluginView,
    PluginViewContext, RegisteredPluginBundle, RenderedScreenshot, RwLockTabViewCache,
    SharedPrivateBytes, StreamScrollFilter, Toolbar, UniversalCard, ViewEvent,
    VirtualSliceMountSpec, card_padding_to_iced, compute_stream_geometry_key,
    mount_virtual_stream_slice, render_element_to_rendered_screenshot, should_emit_stream_scroll,
    toolbar_button, toolbar_button_style, toolbar_toggle_button, wrap_screenshot_card_column,
};
use scry_runtime::ScrollIntent;

use crate::core::{RssCore, RssMessage, RssScreenshotJob, RssTabSession};
use crate::model::{RssEntry, RssRoute};

#[derive(Debug, Clone)]
pub enum RssIcedViewMsg {
    Noop,
}

#[derive(Default)]
pub struct RssIcedView {
    scroll_prefs: scry_core::ScrollPrefs,
    layout_caches: RwLockTabViewCache<Arc<RwLock<MeasuredLayoutCache>>>,
}

impl RssIcedView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the per-tab [`MeasuredLayoutCache`] if this tab has been viewed.
    pub fn layout_cache(&self, tab_id: TabId) -> Option<Arc<RwLock<MeasuredLayoutCache>>> {
        self.layout_caches.get_cloned(tab_id)
    }

    fn layout_cache_for_tab(
        &self,
        tab_id: TabId,
        is_private: bool,
    ) -> Arc<RwLock<MeasuredLayoutCache>> {
        self.layout_caches
            .get_cloned_or_insert_with(tab_id, is_private, || {
                Arc::new(RwLock::new(MeasuredLayoutCache::default()))
            })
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

pub fn rss_scroller_id(tab_id: TabId) -> Id {
    Id::from(format!("rss_stream_scroll_{tab_id}"))
}

pub fn rss_card_id(tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!("rss_card_{tab_id}_{item_key}"))
}

impl IntoRegisteredPlugin for RssCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, RssIcedView::new())
    }
}

use crate::core::card_spec::{
    RSS_CARD_PADDING, build_rss_entry_card_model, estimate_entry_height_px, rss_card_outer_width,
    rss_scaled_pt as scaled_pt,
};

fn card_badge<'a, Message: 'a>(
    label: impl Into<String>,
    font_size: f32,
    is_accent: bool,
    p: &AppPalette,
) -> Element<'a, Message> {
    let pal = *p;
    container(
        text(label.into())
            .size(font_size)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(if is_accent {
                scry_iced::theme::contrast_text_on_color(&pal, pal.accent)
            } else {
                pal.text_muted
            }),
    )
    .padding([2, 7])
    .style(move |_theme| container::Style {
        background: Some(if is_accent { pal.accent } else { pal.bg_input }.into()),
        border: iced::Border {
            color: if is_accent {
                pal.accent
            } else {
                pal.border_subtle
            },
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

fn card_action_btn<'a, Message: 'a + Clone>(
    label: impl Into<String>,
    font_size: f32,
    p: &AppPalette,
    on_press: Message,
) -> Element<'a, Message> {
    let pal = *p;
    button(
        text(label.into())
            .size(font_size)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([4, 8])
    .style(move |_theme, status| toolbar_button_style(&pal, status))
    .on_press(on_press)
    .boxed()
}

#[allow(clippy::too_many_arguments)]
fn render_rss_entry_card<'a>(
    tab_id: TabId,
    vis_idx: usize,
    entry: &RssEntry,
    sess: &RssTabSession,
    media_cache: &scry_iced::MediaCache,
    outer_w: f32,
    width_mode: CardWidthMode,
    is_focused: bool,
    full_article: bool,
    for_screenshot: bool,
    ctx: &PluginViewContext<'a>,
    p: &AppPalette,
) -> Element<'a, ViewEvent<RssMessage, RssIcedViewMsg>> {
    let pal = *p;
    let font_scale = scry_core::post_font_scale(ctx.post_font_size);
    let model = build_rss_entry_card_model(entry, font_scale, ctx.timestamp_display_mode, full_article);
    let badge_pt = model.badge_pt;
    let header_pt = model.header_pt;
    let title_pt = model.title_pt;
    let body_pt = model.body_pt;

    let title_color = if model.is_dimmed {
        pal.text_muted
    } else {
        pal.text_primary
    };
    let body_color = if model.is_dimmed {
        pal.text_muted
    } else {
        pal.text_secondary
    };

    let is_selected = !for_screenshot && !full_article && sess.stream.is_card_selected(entry.key);
    let search_highlight_on = ctx
        .search
        .is_some_and(|s| s.highlight_enabled && !s.query.trim().is_empty());
    let is_matched = !for_screenshot
        && !full_article
        && search_highlight_on
        && sess.search_matches.binary_search(&vis_idx).is_ok();

    let mut card = UniversalCard::new(vis_idx, &pal)
        .padding(card_padding_to_iced(RSS_CARD_PADDING))
        .width(if width_mode == CardWidthMode::Expand || full_article {
            Length::Fill
        } else {
            Length::Fixed(outer_w)
        })
        .font_scale(font_scale)
        .for_screenshot(for_screenshot)
        .semantic_border((entry.is_read && !is_selected).then_some((pal.border_subtle, 1.0)));

    if !for_screenshot {
        card = card
            .id(rss_card_id(tab_id, entry.key))
            .focused(is_focused && !full_article)
            .matched(is_matched);
        if !full_article {
            card = card
                .modifiers(ctx.modifiers)
                .selectable(
                    is_selected,
                    ViewEvent::Core(RssMessage::ToggleEntrySelection {
                        tab_id,
                        entry_key: entry.key,
                    }),
                )
                .on_press(ViewEvent::Core(RssMessage::FocusEntry {
                    tab_id,
                    index: vis_idx,
                }));
        }
    }

    // Header row: Read/Unread pill (fixed width so Read <-> Unread never shifts author/timestamp)
    card = card.push_header_item(
        container(card_badge(
            model.read_badge_label,
            badge_pt,
            model.is_unread_accent,
            &pal,
        ))
        .width(Length::Fixed(model.read_badge_width))
        .align_x(iced::alignment::Horizontal::Center)
        .boxed(),
    );
    if let Some(ref author) = model.author {
        card = card.push_header_item(
            text(author.clone())
                .size(header_pt)
                .color(pal.text_secondary)
                .boxed(),
        );
    }
    if let Some(ref formatted) = model.timestamp_label {
        card = card.push_header_item(text(formatted.clone()).size(header_pt).color(pal.text_muted).boxed());
    }

    // Body: title + summary/full content
    let mut body_col: iced::widget::Column<Element<'a, ViewEvent<RssMessage, RssIcedViewMsg>>> =
        column![
            text(entry.title.clone())
                .size(title_pt)
                .font(iced::Font {
                    weight: iced::font::Weight::Bold,
                    ..iced::Font::DEFAULT
                })
                .color(title_color)
                .boxed()
        ]
        .spacing(6);

    let body_text = model.body_text;
    if !body_text.trim().is_empty() {
        body_col = body_col.push(text(body_text).size(body_pt).color(body_color).boxed());
    }
    card = card.body(body_col.width(Length::Fill).boxed());

    // Optional media preview when cached in MediaStore/downloaded_media
    if let Some(ref media_url) = entry.media_url
        && let Some(mk) = sess.media_key_for_url(media_url)
    {
        let media_w = (outer_w - RSS_CARD_PADDING.left - RSS_CARD_PADDING.right - 4.0).max(200.0);
        let exp = sess.stream.media_expansion_mode(entry.key, None);
        let kind = crate::core::rss_media_tile_kind(media_url);
        let mut tile = CardMediaGridTile::for_item_tile(entry.key, 0)
            .thumbnail_maybe(Some(mk.clone()))
            .full_media_maybe(Some(mk))
            .kind(kind)
            .expansion_mode(exp);
        if !for_screenshot {
            tile = tile
                .on_press(ViewEvent::Core(RssMessage::ToggleMediaExpand {
                    tab_id,
                    entry_key: entry.key,
                }))
                .on_toggle_zoom(ViewEvent::Core(RssMessage::ToggleMediaZoom {
                    tab_id,
                    entry_key: entry.key,
                }));
        }
        let grid = CardMediaGrid::for_item(entry.key)
            .layout_bounds(media_w, 380.0)
            .after_body(true)
            .view_context(ctx)
            .push_tile(tile);
        card = card.media_after_body(grid.build(media_cache, &pal).element);
    }

    // Footer actions (suppressed in offscreen screenshots)
    if !for_screenshot {
        let mut footer = row![].spacing(6).align_y(Alignment::Center);
        if !full_article {
            if let Some(badge) = ctx
                .hint_mode
                .and_then(|hm| hm.badge_for(&format!("rss:read:{}", entry.key)))
            {
                footer = footer.push(scry_iced::hint_mode::view_hint_badge(badge, &pal));
            }
            footer = footer.push(card_action_btn(
                "Read Article",
                badge_pt,
                &pal,
                ViewEvent::Core(RssMessage::OpenArticle {
                    tab_id,
                    feed_url: entry.feed_url.clone(),
                    entry_id: entry.entry_id.clone(),
                }),
            ));
        } else {
            footer = footer.push(card_action_btn(
                "Back to Feed",
                badge_pt,
                &pal,
                ViewEvent::Core(RssMessage::OpenFeed {
                    tab_id,
                    url: entry.feed_url.clone(),
                }),
            ));
        }
        if let Some(ref link) = entry.link
            && !link.trim().is_empty()
        {
            if let Some(badge) = ctx
                .hint_mode
                .and_then(|hm| hm.badge_for(&format!("rss:link:{}", entry.key)))
            {
                footer = footer.push(scry_iced::hint_mode::view_hint_badge(badge, &pal));
            }
            footer = footer.push(card_action_btn(
                if full_article {
                    "Open in Browser"
                } else {
                    "Open Link"
                },
                badge_pt,
                &pal,
                ViewEvent::Core(RssMessage::OpenExternalUrl {
                    tab_id,
                    url: link.clone(),
                }),
            ));
        }
        footer = footer.push(card_action_btn(
            if entry.is_read {
                "Mark Unread"
            } else {
                "Mark Read"
            },
            badge_pt,
            &pal,
            ViewEvent::Core(RssMessage::ToggleEntryRead {
                tab_id,
                feed_url: entry.feed_url.clone(),
                entry_id: entry.entry_id.clone(),
            }),
        ));

        card = card.footer(footer.wrap().boxed());
    }
    card.into_element()
}

impl PluginView<RssCore> for RssIcedView {
    type ViewMessage = RssIcedViewMsg;

    fn view<'a>(
        &'a self,
        core: &'a RssCore,
        tab_id: TabId,
        route: &RssRoute,
        snap: PluginSnapshot<'a, RssRoute, RssTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<RssMessage, Self::ViewMessage>> {
        let p = ctx.palette;
        let sess = snap.tab(tab_id).unwrap_or(&core.default_session);
        let is_priv = snap.is_tab_private(tab_id);

        let title = sess
            .feed
            .as_ref()
            .map(|f| f.title.clone())
            .unwrap_or_else(|| route.default_title());
        let unread_count = sess.entries.iter().filter(|e| !e.is_read).count();

        let mut tb = Toolbar::new(&p)
            .title(title)
            .push_pill(format!("{} entries", sess.entries.len()));
        if unread_count > 0 {
            tb = tb.push_pill(format!("{unread_count} unread"));
        }
        if let Some(refreshed) = sess.formatted_refreshed_pill(ctx.timestamp_display_mode) {
            tb = tb.push_pill(refreshed);
        }
        tb = tb.refresh(sess.loading, ViewEvent::Core(RssMessage::RefreshTab(tab_id)));

        match route {
            RssRoute::Subscriptions => {
                tb = tb.push_left(toolbar_toggle_button(
                    "Unread Only",
                    sess.unread_only,
                    &p,
                    ViewEvent::Core(RssMessage::ToggleUnreadOnly(tab_id)),
                ));
                tb = tb.push_left(toolbar_button(
                    "Mark All Read",
                    &p,
                    ViewEvent::Core(RssMessage::MarkFeedAllRead(tab_id)),
                ));
                if sess.stream.selected_count() > 0 || sess.stream.is_selected_only() {
                    let sel_n = sess.stream.selected_count();
                    tb = tb.push_left(scry_iced::icons::toolbar_icon_label_button(
                        scry_core::IconId::Check,
                        11.0,
                        format!("Selected ({sel_n})"),
                        12.0,
                        &p,
                        sess.stream.is_selected_only().then_some(p.accent),
                        ViewEvent::Core(RssMessage::ToggleSelectedOnly(tab_id)),
                    ));
                    tb = tb.push_left(scry_iced::icons::toolbar_icon_label_button(
                        scry_core::IconId::Xmark,
                        11.0,
                        "Clear",
                        12.0,
                        &p,
                        None,
                        ViewEvent::Core(RssMessage::ClearEntrySelection(tab_id)),
                    ));
                }
                if !is_priv {
                    tb = tb.push_right(toolbar_button(
                        "Import OPML",
                        &p,
                        ViewEvent::Core(RssMessage::RequestImportOpmlDialog),
                    ));
                    tb = tb.push_right(toolbar_button(
                        "Export OPML",
                        &p,
                        ViewEvent::Core(RssMessage::RequestExportOpmlDialog),
                    ));
                }
            }
            RssRoute::Feed { .. } => {
                tb = tb.push_left(toolbar_toggle_button(
                    "Unread Only",
                    sess.unread_only,
                    &p,
                    ViewEvent::Core(RssMessage::ToggleUnreadOnly(tab_id)),
                ));
                tb = tb.push_left(toolbar_button(
                    "Mark All Read",
                    &p,
                    ViewEvent::Core(RssMessage::MarkFeedAllRead(tab_id)),
                ));
                if sess.stream.selected_count() > 0 || sess.stream.is_selected_only() {
                    let sel_n = sess.stream.selected_count();
                    tb = tb.push_left(scry_iced::icons::toolbar_icon_label_button(
                        scry_core::IconId::Check,
                        11.0,
                        format!("Selected ({sel_n})"),
                        12.0,
                        &p,
                        sess.stream.is_selected_only().then_some(p.accent),
                        ViewEvent::Core(RssMessage::ToggleSelectedOnly(tab_id)),
                    ));
                    tb = tb.push_left(scry_iced::icons::toolbar_icon_label_button(
                        scry_core::IconId::Xmark,
                        11.0,
                        "Clear",
                        12.0,
                        &p,
                        None,
                        ViewEvent::Core(RssMessage::ClearEntrySelection(tab_id)),
                    ));
                }
                if !is_priv && sess.feed.is_some() {
                    tb = tb.push_left(toolbar_button(
                        "Subscribe",
                        &p,
                        ViewEvent::Core(RssMessage::SubscribeCurrentFeed(tab_id)),
                    ));
                }
                if let Some(archive_ctrl) = scry_iced::view_archive_toolbar_controls(
                    sess.archive_state,
                    is_priv,
                    sess.has_missing_archive_media(),
                    p,
                    ViewEvent::Core(RssMessage::ToggleArchiveFeed(tab_id)),
                    ViewEvent::Core(RssMessage::ArchiveFeedFullMedia(tab_id)),
                ) {
                    tb = tb.push_right(archive_ctrl);
                }
            }
            RssRoute::Article { feed_url, .. } => {
                tb = tb.push_left(toolbar_button(
                    "Back to Feed",
                    &p,
                    ViewEvent::Core(RssMessage::OpenFeed {
                        tab_id,
                        url: feed_url.clone(),
                    }),
                ));
                if let Some(link) = sess.entries.first().and_then(|e| e.link.clone()) {
                    tb = tb.push_left(toolbar_button(
                        "Open in Browser",
                        &p,
                        ViewEvent::Core(RssMessage::OpenExternalUrl { tab_id, url: link }),
                    ));
                }
                if let Some(archive_ctrl) = scry_iced::view_archive_toolbar_controls(
                    sess.archive_state,
                    is_priv,
                    sess.has_missing_archive_media(),
                    p,
                    ViewEvent::Core(RssMessage::ToggleArchiveFeed(tab_id)),
                    ViewEvent::Core(RssMessage::ArchiveFeedFullMedia(tab_id)),
                ) {
                    tb = tb.push_right(archive_ctrl);
                }
            }
        }

        let toolbar = tb
            .search_for_tab(tab_id, "Filter", &sess.filter_query, move |q| {
                ViewEvent::Core(RssMessage::SetFilterQuery { tab_id, query: q })
            })
            .view();

        let mut list_col: iced::widget::Column<Element<'a, ViewEvent<RssMessage, RssIcedViewMsg>>> =
            column![].spacing(10).padding(16).width(Length::Fill);

        if let Some(ref err) = sess.error_message {
            list_col = list_col.push(text(err.clone()).size(12).color(p.danger).boxed());
        }

        let media_cache = snap.media;
        let stream_avail_w = (ctx.window_size.width - ctx.sidebar_width - 48.0).max(320.0);
        let vp_h = (ctx.window_size.height - 80.0).max(240.0);
        let font_scale = scry_core::post_font_scale(ctx.post_font_size);
        let width_mode = core.settings.card_width_mode;
        let max_card_w = core.settings.max_card_width as f32;
        let card_outer_w = rss_card_outer_width(width_mode, max_card_w, stream_avail_w);

        // Subscriptions strip on Subscriptions route
        if matches!(route, RssRoute::Subscriptions) {
            if sess.subscriptions.is_empty() && !sess.loading {
                list_col = list_col.push(
                    text("No subscriptions yet. Open a feed URL or import an OPML file.")
                        .size(13)
                        .color(p.text_muted)
                        .boxed(),
                );
            } else if !sess.subscriptions.is_empty() {
                let mut sub_row = row![].spacing(6).align_y(Alignment::Center);
                for sub in &sess.subscriptions {
                    let label = if sub.title.trim().is_empty() {
                        sub.feed_url.clone()
                    } else {
                        sub.title.clone()
                    };
                    sub_row = sub_row.push(card_action_btn(
                        label,
                        scaled_pt(11.0, font_scale),
                        &p,
                        ViewEvent::Core(RssMessage::OpenFeed {
                            tab_id,
                            url: sub.feed_url.clone(),
                        }),
                    ));
                    if !is_priv {
                        sub_row = sub_row.push(card_action_btn(
                            "×",
                            scaled_pt(11.0, font_scale),
                            &p,
                            ViewEvent::Core(RssMessage::UnsubscribeFeed {
                                tab_id,
                                feed_url: sub.feed_url.clone(),
                            }),
                        ));
                    }
                }
                list_col = list_col.push(sub_row.wrap().boxed());
            }
        }

        if matches!(route, RssRoute::Article { .. }) {
            if let Some(entry) = sess.entries.first() {
                list_col = list_col.push(render_rss_entry_card(
                    tab_id,
                    0,
                    entry,
                    sess,
                    media_cache,
                    stream_avail_w,
                    CardWidthMode::Expand,
                    false,
                    true,
                    false,
                    &ctx,
                    &p,
                ));
            } else if !sess.loading {
                list_col = list_col.push(
                    text("Article not loaded yet. Click Refresh to fetch.")
                        .size(13)
                        .color(p.text_muted)
                        .boxed(),
                );
            }
        } else {
            let visible_indices = sess.visible_entry_indices();
            if visible_indices.is_empty() && !sess.loading {
                list_col = list_col.push(
                    text("No RSS entries to display.")
                        .size(13)
                        .color(p.text_muted)
                        .boxed(),
                );
            } else if !visible_indices.is_empty() {
                let total_items = visible_indices.len();
                let focused_vis_idx = Some(sess.stream.focused_idx.min(total_items - 1));
                let state_hash =
                    Self::compute_state_hash(route, sess, ctx.timestamp_display_mode);
                let geometry_key = compute_stream_geometry_key(
                    stream_avail_w,
                    vp_h,
                    font_scale,
                    width_mode,
                    max_card_w,
                    state_hash,
                    false,
                );
                let measured_cache = self.layout_cache_for_tab(tab_id, is_priv);
                let mut vcol = KeyedVirtualColumn::new(Arc::clone(&measured_cache), geometry_key)
                    .spacing(10.0)
                    .padding(0.0)
                    .cache_item_layouts(false);

                mount_virtual_stream_slice(
                    &mut vcol,
                    VirtualSliceMountSpec {
                        stream: &sess.stream,
                        cache: &measured_cache,
                        geometry_key,
                        len: total_items,
                        focused_vis_idx,
                        spacing: 10.0,
                        unvirtualized: total_items <= 20,
                        skip_premeasure_below_threshold: false,
                        viewport_height_override: Some(vp_h),
                    },
                    |vis_idx| {
                        visible_indices
                            .get(vis_idx)
                            .and_then(|&ei| sess.entries.get(ei))
                            .map_or(vis_idx as u64, |e| e.key)
                    },
                    |vis_idx, _exact| {
                        if let Some(&ei) = visible_indices.get(vis_idx)
                            && let Some(entry) = sess.entries.get(ei)
                        {
                            return (
                                card_outer_w,
                                estimate_entry_height_px(entry, card_outer_w, font_scale),
                            );
                        }
                        (card_outer_w, 96.0)
                    },
                    |vis_idx, _| {
                        if let Some(&ei) = visible_indices.get(vis_idx)
                            && let Some(entry) = sess.entries.get(ei)
                        {
                            return render_rss_entry_card(
                                tab_id,
                                vis_idx,
                                entry,
                                sess,
                                media_cache,
                                card_outer_w,
                                width_mode,
                                focused_vis_idx == Some(vis_idx),
                                false,
                                false,
                                &ctx,
                                &p,
                            );
                        }
                        Space::new()
                            .width(Length::Fill)
                            .height(Length::Fixed(1.0))
                            .boxed()
                    },
                );
                list_col = list_col.push(vcol.into_element());
            }
        }

        let scroll_filter = StreamScrollFilter::from_stream(&sess.stream);
        let body = scry_iced::scroll_ops::autoscroll_scrollable(
            scrollable(list_col)
                .id(rss_scroller_id(tab_id))
                .smooth_scroll(self.scroll_prefs.smooth_wheel)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |vp| {
                    should_emit_stream_scroll(scroll_filter, vp).then_some(ViewEvent::Core(
                        RssMessage::SyncViewport {
                            tab_id,
                            scroll_y: vp.viewport.absolute_offset().y,
                            viewport_width: vp.viewport.bounds.width,
                            viewport_height: vp.viewport.bounds.height,
                            content_height: vp.viewport.content.height,
                        },
                    ))
                }),
        );

        PageLayout::view(toolbar, body, &p)
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.scroll_prefs = settings.scroll_prefs();
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        self.layout_caches.stash(tab_id, is_private);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.layout_caches.remove(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.layout_caches.reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_live_or_closed_ids: &HashSet<TabId>) {
        self.layout_caches.prune_closed(retained_live_or_closed_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.layout_caches.purge_all_private();
    }

    fn on_core_outcome(
        &mut self,
        _core: &RssCore,
        _ctx: CoreUpdateContext,
        _state: PluginStateRef<'_, RssRoute, RssTabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<RssMessage, Self::ViewMessage>> {
        if scroll_intents.is_empty() {
            return Task::none();
        }
        scry_iced::scroll_ops::execute_scroll_intents_with_scroll_prefs(
            scroll_intents,
            self.scroll_prefs,
            |tid, _| rss_scroller_id(tid),
            |tid, item_key, _, _| rss_card_id(tid, item_key),
        )
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(Arc::new(|payload, private_bytes, _fallback_palette| {
            let job = payload
                .downcast_ref::<RssScreenshotJob>()
                .ok_or_else(|| "Invalid RssScreenshotJob payload".to_string())?;
            render_rss_screenshot_job(job, private_bytes)
        }))
    }
}

/// Renders a toolkit-free [`RssScreenshotJob`] to a chrome-free PNG offscreen via `vello-cpu`.
pub fn render_rss_screenshot_job(
    job: &RssScreenshotJob,
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    if job.captured_entries.is_empty() {
        return Err("No RSS entries to capture".to_string());
    }
    let palette = job.effective_theme.to_palette();
    let media_cache =
        MediaCache::with_shared_private_bytes(private_bytes.clone()).without_progressive_async();
    let scale = job.font_scale.clamp(0.5, 3.0);
    let vp_w = job.render_width.max(240.0);
    let vp_h = job.render_height.max(240.0);
    let width_mode = if job.full_article {
        CardWidthMode::Expand
    } else {
        job.settings.card_width_mode
    };
    let max_card_w = job.settings.max_card_width as f32;
    let stream_avail_w = (vp_w - 24.0).max(240.0);
    let card_outer_w = rss_card_outer_width(width_mode, max_card_w, stream_avail_w);

    let ctx = PluginViewContext {
        is_private: job.is_private,
        search: None,
        hint_mode: None,
        palette,
        window_size: iced::Size::new(vp_w, vp_h),
        sidebar_width: 0.0,
        scale_factor: 1.0,
        post_font_size: scry_core::normalize_post_font_size(
            (f32::from(scry_core::DEFAULT_POST_FONT_SIZE_PT) * scale).round() as u16,
        ),
        image_scaling_mode: scry_core::ImageScalingMode::default(),
        timestamp_display_mode: TimestampDisplayMode::SystemTime,
        scroll: scry_core::ScrollPrefs::default(),
        smooth_wheel_scrolling: false,
        smooth_keyboard_scrolling: false,
        modifiers: iced::keyboard::Modifiers::empty(),
    };

    let mut cards: Vec<Element<'_, ()>> = Vec::with_capacity(job.captured_entries.len());
    for (idx, entry) in job.captured_entries.iter().enumerate() {
        cards.push(
            render_rss_entry_card(
                job.tab_id,
                idx,
                entry,
                &job.tab_state,
                &media_cache,
                card_outer_w,
                width_mode,
                false,
                job.full_article,
                true,
                &ctx,
                &palette,
            )
            .map(|_| ())
            .boxed(),
        );
    }

    let root = wrap_screenshot_card_column(cards, width_mode, card_outer_w, vp_w, &palette);
    render_element_to_rendered_screenshot(root, vp_w, job.crop_to_content_width, &palette)
}
