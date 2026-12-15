//! `iced` `0.15-dev` [`PluginView<HnCore>`] implementation (`HnIcedView`).

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use iced::widget::{Id, Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length, Task, Widget};
use scry_core::{
    CardPadding, CardWidthMode, ListingViewMode, NESTED_CARD_RAIL_INDENT_PX, TabId,
    TimestampDisplayMode,
};
use scry_iced::{
    AppPalette, CoreUpdateContext, CustomColorsExt, IntoRegisteredPlugin, KeyedVirtualColumn,
    MeasuredLayoutCache, OffscreenScreenshotRenderer, PageLayout, PluginSnapshot, PluginStateRef,
    PluginView, PluginViewContext, RegisteredPluginBundle, RenderedScreenshot, RwLockTabViewCache,
    StreamScrollFilter, Toolbar, UniversalCard, ViewEvent, VirtualSliceMountSpec,
    card_padding_to_iced, compute_stream_geometry_key, mount_virtual_stream_slice,
    render_element_to_rendered_screenshot, render_rich_text_spans, should_emit_stream_scroll,
    toolbar_button, toolbar_toggle_button, wrap_screenshot_card_column,
};
use scry_runtime::ScrollIntent;

use crate::core::card_spec::{HnCardSpec, HnCardTone};
use crate::core::{HnCore, HnMessage, HnScreenshotJob, HnTabSession};
use crate::model::html::HnLinkTarget;
use crate::model::route::{HnFeedKind, HnRoute, HnSearchSort, HnThreadSort};
use crate::model::settings::HnThreadViewMode;

#[derive(Debug, Clone)]
pub enum HnIcedViewMsg {
    Noop,
}

#[derive(Default)]
pub struct HnIcedView {
    scroll_prefs: scry_core::ScrollPrefs,
    layout_caches: RwLockTabViewCache<Arc<RwLock<MeasuredLayoutCache>>>,
}

impl HnIcedView {
    pub fn new() -> Self {
        Self::default()
    }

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
        core: &HnCore,
        route: &HnRoute,
        sess: &HnTabSession,
        ts_mode: TimestampDisplayMode,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        route.hash(&mut h);
        sess.thread_sort.hash(&mut h);
        (sess.effective_thread_view_mode(&core.settings) == HnThreadViewMode::Flat).hash(&mut h);
        (sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog)
            .hash(&mut h);
        core.settings.hide_dead_comments.hash(&mut h);
        core.settings.max_comment_indent_depth.hash(&mut h);
        sess.filter_query.hash(&mut h);
        sess.collapsed_comments.len().hash(&mut h);
        sess.flat_expanded_replies_hash().hash(&mut h);
        sess.revealed_stubs.len().hash(&mut h);
        sess.selected_only_filter.hash(&mut h);
        sess.stream.selection.len().hash(&mut h);
        ts_mode.hash(&mut h);
        if let Some(ref tree) = sess.thread {
            tree.story.id.hash(&mut h);
            tree.roots.len().hash(&mut h);
        }
        if let Some(ref page) = sess.listing {
            page.stories.len().hash(&mut h);
        }
        h.finish()
    }
}

const ROOT_CARD_PADDING: CardPadding = CardPadding {
    top: 10.0,
    right: 12.0,
    bottom: 10.0,
    left: 12.0,
};

pub fn hn_scroller_id(tab_id: TabId) -> Id {
    Id::from(format!("hn_stream_scroller_{tab_id}"))
}

pub fn hn_card_id(tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!("hn_card_{tab_id}_{item_key}"))
}

fn scaled_pt(base: f32, font_scale: f32) -> f32 {
    (base * font_scale).clamp(8.0, 48.0)
}

fn tone_color(tone: HnCardTone, p: &AppPalette) -> iced::Color {
    match tone {
        HnCardTone::Primary => p.text_primary,
        HnCardTone::Secondary => p.text_secondary,
        HnCardTone::Muted => p.text_muted,
        HnCardTone::Accent => p.accent,
        HnCardTone::Success => p.accent_green,
        HnCardTone::Warning => p.accent_orange,
    }
}

fn hn_card_outer_width(spec: &HnCardSpec, stream_avail_w: f32, font_scale: f32) -> f32 {
    spec.outer_width_px(stream_avail_w, font_scale)
}

#[allow(clippy::too_many_arguments)]
fn render_hn_card<'a>(
    spec: &HnCardSpec,
    tab_id: TabId,
    card_idx: usize,
    is_focused: bool,
    is_selected: bool,
    stream_avail_w: f32,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&scry_core::HintModeState>,
) -> Element<'a, ViewEvent<HnMessage, HnIcedViewMsg>> {
    let indent_px = (f32::from(spec.nesting_depth) * NESTED_CARD_RAIL_INDENT_PX).min(160.0);
    let outer_w = hn_card_outer_width(spec, stream_avail_w, font_scale);
    let card_width = match spec.width_mode {
        CardWidthMode::Expand => Length::Fill,
        CardWidthMode::Fixed | CardWidthMode::Tight => Length::Fixed(outer_w),
    };

    let mut card = UniversalCard::new(card_idx, p)
        .id(hn_card_id(tab_id, spec.stream_key))
        .width(card_width)
        .padding(card_padding_to_iced(ROOT_CARD_PADDING))
        .font_scale(font_scale)
        .focused(is_focused)
        .for_screenshot(for_screenshot);
    if is_selected {
        card = card.semantic_border(Some((p.accent, 2.0)));
    }

    for chip in &spec.header_chips {
        let color = tone_color(chip.tone, p);
        let mut lbl = text(chip.text.clone())
            .size(scaled_pt(12.0, font_scale))
            .color(color);
        if chip.bold {
            lbl = lbl.font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            });
        }
        if let Some(ref target) = chip.link
            && !for_screenshot
        {
            let target_owned = target.clone();
            let btn = button(lbl)
                .padding([1, 4])
                .style(move |_theme, _status| button::Style {
                    background: None,
                    text_color: color,
                    border: iced::Border::default(),
                    ..Default::default()
                })
                .on_press(ViewEvent::Core(HnMessage::OpenLink {
                    tab_id,
                    target: target_owned,
                    background: false,
                    force_external: false,
                }));
            card = card.push_header_item(btn.boxed());
        } else {
            card = card.push_header_item(lbl.boxed());
        }
    }

    if let Some(cid) = spec.comment_id
        && !for_screenshot
    {
        let toggle_lbl = if spec.is_collapsed { "[+]" } else { "[-]" };
        let muted = p.text_muted;
        let btn = button(
            text(toggle_lbl)
                .size(scaled_pt(11.0, font_scale))
                .color(muted),
        )
        .padding([1, 4])
        .style(move |_theme, _status| button::Style {
            background: None,
            text_color: muted,
            border: iced::Border::default(),
            ..Default::default()
        })
        .on_press(ViewEvent::Core(HnMessage::ToggleCommentCollapse {
            tab_id,
            comment_id: cid,
        }));
        card = card.push_header_item(btn.boxed());
    }

    if spec.is_filtered_stub {
        let key_owned = spec.key.clone();
        let muted = p.text_muted;
        let reveal_btn = button(
            text("Click to reveal filtered item")
                .size(scaled_pt(12.0, font_scale))
                .color(muted),
        )
        .padding([2, 6])
        .style(move |_theme, _status| button::Style {
            background: None,
            text_color: muted,
            border: iced::Border::default(),
            ..Default::default()
        })
        .on_press(ViewEvent::Core(HnMessage::RevealStub {
            tab_id,
            card_key: key_owned,
        }));
        card = card.body(reveal_btn.boxed());
    } else if !spec.body_spans.is_empty() {
        let mut link_idx = 0usize;
        let item_key = spec.stream_key;
        let hinted_spans = scry_core::inject_hint_badges_in_spans(
            spec.body_spans.clone(),
            (!for_screenshot).then_some(hint_mode).flatten(),
            |_| {
                let id = format!("hn:span:{item_key}:{link_idx}");
                link_idx += 1;
                Some(id)
            },
        );
        let body_el = render_rich_text_spans(
            &hinted_spans,
            scaled_pt(13.0, font_scale),
            p.text_primary,
            p,
            true,
            for_screenshot,
            move |target: HnLinkTarget| {
                ViewEvent::Core(HnMessage::OpenLink {
                    tab_id,
                    target,
                    background: false,
                    force_external: false,
                })
            },
        );
        card = card.body(body_el);
    }

    if !spec.footer_pills.is_empty() && !spec.is_collapsed {
        let mut footer_row = row![].spacing(10).align_y(Alignment::Center);
        for pill in &spec.footer_pills {
            let color = tone_color(pill.tone, p);
            let lbl = text(pill.label.clone())
                .size(scaled_pt(11.5, font_scale))
                .color(color);
            if let Some(ref target) = pill.link
                && !for_screenshot
            {
                let target_owned = target.clone();
                let btn = button(lbl)
                    .padding([1, 4])
                    .style(move |_theme, _status| button::Style {
                        background: None,
                        text_color: color,
                        border: iced::Border::default(),
                        ..Default::default()
                    })
                    .on_press(ViewEvent::Core(HnMessage::OpenLink {
                        tab_id,
                        target: target_owned,
                        background: false,
                        force_external: false,
                    }));
                footer_row = footer_row.push(btn.boxed());
            } else {
                footer_row = footer_row.push(lbl.boxed());
            }
        }
        card = card.footer(footer_row.boxed());
    }

    let mut card_el = card.into_element();
    if !for_screenshot
        && spec.is_story_card
        && !spec.is_op
        && !spec.is_filtered_stub
        && let Some(sid) = spec.story_id
    {
        card_el = iced::widget::mouse_area(card_el)
            .on_press(ViewEvent::Core(HnMessage::OpenLink {
                tab_id,
                target: HnLinkTarget::Item(sid),
                background: false,
                force_external: false,
            }))
            .on_middle_press(ViewEvent::Core(HnMessage::OpenLink {
                tab_id,
                target: HnLinkTarget::Item(sid),
                background: true,
                force_external: false,
            }))
            .boxed();
    }
    if indent_px > 0.0 {
        let row_width = match spec.width_mode {
            CardWidthMode::Expand => Length::Fill,
            CardWidthMode::Fixed | CardWidthMode::Tight => {
                Length::Fixed((outer_w + indent_px).min(stream_avail_w))
            }
        };
        row![Space::new().width(Length::Fixed(indent_px)), card_el]
            .width(row_width)
            .boxed()
    } else {
        card_el
    }
}

fn build_toolbar<'a>(
    core: &HnCore,
    tab_id: TabId,
    route: &HnRoute,
    sess: &HnTabSession,
    p: &AppPalette,
) -> Element<'a, ViewEvent<HnMessage, HnIcedViewMsg>> {
    let mut tb = Toolbar::new(p).title(route.display_title());

    match route {
        HnRoute::Feed { kind } => {
            for fk in HnFeedKind::ALL {
                tb = tb.push_left(toolbar_toggle_button(
                    fk.label(),
                    *kind == fk,
                    p,
                    ViewEvent::Core(HnMessage::SwitchFeed { tab_id, kind: fk }),
                ));
            }
        }
        HnRoute::Item { .. } => {
            for sort in HnThreadSort::ALL {
                tb = tb.push_left(toolbar_toggle_button(
                    sort.label(),
                    sess.thread_sort == sort,
                    p,
                    ViewEvent::Core(HnMessage::SelectThreadSort { tab_id, sort }),
                ));
            }
            let mode = sess.effective_thread_view_mode(&core.settings);
            tb = tb.push_left(toolbar_toggle_button(
                mode.short_label(),
                mode == HnThreadViewMode::Threaded,
                p,
                ViewEvent::Core(HnMessage::ToggleThreadViewMode(tab_id)),
            ));
            tb = tb.push_left(toolbar_toggle_button(
                if sess.is_archived { "Archived" } else { "Archive" },
                sess.is_archived,
                p,
                ViewEvent::Core(HnMessage::ToggleArchiveThread(tab_id)),
            ));
        }
        HnRoute::Search { sort, .. } => {
            for ss in HnSearchSort::ALL {
                tb = tb.push_left(toolbar_toggle_button(
                    ss.label(),
                    *sort == ss,
                    p,
                    ViewEvent::Core(HnMessage::SelectSearchSort { tab_id, sort: ss }),
                ));
            }
        }
        HnRoute::User { .. } => {}
    }

    if route.is_listing() {
        let mode = sess.effective_listing_view_mode(&core.settings);
        tb = tb.push_left(toolbar_toggle_button(
            if mode == ListingViewMode::Catalog {
                "Catalog"
            } else {
                "Stream"
            },
            mode == ListingViewMode::Catalog,
            p,
            ViewEvent::Core(HnMessage::ToggleListingViewMode(tab_id)),
        ));
    }

    if !sess.stream.selection.is_empty() {
        tb = tb.push_right(toolbar_button(
            format!("Screenshot ({})", sess.stream.selection.len()),
            p,
            ViewEvent::Core(HnMessage::ScreenshotSelected(tab_id)),
        ));
        tb = tb.push_right(toolbar_button(
            "Clear",
            p,
            ViewEvent::Core(HnMessage::ClearSelection(tab_id)),
        ));
    }
    tb = tb.push_right(toolbar_button(
        if sess.is_loading { "Loading..." } else { "Refresh" },
        p,
        ViewEvent::Core(HnMessage::RefreshTab(tab_id)),
    ));

    tb.view()
}

impl PluginView<HnCore> for HnIcedView {
    type ViewMessage = HnIcedViewMsg;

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
        _core: &HnCore,
        _ctx: CoreUpdateContext,
        _state: PluginStateRef<'_, HnRoute, HnTabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<HnMessage, Self::ViewMessage>> {
        if scroll_intents.is_empty() {
            return Task::none();
        }
        scry_iced::scroll_ops::execute_scroll_intents_with_scroll_prefs(
            scroll_intents,
            self.scroll_prefs,
            |tid, _| hn_scroller_id(tid),
            |tid, item_key, _, _| hn_card_id(tid, item_key),
        )
    }

    fn view<'a>(
        &'a self,
        core: &'a HnCore,
        tab_id: TabId,
        route: &HnRoute,
        snap: PluginSnapshot<'a, HnRoute, HnTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<HnMessage, Self::ViewMessage>> {
        let p = ctx.palette;
        let font_scale = scry_core::post_font_scale(ctx.post_font_size);
        let media_cache = snap.media;
        let Some(sess) = snap.tab(tab_id) else {
            return PageLayout::view(
                Space::new().height(0).boxed(),
                container(text("Loading Hacker News...").size(13).color(p.text_muted))
                    .padding(16)
                    .boxed(),
                &p,
            );
        };

        let toolbar = build_toolbar(core, tab_id, route, sess, &p);
        let vp_w = (ctx.window_size.width - ctx.sidebar_width).max(320.0);
        let vp_h = (ctx.window_size.height - 64.0).max(240.0);
        let stream_avail_w = (vp_w - 32.0).max(240.0);
        let measured_cache = self.layout_cache_for_tab(tab_id, snap.is_tab_private(tab_id));
        let state_hash = Self::compute_state_hash(core, route, sess, ctx.timestamp_display_mode);
        let layout_settings = core
            .settings
            .effective_card_layout(core.global_card_layout);
        let geometry_key = compute_stream_geometry_key(
            vp_w,
            vp_h,
            font_scale,
            layout_settings.card_width_mode,
            layout_settings.max_card_width as f32,
            state_hash,
            false,
        );

        // CatalogGrid mode for listings
        if route.is_listing()
            && sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog
        {
            let empty_matches = HashSet::new();
            let projected = sess.project_catalog_tiles(
                &core.settings,
                ctx.timestamp_display_mode,
                &empty_matches,
            );
            let mut routes = Vec::with_capacity(projected.len());
            let mut tiles = Vec::with_capacity(projected.len());
            for (r, t) in projected {
                routes.push(r);
                tiles.push(t);
            }
            let has_more = sess.has_more_listing();
            let total_grid_items = tiles.len() + usize::from(has_more);
            let metrics = scry_core::compute_catalog_card_metrics(font_scale);
            let layout_mode = layout_settings.gallery_layout_mode;
            let load_more_h = metrics.thumb_box.min(120.0);
            let load_more_tile = has_more.then(|| scry_iced::catalog::CatalogLoadMoreTile {
                label: if sess.is_loading_more {
                    "Loading more...".to_string()
                } else {
                    "Load More".to_string()
                },
                is_focused: sess.load_more_focused,
                loading: sess.is_loading_more,
                on_press: Some(ViewEvent::Core(HnMessage::LoadMoreListing(tab_id))),
            });

            let grid_layout = scry_core::UniformGridLayout::from_item_heights(
                total_grid_items,
                (vp_w - 2.0 * scry_core::GRID_VIEWPORT_PADDING).max(metrics.outer_width),
                metrics.outer_width,
                scry_core::GRID_CARD_GAP,
                scry_core::GRID_CARD_GAP,
                |idx| {
                    if let Some(tile) = tiles.get(idx) {
                        scry_core::compute_catalog_tile_height(tile, metrics, layout_mode)
                    } else {
                        load_more_h
                    }
                },
            );
            let cols = grid_layout.cols.max(1);
            let routes_rc = Arc::new(routes);
            let routes_mid = Arc::clone(&routes_rc);
            let cmd_held = ctx.modifiers.command();

            let grid_el = scry_iced::catalog::view_catalog_grid(
                scry_iced::catalog::CatalogGridViewSpec {
                    layout: &grid_layout,
                    metrics,
                    layout_mode,
                    stream: &sess.stream,
                    cache: &measured_cache,
                    geometry_key: geometry_key ^ 0xCA7A_1060 ^ ((layout_mode as u64) << 4),
                    scroller_id: hn_scroller_id(tab_id),
                    viewport_height: vp_h,
                    focused_item_idx: if sess.load_more_focused && has_more {
                        Some(tiles.len())
                    } else {
                        (sess.stream.focused_idx < tiles.len()).then_some(sess.stream.focused_idx)
                    },
                    smooth_wheel_scrolling: self.scroll_prefs.smooth_wheel,
                    header: None,
                    footer: None,
                    load_more: load_more_tile,
                    hint_mode: ctx.hint_mode,
                },
                &tiles,
                media_cache,
                &p,
                move |_, item_key| hn_card_id(tab_id, item_key),
                move |idx, _| {
                    let id = match routes_rc.get(idx) {
                        Some(HnRoute::Item { id }) => *id,
                        _ => 0,
                    };
                    ViewEvent::Core(HnMessage::OpenLink {
                        tab_id,
                        target: HnLinkTarget::Item(id),
                        background: cmd_held,
                        force_external: false,
                    })
                },
                move |idx, _| {
                    let id = match routes_mid.get(idx) {
                        Some(HnRoute::Item { id }) => *id,
                        _ => return None,
                    };
                    Some(ViewEvent::Core(HnMessage::OpenLink {
                        tab_id,
                        target: HnLinkTarget::Item(id),
                        background: true,
                        force_external: false,
                    }))
                },
                move |vp| {
                    ViewEvent::Core(HnMessage::CatalogScrolled {
                        tab_id,
                        scroll_y: vp.absolute_offset().y,
                        cols,
                        viewport_width: vp.bounds.width,
                        viewport_height: vp.bounds.height,
                    })
                },
            );
            return PageLayout::view(toolbar, grid_el, &p);
        }

        // Virtualized Stream view
        let mut list_col: iced::widget::Column<Element<'a, ViewEvent<HnMessage, Self::ViewMessage>>> =
            column![].spacing(8).padding([8, 16]).width(Length::Fill);
        if let Some(ref err) = sess.error {
            list_col = list_col.push(
                text(format!("Error: {err}"))
                    .size(scaled_pt(12.5, font_scale))
                    .color(p.danger)
                    .boxed(),
            );
        }

        let cards = sess.project_cards(
            &core.settings,
            core.global_card_layout,
            ctx.timestamp_display_mode,
        );
        if cards.is_empty() && !sess.is_loading {
            list_col = list_col.push(
                text("No Hacker News items loaded yet. Click Refresh to fetch.")
                    .size(scaled_pt(13.0, font_scale))
                    .color(p.text_muted)
                    .boxed(),
            );
        } else if !cards.is_empty() {
            let total_items = cards.len();
            let focused_vis_idx = Some(sess.stream.focused_idx.min(total_items - 1));
            let card_specs: Vec<HnCardSpec> = cards.into_iter().map(|(_, s)| s).collect();

            let mut vcol = KeyedVirtualColumn::new(Arc::clone(&measured_cache), geometry_key)
                .spacing(8.0)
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
                    spacing: 8.0,
                    unvirtualized: total_items <= 20,
                    skip_premeasure_below_threshold: false,
                    viewport_height_override: Some(vp_h),
                },
                |idx| card_specs[idx].stream_key,
                |idx, _exact| {
                    let w = card_specs.get(idx).map_or(stream_avail_w, |s| {
                        let indent_px =
                            (f32::from(s.nesting_depth) * NESTED_CARD_RAIL_INDENT_PX).min(160.0);
                        (hn_card_outer_width(s, stream_avail_w, font_scale) + indent_px)
                            .min(stream_avail_w)
                    });
                    (w, 110.0)
                },
                |idx, _| {
                    let spec = &card_specs[idx];
                    let is_focused = sess.stream.focused_idx == idx;
                    let is_selected = sess.stream.selection.contains(spec.stream_key);
                    render_hn_card(
                        spec,
                        tab_id,
                        idx,
                        is_focused,
                        is_selected,
                        stream_avail_w,
                        font_scale,
                        false,
                        &p,
                        ctx.hint_mode,
                    )
                },
            );
            list_col = list_col.push(vcol.into_element());

            if route.is_listing() && sess.has_more_listing() {
                list_col = list_col.push(
                    toolbar_button(
                        if sess.is_loading_more {
                            "Loading more..."
                        } else {
                            "Load More"
                        },
                        &p,
                        ViewEvent::Core(HnMessage::LoadMoreListing(tab_id)),
                    ),
                );
            }
        }

        let scroll_filter = StreamScrollFilter::from_stream(&sess.stream);
        let body = scry_iced::scroll_ops::autoscroll_scrollable(
            scrollable(list_col)
                .id(hn_scroller_id(tab_id))
                .smooth_scroll(self.scroll_prefs.smooth_wheel)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |vp| {
                    should_emit_stream_scroll(scroll_filter, vp).then_some(ViewEvent::Core(
                        HnMessage::StreamScrolled {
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

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(Arc::new(|payload, _private_bytes, _fallback_palette| {
            let job = payload
                .downcast_ref::<HnScreenshotJob>()
                .ok_or_else(|| "Invalid HnScreenshotJob payload".to_string())?;
            render_hn_screenshot_job(job)
        }))
    }
}

/// Renders an [`HnScreenshotJob`] to a chrome-free offscreen PNG via `vello-cpu`.
pub fn render_hn_screenshot_job(job: &HnScreenshotJob) -> Result<RenderedScreenshot, String> {
    let p = job.effective_theme.to_palette();
    let stream_avail_w = (job.render_width - 32.0).max(240.0);
    let mut cards: Vec<Element<'_, ViewEvent<HnMessage, HnIcedViewMsg>>> =
        Vec::with_capacity(job.captured_cards.len());
    for (idx, spec) in job.captured_cards.iter().enumerate() {
        cards.push(render_hn_card(
            spec,
            job.tab_id,
            idx,
            false,
            false,
            stream_avail_w,
            job.font_scale,
            true,
            &p,
            None,
        ));
    }
    let layout = job
        .settings
        .effective_card_layout(job.global_card_layout);
    let wrapped = wrap_screenshot_card_column(
        cards,
        layout.card_width_mode,
        layout.max_card_width as f32,
        job.render_width,
        &p,
    );
    render_element_to_rendered_screenshot(wrapped, job.render_width, job.crop_to_content_width, &p)
}

impl IntoRegisteredPlugin for HnCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, HnIcedView::new())
    }
}
