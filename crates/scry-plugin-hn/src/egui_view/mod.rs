//! `egui` `0.38` [`PluginView<HnCore>`] implementation (`HnEguiView`).

use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use egui::{CornerRadius, Frame, Margin, RichText, Stroke};
use scry_core::{
    CardWidthMode, ListingViewMode, NESTED_CARD_RAIL_INDENT_PX, TabId, TabViewCache,
    TimestampDisplayMode, VIRTUAL_STREAM_SENTINEL_START, child_nested_avail_width,
    compute_nested_card_outer_width,
};
use scry_egui::{
    AppPalette, CardSlotRects, CustomColorsExt, EguiViewContext, EguiVirtualStreamState,
    IntoRegisteredPlugin, OffscreenRenderOptions, OffscreenScreenshotRenderer, PluginSnapshot,
    PluginView, RegisteredPluginBundle, RenderedScreenshot, UniversalCard,
    compute_egui_stream_geometry_key, render_egui_offscreen_with_options,
};
use scry_runtime::{ScrollIntent, SharedPrivateBytes};

use crate::core::card_spec::{HnCardSpec, HnCardTone};
use crate::core::{HnCore, HnMessage, HnScreenshotJob, HnTabSession};
use crate::model::html::HnLinkTarget;
use crate::model::route::{HnFeedKind, HnRoute, HnSearchSort, HnThreadSort};
use crate::model::settings::HnThreadViewMode;

const LOAD_MORE_ITEM_KEY: u64 = VIRTUAL_STREAM_SENTINEL_START - 1;

#[derive(Default)]
struct HnEguiTabCache {
    stream: EguiVirtualStreamState<String>,
    catalog_scroll: scry_egui::EguiScrollSurface,
    last_viewport: Option<(f32, f32)>,
}

#[derive(Default)]
pub struct HnEguiView {
    tabs: TabViewCache<HnEguiTabCache>,
}

impl HnEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_tab_mut(&mut self, tab_id: TabId, is_private: bool) -> &mut HnEguiTabCache {
        self.tabs
            .get_or_insert_with(tab_id, is_private, HnEguiTabCache::default)
    }

    fn compute_state_hash(
        core: &HnCore,
        route: &HnRoute,
        sess: &HnTabSession,
        ts_mode: TimestampDisplayMode,
        has_load_more: bool,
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
        sess.revealed_stubs.len().hash(&mut h);
        sess.selected_only_filter.hash(&mut h);
        sess.stream.selection.len().hash(&mut h);
        ts_mode.hash(&mut h);
        has_load_more.hash(&mut h);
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

impl IntoRegisteredPlugin for HnCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, HnEguiView::new())
    }
}

fn scaled_pt(base: f32, font_scale: f32) -> f32 {
    (base * font_scale).clamp(8.0, 48.0)
}

fn tone_color(tone: HnCardTone, p: &AppPalette) -> egui::Color32 {
    match tone {
        HnCardTone::Primary => p.text_primary,
        HnCardTone::Secondary => p.text_secondary,
        HnCardTone::Muted => p.text_muted,
        HnCardTone::Accent => p.accent,
        HnCardTone::Success => p.accent_green,
        HnCardTone::Warning => p.accent_orange,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_hn_card(
    ui: &mut egui::Ui,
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
    emit: &mut dyn FnMut(HnMessage),
) {
    let indent_px = (f32::from(spec.nesting_depth) * NESTED_CARD_RAIL_INDENT_PX).min(160.0);
    let avail_w = child_nested_avail_width(stream_avail_w, indent_px);
    let outer_w = compute_nested_card_outer_width(
        spec.width_mode,
        spec.max_width_px as f32,
        avail_w,
        avail_w,
        0.0,
        0.0,
    );

    ui.horizontal(|ui| {
        if indent_px > 0.0 {
            ui.add_space(indent_px);
        }
        ui.set_width(outer_w);
        let mut card = UniversalCard::new(card_idx, p)
            .outer_width(Some(outer_w))
            .focused(is_focused)
            .for_screenshot(for_screenshot);
        if is_selected {
            card = card.semantic_border(Some((p.accent, 2.0)));
        }
        let resp = card
            .body(|ui| {
                // Header chips
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    for chip in &spec.header_chips {
                        let color = tone_color(chip.tone, p);
                        let mut rt = RichText::new(&chip.text)
                            .size(scaled_pt(12.0, font_scale))
                            .color(color);
                        if chip.bold {
                            rt = rt.strong();
                        }
                        if let Some(ref target) = chip.link
                            && !for_screenshot
                        {
                            if ui.add(egui::Label::new(rt).sense(egui::Sense::click())).clicked() {
                                emit(HnMessage::OpenLink {
                                    tab_id,
                                    target: target.clone(),
                                    background: ui
                                        .input(|i| i.modifiers.command || i.modifiers.alt),
                                    force_external: false,
                                });
                            }
                        } else {
                            ui.label(rt);
                        }
                    }
                    if let Some(cid) = spec.comment_id
                        && !for_screenshot
                    {
                        let lbl = if spec.is_collapsed { "[+]" } else { "[-]" };
                        if ui
                            .add(
                                egui::Label::new(
                                    RichText::new(lbl)
                                        .size(scaled_pt(11.0, font_scale))
                                        .color(p.text_muted),
                                )
                                .sense(egui::Sense::click()),
                            )
                            .clicked()
                        {
                            emit(HnMessage::ToggleCommentCollapse {
                                tab_id,
                                comment_id: cid,
                            });
                        }
                    }
                });

                // Body
                if spec.is_filtered_stub {
                    if ui
                        .add(
                            egui::Label::new(
                                RichText::new("Click to reveal filtered item")
                                    .size(scaled_pt(12.0, font_scale))
                                    .color(p.text_muted),
                            )
                            .sense(egui::Sense::click()),
                        )
                        .clicked()
                    {
                        emit(HnMessage::RevealStub {
                            tab_id,
                            card_key: spec.key.clone(),
                        });
                    }
                } else if !spec.body_spans.is_empty() {
                    ui.add_space(4.0);
                    let hint_prefix = format!("hn:span:{}", spec.stream_key);
                    let mut link_idx = 0usize;
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        for span in &spec.body_spans {
                            let color = match span.style {
                                scry_core::RichTextStyle::Plain => p.text_primary,
                                scry_core::RichTextStyle::Muted => p.text_muted,
                                scry_core::RichTextStyle::Accent => p.accent,
                                scry_core::RichTextStyle::AccentOrange => p.accent_orange,
                                scry_core::RichTextStyle::Quote => p.accent_green,
                                scry_core::RichTextStyle::PinkQuote
                                | scry_core::RichTextStyle::Danger => p.danger,
                                scry_core::RichTextStyle::Callout => p.accent,
                                scry_core::RichTextStyle::InlineCode
                                | scry_core::RichTextStyle::BlockCode => p.text_secondary,
                                scry_core::RichTextStyle::Spoiler { .. } => p.text_muted,
                            };
                            let mut rt = RichText::new(&span.text)
                                .size(scaled_pt(13.0, font_scale))
                                .color(color);
                            if span.bold {
                                rt = rt.strong();
                            }
                            if span.underline {
                                rt = rt.underline();
                            }
                            if matches!(
                                span.style,
                                scry_core::RichTextStyle::InlineCode
                                    | scry_core::RichTextStyle::BlockCode
                            ) {
                                rt = rt.monospace();
                            }
                            if let Some(ref target) = span.link {
                                if let Some(hm) = hint_mode {
                                    let hid = format!("{hint_prefix}:{link_idx}");
                                    if let Some(badge) = hm.badge_for(&hid) {
                                        Frame::new()
                                            .fill(p.accent)
                                            .corner_radius(CornerRadius::same(3))
                                            .inner_margin(Margin::symmetric(3, 1))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(badge.label.to_uppercase())
                                                        .size(10.0)
                                                        .strong()
                                                        .color(p.bg_base),
                                                );
                                            });
                                    }
                                }
                                link_idx += 1;
                                if ui.add(egui::Label::new(rt).sense(egui::Sense::click())).clicked()
                                {
                                    emit(HnMessage::OpenLink {
                                        tab_id,
                                        target: target.clone(),
                                        background: ui
                                            .input(|i| i.modifiers.command || i.modifiers.alt),
                                        force_external: false,
                                    });
                                }
                            } else {
                                ui.label(rt);
                            }
                        }
                    });
                }

                // Footer pills
                if !spec.footer_pills.is_empty() && !spec.is_collapsed {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        for pill in &spec.footer_pills {
                            let color = tone_color(pill.tone, p);
                            let rt = RichText::new(&pill.label)
                                .size(scaled_pt(11.5, font_scale))
                                .color(color);
                            if let Some(ref target) = pill.link {
                                if ui.add(egui::Label::new(rt).sense(egui::Sense::click())).clicked()
                                {
                                    emit(HnMessage::OpenLink {
                                        tab_id,
                                        target: target.clone(),
                                        background: ui
                                            .input(|i| i.modifiers.command || i.modifiers.alt),
                                        force_external: false,
                                    });
                                }
                            } else {
                                ui.label(rt);
                            }
                        }
                    });
                }
            })
            .show(ui);

        if !for_screenshot {
            if resp.middle_clicked
                && spec.is_story_card
                && !spec.is_op
                && !spec.is_filtered_stub
                && let Some(sid) = spec.story_id
            {
                emit(HnMessage::OpenLink {
                    tab_id,
                    target: HnLinkTarget::Item(sid),
                    background: true,
                    force_external: false,
                });
            } else if resp.clicked {
                if spec.is_story_card
                    && !spec.is_op
                    && !spec.is_filtered_stub
                    && let Some(sid) = spec.story_id
                {
                    emit(HnMessage::OpenLink {
                        tab_id,
                        target: HnLinkTarget::Item(sid),
                        background: ui.input(|i| i.modifiers.command || i.modifiers.alt),
                        force_external: false,
                    });
                } else {
                    emit(HnMessage::FocusCard {
                        tab_id,
                        index: card_idx,
                    });
                }
            }
        }
    });
}

fn show_toolbar(
    ui: &mut egui::Ui,
    core: &HnCore,
    tab_id: TabId,
    route: &HnRoute,
    sess: &HnTabSession,
    p: &AppPalette,
    emit: &mut dyn FnMut(HnMessage),
) {
    Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                match route {
                    HnRoute::Feed { kind } => {
                        for fk in HnFeedKind::ALL {
                            if ui.selectable_label(*kind == fk, fk.label()).clicked() {
                                emit(HnMessage::SwitchFeed { tab_id, kind: fk });
                            }
                        }
                    }
                    HnRoute::Item { .. } => {
                        for sort in HnThreadSort::ALL {
                            if ui
                                .selectable_label(sess.thread_sort == sort, sort.label())
                                .clicked()
                            {
                                emit(HnMessage::SelectThreadSort { tab_id, sort });
                            }
                        }
                        let mode = sess.effective_thread_view_mode(&core.settings);
                        if ui
                            .selectable_label(
                                mode == HnThreadViewMode::Threaded,
                                mode.short_label(),
                            )
                            .clicked()
                        {
                            emit(HnMessage::ToggleThreadViewMode(tab_id));
                        }
                        if ui
                            .selectable_label(
                                sess.is_archived,
                                if sess.is_archived { "Archived" } else { "Archive" },
                            )
                            .clicked()
                        {
                            emit(HnMessage::ToggleArchiveThread(tab_id));
                        }
                    }
                    HnRoute::Search { sort, .. } => {
                        for ss in HnSearchSort::ALL {
                            if ui.selectable_label(*sort == ss, ss.label()).clicked() {
                                emit(HnMessage::SelectSearchSort { tab_id, sort: ss });
                            }
                        }
                    }
                    HnRoute::User { handle } => {
                        ui.label(RichText::new(format!("u/{handle}")).strong());
                    }
                }

                if route.is_listing() {
                    let mode = sess.effective_listing_view_mode(&core.settings);
                    if ui
                        .selectable_label(
                            mode == ListingViewMode::Catalog,
                            if mode == ListingViewMode::Catalog {
                                "Catalog"
                            } else {
                                "Stream"
                            },
                        )
                        .clicked()
                    {
                        emit(HnMessage::ToggleListingViewMode(tab_id));
                    }
                }

                ui.separator();
                if !sess.stream.selection.is_empty() {
                    if ui
                        .button(format!("Screenshot ({})", sess.stream.selection.len()))
                        .clicked()
                    {
                        emit(HnMessage::ScreenshotSelected(tab_id));
                    }
                    if ui.button("Clear").clicked() {
                        emit(HnMessage::ClearSelection(tab_id));
                    }
                }
                if ui
                    .button(if sess.is_loading { "Loading..." } else { "Refresh" })
                    .clicked()
                {
                    emit(HnMessage::RefreshTab(tab_id));
                }
            });
        });
}

impl PluginView<HnCore> for HnEguiView {
    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        self.tabs.stash(tab_id, is_private);
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        self.tabs.remove(tab_id);
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        self.tabs.reset(tab_id);
    }

    fn on_prune_closed(&mut self, retained_live_or_closed_ids: &HashSet<TabId>) {
        self.tabs.prune_closed(retained_live_or_closed_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.tabs.purge_all_private();
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        let is_priv = self.tabs.is_private(intent.tab_id);
        let tab = self.ensure_tab_mut(intent.tab_id, is_priv);
        tab.stream.queue_scroll_intent(intent);
        tab.catalog_scroll.push_op(intent.op.clone());
    }

    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &HnCore,
        tab_id: TabId,
        route: &HnRoute,
        snap: PluginSnapshot<'_, HnRoute, HnTabSession, scry_runtime::MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(HnMessage),
    ) {
        let p = ctx.palette;
        let font_scale = scry_core::post_font_scale(ctx.post_font_size);
        let Some(sess) = snap.tab(tab_id) else {
            ui.label(RichText::new("Loading Hacker News...").color(p.text_muted));
            return;
        };

        show_toolbar(ui, core, tab_id, route, sess, &p, emit);

        let vp_rect = ui.available_rect_before_wrap();
        let vp_w = vp_rect.width().max(320.0);
        let vp_h = vp_rect.height().max(240.0);
        let stream_avail_w = (vp_w - 32.0).max(240.0);
        let layout_settings = core
            .settings
            .effective_card_layout(core.global_card_layout);
        let has_load_more = route.is_listing() && sess.has_more_listing();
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
            layout_settings.card_width_mode,
            layout_settings.max_card_width as f32,
            0,
            false,
        );
        let filter_key = compute_egui_stream_geometry_key(
            vp_w,
            vp_h,
            font_scale,
            layout_settings.card_width_mode,
            layout_settings.max_card_width as f32,
            state_hash,
            true,
        );

        let tab_cache = self.ensure_tab_mut(tab_id, snap.is_tab_private(tab_id));
        let (last_y, last_vp_h) = tab_cache
            .last_viewport
            .unwrap_or((sess.stream.scroll_y, sess.stream.viewport_height));

        // CatalogGrid mode for listings
        if route.is_listing()
            && sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog
        {
            let empty_matches = HashSet::new();
            let projected =
                sess.project_catalog_tiles(&core.settings, ctx.timestamp_display_mode, &empty_matches);
            let mut routes = Vec::with_capacity(projected.len());
            let mut tiles = Vec::with_capacity(projected.len());
            for (r, t) in projected {
                routes.push(r);
                tiles.push(t);
            }
            let metrics = scry_core::compute_catalog_card_metrics(font_scale);
            let layout_mode = layout_settings.gallery_layout_mode;
            let pad_i8 = scry_core::GRID_VIEWPORT_PADDING.round() as i8;
            let mut events = Vec::new();
            let mut cols_seen = 1usize;
            let surf = tab_cache.catalog_scroll.show_viewport(
                ui,
                ("hn_egui_catalog", tab_id),
                ctx.scroll.smooth_keyboard,
                ctx.scroll.focus_alignment,
                &p,
                |ui, rel_vp, scroll_plan| {
                    Frame::NONE
                        .inner_margin(Margin::same(pad_i8))
                        .show(ui, |ui| {
                            let avail_w = ui.available_width().max(metrics.outer_width);
                            let load_more_tile =
                                has_load_more.then(|| scry_egui::catalog::CatalogLoadMoreTile {
                                    label: if sess.is_loading_more {
                                        "Loading more...".to_string()
                                    } else {
                                        "Load More".to_string()
                                    },
                                    is_focused: sess.load_more_focused,
                                    loading: sess.is_loading_more,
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
                            cols_seen = grid_layout.cols.max(1);
                            events = scry_egui::catalog::ui_catalog_grid(
                                ui,
                                rel_vp,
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
                    emit(HnMessage::LoadMoreListing(tab_id));
                } else if let Some(HnRoute::Item { id }) = routes.get(ev.index) {
                    emit(HnMessage::OpenLink {
                        tab_id,
                        target: HnLinkTarget::Item(*id),
                        background: ev.kind
                            == scry_egui::catalog::CatalogTileClickKind::Background,
                        force_external: false,
                    });
                }
            }
            let new_y = surf.scroll_y;
            if (new_y - last_y).abs() > 1.0 || (vp_h - last_vp_h).abs() > 1.0 {
                tab_cache.last_viewport = Some((new_y, vp_h));
                emit(HnMessage::CatalogScrolled {
                    tab_id,
                    scroll_y: new_y,
                    cols: cols_seen,
                    viewport_width: vp_w,
                    viewport_height: vp_h,
                });
            }
            return;
        }

        // Virtualized Stream view
        let vstate = &mut tab_cache.stream;
        vstate.set_scroll_prefs(ctx.scroll);
        vstate.ensure_geometry_keys(width_key, filter_key);

        let cards = sess.project_cards(
            &core.settings,
            core.global_card_layout,
            ctx.timestamp_display_mode,
        );
        if let Some(ref err) = sess.error {
            ui.label(RichText::new(format!("Error: {err}")).color(p.danger));
        }
        if cards.is_empty() && !sess.is_loading {
            ui.add_space(16.0);
            ui.label(
                RichText::new("No Hacker News items loaded yet. Click Refresh to fetch.")
                    .color(p.text_muted),
            );
            return;
        }

        let total_items = cards.len() + usize::from(has_load_more);
        vstate.stream.focused_idx = sess.stream.focused_idx.min(total_items.saturating_sub(1));

        vstate.show_virtual_cards_estimated(
            ui,
            ("hn_egui_stream", tab_id),
            filter_key,
            state_hash,
            total_items,
            |idx| {
                cards
                    .get(idx)
                    .map_or(LOAD_MORE_ITEM_KEY, |(k, _)| *k)
            },
            |_idx, _| 110.0,
            16.0,
            16.0,
            8.0,
            &p,
            |ui, idx| {
                if let Some((key, spec)) = cards.get(idx) {
                    let is_focused = sess.stream.focused_idx == idx;
                    let is_selected = sess.stream.selection.contains(*key);
                    render_egui_hn_card(
                        ui,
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
                        emit,
                    );
                    let r = ui.min_rect();
                    (
                        *key,
                        CardSlotRects {
                            card_rect: r,
                            body_rect: r,
                            media_rect: None,
                        },
                    )
                } else if has_load_more {
                    let resp = ui.button(if sess.is_loading_more {
                        "Loading more..."
                    } else {
                        "Load More"
                    });
                    if resp.clicked() {
                        emit(HnMessage::LoadMoreListing(tab_id));
                    }
                    (
                        LOAD_MORE_ITEM_KEY,
                        CardSlotRects {
                            card_rect: resp.rect,
                            body_rect: resp.rect,
                            media_rect: None,
                        },
                    )
                } else {
                    let r = ui.min_rect();
                    (
                        LOAD_MORE_ITEM_KEY,
                        CardSlotRects {
                            card_rect: r,
                            body_rect: r,
                            media_rect: None,
                        },
                    )
                }
            },
        );

        let new_y = vstate.stream.scroll_y;
        if (new_y - last_y).abs() > 1.0 || (vp_h - last_vp_h).abs() > 1.0 {
            tab_cache.last_viewport = Some((new_y, vp_h));
            emit(HnMessage::StreamScrolled {
                tab_id,
                scroll_y: new_y,
                viewport_width: vp_w,
                viewport_height: vp_h,
                content_height: vstate.stream.content_height,
            });
        }
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(std::sync::Arc::new(|payload, _private_bytes| {
            let job = payload
                .downcast_ref::<HnScreenshotJob>()
                .ok_or_else(|| "Invalid HnScreenshotJob payload".to_string())?;
            render_hn_screenshot_job(job)
        }))
    }
}

/// Renders an [`HnScreenshotJob`] to a chrome-free offscreen PNG via `egui` offscreen software/GPU renderer.
pub fn render_hn_screenshot_job(job: &HnScreenshotJob) -> Result<RenderedScreenshot, String> {
    let p = job.effective_theme.to_palette();
    let stream_avail_w = (job.render_width - 32.0).max(240.0);
    let mut opts = OffscreenRenderOptions::new(
        (job.render_width.round() as u32).clamp(240, 8192),
        p.bg_base,
    );
    opts.palette = Some(p);
    opts.crop_to_content_width = job.crop_to_content_width
        && job
            .settings
            .effective_card_width_mode(job.global_card_layout)
            != CardWidthMode::Expand;
    let empty_private: SharedPrivateBytes = std::sync::Arc::new(std::sync::RwLock::new(
        std::collections::HashMap::new(),
    ));
    render_egui_offscreen_with_options(&opts, empty_private, |ui| {
        Frame::NONE
            .fill(p.bg_base)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let mut noop = |_msg: HnMessage| {};
                    for (idx, spec) in job.captured_cards.iter().enumerate() {
                        render_egui_hn_card(
                            ui,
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
                            &mut noop,
                        );
                    }
                });
            });
    })
}
