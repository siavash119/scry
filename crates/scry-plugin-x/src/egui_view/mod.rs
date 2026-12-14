pub mod composer;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::Arc;

use scry_core::{
    CardWidthMode, MIN_NESTED_CARD_WIDTH_PX, NESTED_CARD_RAIL_INDENT_PX,
    NESTED_CARD_RAIL_OVERHEAD_PX, NestedCardWidthTree, TabId, TabViewCache, TimestampDisplayMode,
    VIRTUAL_STREAM_CARD_SPACING, resolve_nested_tree_outer_widths,
};
use scry_egui::{
    AppPalette, AuthRecoveryBanner, CardMediaGrid, CardMediaGridTile, CardSlotRects,
    CustomColorsExt, EguiPanelMeta, EguiViewContext, EguiVirtualStreamState, IntoRegisteredPlugin,
    OffscreenRenderOptions, OffscreenScreenshotRenderer, PluginSnapshot, PluginView,
    RegisteredPluginBundle, RichTextCache, RichTextInteraction, ScrollIntent, UniversalCard,
    build_rich_text_layout_job, compute_egui_card_geometry, compute_egui_stream_geometry_key,
    mark_card_pointer_consumed, media_key_to_uri, note_inner_response_consumption,
    record_tab_private_media, render_egui_offscreen_with_options, resolve_card_outer_width,
    show_nested_card_rail, show_selectable_rich_text, trilinear_mipmap_texture_options,
    universal_card_colored_pill, was_card_pointer_consumed,
};
use scry_runtime::{
    CompiledTextMatcher, FocusTarget, MediaStore, RenderedScreenshot, SharedPrivateBytes,
};
use egui::text::LayoutJob;
use egui::{
    CornerRadius, FontId, Frame, Id, Image, Margin, RichText, Sense, Stroke, TextEdit, TextFormat,
    Vec2,
};

use crate::core::card_spec::{
    build_nested_node_card_spec, build_stream_item_card_spec_with_index, card_padding_for_depth,
    attachment_tile_kind, format_compact_count, format_poll_option_line, format_x_post_timestamp,
    is_renderable_inline_orig_key,
    unloaded_reply_count_for_post,
};
use crate::core::nested_replies::{
    ProjectedXNestedNode, XReplyBacklink, build_tab_reply_index_filtered, project_x_nested_replies,
};
use crate::core::{
    X_COMPOSER_PANEL_KEY, XCore, XMessage, XScreenshotJob, XStreamProjection, XTabSession,
};
use crate::model::post::{
    ConversationDisplayMode, XNestedPath, XPoll, XPost, XRichLink, XStreamItem, XSubKey,
    build_x_rich_spans,
};
use crate::model::route::{
    ExploreCategory, HomeTimelineMode, SearchTab, UserProfileTab, XRoute,
};
use crate::model::timeline::{
    XUserProfile,
};

use self::composer::{
    apply_egui_composer_focus, composer_panel_meta, render_egui_inline_confirmations,
    render_egui_post_footer, ui_composer_panel,
};

pub type XBodyLinkTarget = XRichLink;

/// Stable inspection [`Id`] for a root post body `Galley` in `XEguiView`.
pub fn egui_x_post_body_id(tab_id: TabId, status_id: u64) -> Id {
    Id::unique(("x_egui_post_body", tab_id, status_id))
}

/// Stable inspection [`Id`] for a quoted post body `Galley` in `XEguiView`.
pub fn egui_x_quoted_body_id(tab_id: TabId, origin_status_id: u64, quoted_status_id: u64) -> Id {
    Id::unique(("x_egui_quote_body", tab_id, origin_status_id, quoted_status_id))
}

/// Builds a highlighted [`LayoutJob`] and Unicode scalar (`CharIndex`) span table for an X post
/// body, coloring `@handle` mentions, `#hashtags`, and inline URLs in `palette.accent` while
/// keeping surrounding prose in `palette.text_primary`.
pub fn build_x_body_layout_job(
    raw_text: &str,
    wrap_width: f32,
    font_size: f32,
    p: &AppPalette,
) -> (LayoutJob, Vec<(Range<usize>, XBodyLinkTarget)>) {
    let spans = build_x_rich_spans(raw_text, &[]);
    build_rich_text_layout_job(&spans, wrap_width, font_size, p.text_primary, p)
}

fn hash_rich_item_key(val: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    val.hash(&mut h);
    h.finish()
}

fn resolve_x_search_highlight_matcher(
    search: Option<&scry_runtime::TabSearchState>,
    tab: &XTabSession,
) -> Option<(String, CompiledTextMatcher)> {
    let q = if let Some(s) = search {
        (s.highlight_enabled && !s.query.trim().is_empty()).then_some(s.query.trim())
    } else {
        (tab.search_highlight_enabled && !tab.search_query.trim().is_empty())
            .then_some(tab.search_query.trim())
    }?;
    Some((q.to_string(), CompiledTextMatcher::compile_search(q)))
}

fn dispatch_x_link_interaction(
    tab_id: TabId,
    interaction: RichTextInteraction<XRichLink>,
    emit_fn: &mut dyn FnMut(XMessage),
) {
    match interaction {
        RichTextInteraction::PrimaryClick(target) => match target {
            XRichLink::Mention(handle) => emit_fn(XMessage::ActivateMention { tab_id, handle }),
            XRichLink::Hashtag(tag) => emit_fn(XMessage::ActivateHashtag { tab_id, tag }),
            XRichLink::Url(url) => emit_fn(XMessage::OpenOutboundUrl { tab_id, url }),
        },
        RichTextInteraction::MiddleClick(target) | RichTextInteraction::SecondaryClick(target) => {
            match target {
                XRichLink::Mention(handle) => {
                    emit_fn(XMessage::ActivateMentionBackground { tab_id, handle })
                }
                XRichLink::Hashtag(tag) => {
                    emit_fn(XMessage::ActivateHashtagBackground { tab_id, tag })
                }
                XRichLink::Url(url) => emit_fn(XMessage::OpenOutboundUrlBackground { tab_id, url }),
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_rich_body_hinted(
    ui: &mut egui::Ui,
    widget_id: Id,
    inspection_id: Option<Id>,
    cache: Option<&RichTextCache<u64, XRichLink>>,
    cache_item_key: u64,
    raw_text: &str,
    search_hl: Option<&(String, CompiledTextMatcher)>,
    font_size: f32,
    p: &AppPalette,
    for_screenshot: bool,
    hint_mode: Option<&scry_core::HintModeState>,
    hint_status_id: Option<u64>,
    on_emit: Option<(TabId, &mut dyn FnMut(XMessage))>,
) {
    let mut sig_h = std::collections::hash_map::DefaultHasher::new();
    raw_text.hash(&mut sig_h);
    if let Some((q, _)) = search_hl {
        1u8.hash(&mut sig_h);
        q.hash(&mut sig_h);
    } else {
        0u8.hash(&mut sig_h);
    }
    if let Some(hm) = (!for_screenshot)
        .then_some(hint_mode)
        .flatten()
        .filter(|h| h.active)
    {
        1u8.hash(&mut sig_h);
        hm.state_hash().hash(&mut sig_h);
    }
    let content_sig = sig_h.finish();
    let interactive_links = on_emit.is_some() && !for_screenshot;

    let act = show_selectable_rich_text(
        ui,
        widget_id,
        inspection_id,
        cache,
        cache_item_key,
        content_sig,
        font_size,
        p,
        interactive_links,
        interactive_links,
        for_screenshot,
        |wrap_w, eff_fs| {
            let match_ranges = search_hl
                .map(|(_, m)| m.find_ranges(raw_text))
                .unwrap_or_default();
            let base_spans = build_x_rich_spans(raw_text, &match_ranges);
            let spans = if let Some(sid) = hint_status_id {
                let mut link_idx = 0usize;
                scry_core::inject_hint_badges_in_spans(
                    base_spans,
                    (!for_screenshot).then_some(hint_mode).flatten(),
                    |_| {
                        let id = format!("x:span:{sid}:{link_idx}");
                        link_idx += 1;
                        Some(id)
                    },
                )
            } else {
                base_spans
            };
            build_rich_text_layout_job(&spans, wrap_w, eff_fs, p.text_primary, p)
        },
    );

    if let (Some(interaction), Some((tab_id, emit_fn))) = (act, on_emit) {
        dispatch_x_link_interaction(tab_id, interaction, emit_fn);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_rich_body(
    ui: &mut egui::Ui,
    widget_id: Id,
    inspection_id: Option<Id>,
    cache: Option<&RichTextCache<u64, XRichLink>>,
    cache_item_key: u64,
    raw_text: &str,
    search_hl: Option<&(String, CompiledTextMatcher)>,
    font_size: f32,
    p: &AppPalette,
    for_screenshot: bool,
    on_emit: Option<(TabId, &mut dyn FnMut(XMessage))>,
) {
    render_egui_rich_body_hinted(
        ui,
        widget_id,
        inspection_id,
        cache,
        cache_item_key,
        raw_text,
        search_hl,
        font_size,
        p,
        for_screenshot,
        None,
        None,
        on_emit,
    );
}

fn render_egui_static_reply_to(ui: &mut egui::Ui, handle: &str, font_size: f32, p: &AppPalette) {
    let mut job = LayoutJob::default();
    let font_id = FontId::proportional(font_size.max(8.0));
    job.append(
        "↩ Replying to ",
        0.0,
        TextFormat {
            font_id: font_id.clone(),
            color: p.text_muted,
            ..Default::default()
        },
    );
    job.append(
        &format!("@{handle}"),
        0.0,
        TextFormat {
            font_id,
            color: p.accent,
            ..Default::default()
        },
    );
    ui.label(job);
}

#[derive(Clone)]
struct CachedEguiProjection {
    projection_rev: u64,
    origs_len: usize,
    available_origs: Arc<HashSet<String>>,
}

struct XEguiTabCache {
    stream: EguiVirtualStreamState<XSubKey>,
    catalog_scroll: scry_egui::EguiScrollSurface,
    rich_text: Arc<RichTextCache<u64, XRichLink>>,
    projection: Option<CachedEguiProjection>,
}

impl Default for XEguiTabCache {
    fn default() -> Self {
        Self {
            stream: EguiVirtualStreamState::default(),
            catalog_scroll: scry_egui::EguiScrollSurface::default(),
            rich_text: Arc::new(RichTextCache::new()),
            projection: None,
        }
    }
}

#[derive(Default)]
pub struct XEguiView {
    tabs: TabViewCache<XEguiTabCache>,
}

impl std::fmt::Debug for XEguiView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XEguiView")
            .field("stream_count", &self.tabs.live_len())
            .finish()
    }
}

impl XEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has_stashed_tab(&self, tab_id: TabId) -> bool {
        self.tabs.has_stashed(tab_id)
    }

    pub fn has_live_tab(&self, tab_id: TabId) -> bool {
        self.tabs.has_live(tab_id)
    }

    pub fn rich_text_cache(&self, tab_id: TabId) -> Option<&RichTextCache<u64, XRichLink>> {
        self.tabs.get(tab_id).map(|entry| entry.rich_text.as_ref())
    }

    fn ensure_rich_cache(
        &mut self,
        tab_id: TabId,
        is_private: bool,
    ) -> Arc<RichTextCache<u64, XRichLink>> {
        Arc::clone(&self.tabs.get_or_default(tab_id, is_private).rich_text)
    }

    fn ensure_stream_mut(
        &mut self,
        tab_id: TabId,
        is_private: bool,
    ) -> &mut EguiVirtualStreamState<XSubKey> {
        &mut self.tabs.get_or_default(tab_id, is_private).stream
    }

    fn resolve_projection(
        &mut self,
        tab_id: TabId,
        is_private: bool,
        core: &XCore,
        tab: &XTabSession,
        store: &MediaStore,
    ) -> (XStreamProjection, Arc<HashSet<String>>) {
        let projection = tab.projection(&core.settings);
        let origs_len = tab.media_origs.len();
        let entry = self.tabs.get_or_default(tab_id, is_private);
        if let Some(cached) = entry.projection.as_ref()
            && cached.projection_rev == projection.revision
            && cached.origs_len == origs_len
        {
            return (projection, Arc::clone(&cached.available_origs));
        }
        let avail: HashSet<String> = tab
            .media_origs
            .iter()
            .filter(|(_, fk)| store.is_media_available((*fk).clone()))
            .map(|(mid, _)| mid.clone())
            .collect();
        let available_origs = Arc::new(avail);
        entry.projection = Some(CachedEguiProjection {
            projection_rev: projection.revision,
            origs_len,
            available_origs: Arc::clone(&available_origs),
        });
        (projection, available_origs)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_egui_stream_surface(
        &mut self,
        ui: &mut egui::Ui,
        core: &XCore,
        tab_id: TabId,
        tab_opt: Option<&XTabSession>,
        is_catalog: bool,
        snap: PluginSnapshot<'_, XRoute, XTabSession, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(XMessage),
    ) {
        let p = ctx.palette;
        let scale = scry_core::post_font_scale(ctx.post_font_size);

        if let Some(tab) = tab_opt
            && let Some(ref recovery) = tab.auth_recovery
        {
            let is_priv = snap.is_tab_private(tab_id);
            let active_src = core.cookie_store.shared().cookie_import_source();
            let src_opts = core.cookie_store.shared().available_import_sources();
            Frame::NONE
                .inner_margin(Margin::symmetric(16, 8))
                .show(ui, |ui| {
                    let resp = AuthRecoveryBanner::new(recovery, &p)
                        .id_salt(("x_egui_recovery", tab_id))
                        .font_scale(scale)
                        .import_source(&active_src, &src_opts)
                        .show(ui);
                    if let Some(action) = resp.action {
                        emit(XMessage::AuthRecovery {
                            tab_id: Some(tab_id),
                            is_private: is_priv,
                            action,
                        });
                    }
                });
        }

        let Some(tab) = tab_opt else {
            ui.add_space(20.0);
            ui.label(RichText::new("Loading…").color(p.text_muted));
            return;
        };

        let store = snap.media;
        let (
            XStreamProjection {
                items,
                by_id,
                backlinks: backlinks_map,
                ..
            },
            available_origs,
        ) = self.resolve_projection(tab_id, ctx.is_private, core, tab, store);
        if items.is_empty() {
            let msg = if tab.loading {
                "Loading conversation…"
            } else if let Some(ref err) = tab.error_message {
                err.as_str()
            } else if tab.has_loaded_content() {
                "No posts match the active filters."
            } else {
                "No posts available for this route yet."
            };
            Frame::NONE
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    ui.label(RichText::new(msg).size(14.0).color(p.text_muted));
                });
            return;
        }

        let vp_rect = ui.available_rect_before_wrap();
        let vp_w = vp_rect.width().max(320.0);
        let vp_h = vp_rect.height().max(240.0);
        let width_mode = core.settings.card_width_mode;
        let max_card_w = core.settings.max_card_width as f32;

        let timestamp_display_mode = ctx.timestamp_display_mode;
        let filter_hash =
            Self::compute_filter_hash(core, tab, timestamp_display_mode, ctx.post_font_size);
        let width_key = compute_egui_stream_geometry_key(
            vp_w,
            vp_h,
            scale,
            width_mode,
            max_card_w,
            0,
            false,
        );
        let filter_key = compute_egui_stream_geometry_key(
            vp_w,
            vp_h,
            scale,
            width_mode,
            max_card_w,
            filter_hash,
            true,
        );

        let search_hl = resolve_x_search_highlight_matcher(ctx.search, tab);
        let match_set: HashSet<usize> = if let Some((ref hl_q, _)) = search_hl {
            core.matching_indices_for_tab(tab, hl_q).into_iter().collect()
        } else {
            HashSet::new()
        };

        if is_catalog {
            let focused_idx = tab.stream.focused_idx.min(items.len().saturating_sub(1));
            let mut tiles: Vec<scry_core::CatalogTileSpec> = Vec::new();
            let mut tile_meta: Vec<(u64, String)> = Vec::new();
            let mut load_more_state: Option<(bool, bool)> = None;
            for (idx, it) in items.iter().enumerate() {
                match it {
                    XStreamItem::Post { post, .. } => {
                        let is_focused = idx == focused_idx;
                        let is_matched = match_set.contains(&idx);
                        let is_selected = tab
                            .stream
                            .is_card_selected(scry_core::clamp_stream_item_key(post.status_id));
                        let mut tile = crate::core::card_spec::build_x_catalog_tile_spec(
                            post,
                            tab,
                            &core.settings,
                            timestamp_display_mode,
                            is_focused,
                            is_matched,
                            is_selected,
                        );
                        if tile.thumbnail_dims.is_none()
                            && let Some(ref k) = tile.thumbnail
                        {
                            tile.thumbnail_dims = snap.media.resolve_full_dimensions(k.clone());
                        }
                        tiles.push(tile);
                        tile_meta.push((post.status_id, post.author.handle.clone()));
                    }
                    XStreamItem::LoadMoreTimeline { .. } => {
                        load_more_state = Some((tab.loading_more, idx == focused_idx));
                    }
                    _ => {}
                }
            }
            let metrics = scry_core::compute_catalog_card_metrics(scale);
            let layout_mode = core.settings.gallery_layout_mode;
            let pad_i8 = scry_core::GRID_VIEWPORT_PADDING.round() as i8;
            let mut events = Vec::new();
            let mut load_more_clicked = false;
            let entry = self.tabs.get_or_default(tab_id, ctx.is_private);
            entry.stream.clear_pending_ops();
            let surf = entry.catalog_scroll.show_viewport(
                ui,
                ("x_egui_catalog_scroll", tab_id),
                ctx.scroll.smooth_keyboard,
                ctx.scroll.focus_alignment,
                &p,
                |ui, rel_viewport, scroll_plan| {
                    Frame::NONE
                        .inner_margin(Margin::same(pad_i8))
                        .show(ui, |ui| {
                            let avail_w = ui.available_width().max(metrics.outer_width);
                            let load_more_tile = load_more_state.map(|(loading, is_focused)| {
                                scry_egui::catalog::CatalogLoadMoreTile {
                                    label: if loading {
                                        "Loading more…".to_string()
                                    } else {
                                        "Load More Posts".to_string()
                                    },
                                    loading,
                                    is_focused,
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
                } else if let Some((status_id, handle)) = tile_meta.get(ev.index).cloned() {
                    emit(XMessage::OpenConversationThread {
                        tab_id,
                        status_id,
                        author_hint: Some(handle),
                        background: ev.kind == scry_egui::catalog::CatalogTileClickKind::Background,
                    });
                }
            }
            if load_more_clicked {
                emit(XMessage::LoadNextTimelinePage(tab_id));
            }
            if (surf.scroll_y - tab.stream.scroll_y).abs() >= 1.0
                || (surf.viewport_rect.width() - tab.stream.viewport_width).abs() >= 1.0
                || (surf.viewport_rect.height() - tab.stream.viewport_height).abs() >= 1.0
            {
                emit(XMessage::SyncViewport {
                    tab_id,
                    scroll_y: surf.scroll_y,
                    viewport_width: surf.viewport_rect.width(),
                    viewport_height: surf.viewport_rect.height(),
                    content_height: surf.content_height,
                });
            }
            return;
        }

        self.tabs
            .get_or_default(tab_id, ctx.is_private)
            .catalog_scroll
            .clear_pending_ops();

        let mut own_author_ids = HashSet::new();
        if let Some(twid) = core.cookie_store.logged_in_twid(ctx.is_private) {
            own_author_ids.insert(twid);
        }

        let rich_cache = self.ensure_rich_cache(tab_id, ctx.is_private);
        let vstate = self.ensure_stream_mut(tab_id, ctx.is_private);
        vstate.set_scroll_prefs(ctx.scroll);
        vstate.ensure_geometry_keys(width_key, filter_key);

        let focused_idx = tab.stream.focused_idx.min(items.len() - 1);
        vstate.stream.focused_idx = focused_idx;
        vstate.stream.sub_focus = tab.stream.sub_focus;
        vstate.stream.expanded_media = tab.stream.expanded_media.clone();
        vstate.stream.zoomed_media = tab.stream.zoomed_media.clone();
        vstate.stream.revealed_sensitive_media = tab.stream.revealed_sensitive_media.clone();
        vstate.stream.expanded_filter_stubs = tab.stream.expanded_filter_stubs.clone();
        vstate.stream.selection = tab.stream.selection.clone();
        let current_scroll_y = vstate.stream.scroll_y;
        let est_content_h = vstate.stream.content_height;

        let mut est_cfg_h = std::collections::hash_map::DefaultHasher::new();
        filter_key.hash(&mut est_cfg_h);
        if let Some((ref hl_q, _)) = search_hl {
            hl_q.hash(&mut est_cfg_h);
        }
        let est_config_key = est_cfg_h.finish();

        let mut pending_emits: Vec<XMessage> = Vec::new();
        let nested_slots: std::cell::RefCell<Vec<NestedSlotEntry>> =
            std::cell::RefCell::new(Vec::new());
        let mut synced_click_focus = false;
        let mut root_media_rects: Vec<(u64, Vec<egui::Rect>)> = Vec::new();
        let egui_ctx = ui.ctx().clone();

        vstate.show_virtual_cards_estimated(
            ui,
            ("x_egui_stream", tab_id),
            est_config_key,
            filter_hash,
            items.len(),
            |idx| items[idx].stream_key(),
            |idx, _| {
                let is_hit = match_set.contains(&idx);
                let exact = scry_core::is_within_geometry_lookahead(
                    idx,
                    items.len(),
                    Some(focused_idx),
                    current_scroll_y,
                    est_content_h,
                );
                let spec = build_stream_item_card_spec_with_index(
                    &items[idx],
                    tab,
                    &core.settings,
                    scale,
                    is_hit,
                    timestamp_display_mode,
                    &by_id,
                    &backlinks_map,
                    &own_author_ids,
                    ctx.is_private,
                    &|mid| available_origs.contains(mid),
                );
                let (_, _, h) = compute_egui_card_geometry(
                    &egui_ctx,
                    &spec,
                    width_mode,
                    max_card_w,
                    vp_w,
                    vp_h,
                    32.0,
                    exact,
                );
                h.max(24.0)
            },
            16.0,
            16.0,
            VIRTUAL_STREAM_CARD_SPACING,
            &p,
            |ui, idx| {
                let item = &items[idx];
                let item_key = item.stream_key();
                let is_focused = idx == focused_idx;
                let is_matched = match_set.contains(&idx);
                let spec_val = build_stream_item_card_spec_with_index(
                    item,
                    tab,
                    &core.settings,
                    scale,
                    is_matched,
                    timestamp_display_mode,
                    &by_id,
                    &backlinks_map,
                    &own_author_ids,
                    ctx.is_private,
                    &|mid| available_origs.contains(mid),
                );
                let spec = &spec_val;

                match item {
                    XStreamItem::CollapsedFilterStub {
                        post,
                        matched_rule_label,
                        depth,
                    } => {
                        let pad = card_padding_for_depth(*depth);
                        let stub = scry_egui::CollapsedCardStubSpec::new(
                            format!("post by @{}", post.author.handle),
                            Some(std::borrow::Cow::Borrowed(matched_rule_label.as_str())),
                        );
                        let resp = UniversalCard::new(idx, &p)
                            .id(Id::unique(("x_egui_filter_stub", tab_id, item_key)))
                            .width_mode(width_mode, max_card_w, Some(spec))
                            .padding(pad)
                            .font_scale(scale)
                            .focused(is_focused)
                            .matched(is_matched)
                            .selectable(tab.stream.is_card_selected(post.status_id))
                            .collapsed_stub(stub)
                            .show(ui);
                        if resp.selection_toggled {
                            pending_emits.push(XMessage::TogglePostSelection {
                                tab_id,
                                status_id: post.status_id,
                            });
                        } else if resp.stub_toggle_clicked {
                            pending_emits.push(XMessage::ToggleFilterStubExpanded {
                                tab_id,
                                status_id: post.status_id,
                            });
                        }
                        (
                            item_key,
                            CardSlotRects {
                                card_rect: resp.card_rect,
                                body_rect: resp.body_rect,
                                media_rect: resp.media_rect,
                            },
                        )
                    }
                    XStreamItem::ShowMoreReplies { cursor_item } => {
                        let is_expanding = tab.expanding_cursors.contains(&cursor_item.cursor);
                        let (icon_id, lbl) = if is_expanding {
                            (scry_core::IconId::Spinner, "Loading replies…".to_string())
                        } else {
                            (scry_core::IconId::Comment, cursor_item.label.clone())
                        };
                        let resp = UniversalCard::new(idx, &p)
                            .id(Id::unique(("x_egui_cursor_card", tab_id, item_key)))
                            .width_mode(width_mode, max_card_w, Some(spec))
                            .padding(card_padding_for_depth(cursor_item.depth))
                            .font_scale(scale)
                            .focused(is_focused)
                            .pointer_cursor(true)
                            .sense_click(true)
                            .header_left(|ui| {
                                scry_egui::icons::egui_icon_label(
                                    ui,
                                    icon_id,
                                    (12.0 * scale).round(),
                                    p.accent,
                                    &lbl,
                                    (13.0 * scale).round(),
                                    p.accent,
                                );
                            })
                            .show(ui);
                        if resp.clicked {
                            pending_emits.push(XMessage::ExpandReplyCursor {
                                tab_id,
                                cursor: cursor_item.cursor.clone(),
                            });
                        }
                        (
                            item_key,
                            CardSlotRects {
                                card_rect: resp.card_rect,
                                body_rect: resp.body_rect,
                                media_rect: resp.media_rect,
                            },
                        )
                    }
                    XStreamItem::Trend { trend } => {
                        let rcx = EguiXCardRenderCtx {
                            tab_id,
                            settings: &core.settings,
                            tab,
                            store,
                            is_private: ctx.is_private,
                            scale,
                            timestamp_display_mode,
                            palette: &p,
                            by_id: &by_id,
                            backlinks_map: &backlinks_map,
                            own_author_ids: &own_author_ids,
                            rich_cache: Some(rich_cache.as_ref()),
                            search_hl: search_hl.as_ref(),
                            hint_mode: ctx.hint_mode,
                            for_screenshot: false,
                        };
                        let slots = render_egui_trend_card(
                            ui,
                            &rcx,
                            idx,
                            item_key,
                            spec,
                            is_focused,
                            is_matched,
                            trend,
                            Some(&mut pending_emits),
                        );
                        (item_key, slots)
                    }
                    XStreamItem::LoadMoreTimeline { .. } => {
                        let (icon_id, lbl) = if tab.loading_more {
                            (scry_core::IconId::Spinner, "Loading more posts…")
                        } else {
                            (scry_core::IconId::Download, "Load more posts")
                        };
                        let resp = UniversalCard::new(idx, &p)
                            .id(Id::unique(("x_egui_load_more", tab_id, item_key)))
                            .width_mode(width_mode, max_card_w, Some(spec))
                            .padding(card_padding_for_depth(0))
                            .font_scale(scale)
                            .focused(is_focused)
                            .pointer_cursor(true)
                            .sense_click(true)
                            .header_left(|ui| {
                                scry_egui::icons::egui_icon_label(
                                    ui,
                                    icon_id,
                                    (12.0 * scale).round(),
                                    p.accent,
                                    lbl,
                                    (13.0 * scale).round(),
                                    p.accent,
                                );
                            })
                            .show(ui);
                        if resp.clicked {
                            pending_emits.push(XMessage::LoadNextTimelinePage(tab_id));
                        }
                        (
                            item_key,
                            CardSlotRects {
                                card_rect: resp.card_rect,
                                body_rect: resp.body_rect,
                                media_rect: resp.media_rect,
                            },
                        )
                    }
                    XStreamItem::Post {
                        post,
                        depth,
                        is_focal,
                        is_ancestor,
                    } => {
                        let rcx = EguiXCardRenderCtx {
                            tab_id,
                            settings: &core.settings,
                            tab,
                            store,
                            is_private: ctx.is_private,
                            scale,
                            timestamp_display_mode,
                            palette: &p,
                            by_id: &by_id,
                            backlinks_map: &backlinks_map,
                            own_author_ids: &own_author_ids,
                            rich_cache: Some(rich_cache.as_ref()),
                            search_hl: search_hl.as_ref(),
                            hint_mode: ctx.hint_mode,
                            for_screenshot: false,
                        };
                        let slots = render_egui_post_card(
                            ui,
                            &rcx,
                            idx,
                            item_key,
                            spec,
                            is_focused,
                            is_matched,
                            focused_idx,
                            current_scroll_y,
                            post,
                            *depth,
                            *is_focal,
                            *is_ancestor,
                            Some(&mut pending_emits),
                            Some(&mut synced_click_focus),
                            Some(&mut root_media_rects),
                            Some(&nested_slots),
                        );
                        (item_key, slots)
                    }
                }
            },
        );

        for (ikey, rects) in root_media_rects {
            vstate.record_media_attachment_rects(ikey, None, &rects);
        }

        for (root_key, sub_path, slots, media_rects) in nested_slots.into_inner() {
            vstate.record_slot_rects(root_key, sub_path.clone(), slots);
            vstate.record_media_attachment_rects(root_key, sub_path, &media_rects);
        }

        if !synced_click_focus
            && ((vstate.stream.scroll_y - tab.stream.scroll_y).abs() >= 1.0
                || vstate.stream.focused_idx != focused_idx)
        {
            pending_emits.push(XMessage::StreamFocusSynced {
                tab_id,
                focused_idx: vstate.stream.focused_idx,
                sub_focus: vstate.stream.sub_focus,
                scroll_y: vstate.stream.scroll_y,
            });
        }

        for m in pending_emits {
            emit(m);
        }
    }

    fn compute_filter_hash(
        core: &XCore,
        tab: &XTabSession,
        timestamp_display_mode: TimestampDisplayMode,
        post_font_size: u16,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        tab.projection(&core.settings).revision.hash(&mut h);
        tab.loading_more.hash(&mut h);
        tab.location_picker_open.hash(&mut h);
        tab.archive_state.is_archived.hash(&mut h);
        tab.archive_state.is_full_media_archived.hash(&mut h);
        tab.archive_state.full_media_downloading.hash(&mut h);
        tab.pinned_post_ids.len().hash(&mut h);
        let mut pin_xor = 0u64;
        for &pid in &tab.pinned_post_ids {
            pin_xor ^= pid.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        }
        pin_xor.hash(&mut h);
        tab.auto_refresh.hash(&mut h);
        core.settings.blur_sensitive_media.hash(&mut h);
        tab.media_origs.len().hash(&mut h);
        tab.user_profile.is_some().hash(&mut h);
        tab.trend_locations.len().hash(&mut h);
        tab.pending_repost_confirm.hash(&mut h);
        tab.pending_delete_confirm.hash(&mut h);
        tab.loading_inline_threads.len().hash(&mut h);
        tab.downloading_player_posts.len().hash(&mut h);
        tab.stream.layout_geometry_hash().hash(&mut h);
        timestamp_display_mode.hash(&mut h);
        post_font_size.hash(&mut h);
        h.finish()
    }
}

impl IntoRegisteredPlugin for XCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, XEguiView::new())
    }
}

#[allow(clippy::too_many_arguments)]
fn egui_styled_chip_button(
    ui: &mut egui::Ui,
    label: &str,
    font_size: f32,
    pad: Vec2,
    idle_bg: egui::Color32,
    hover_bg: egui::Color32,
    idle_border: egui::Color32,
    hover_border: egui::Color32,
    idle_fg: egui::Color32,
    hover_fg: egui::Color32,
) -> egui::Response {
    let prev_widgets = ui.visuals().widgets.clone();
    let prev_pad = ui.spacing().button_padding;
    {
        let w = &mut ui.visuals_mut().widgets;
        w.inactive.weak_bg_fill = idle_bg;
        w.inactive.bg_fill = idle_bg;
        w.inactive.bg_stroke = Stroke::new(1.0, idle_border);
        w.inactive.fg_stroke.color = idle_fg;
        w.hovered.weak_bg_fill = hover_bg;
        w.hovered.bg_fill = hover_bg;
        w.hovered.bg_stroke = Stroke::new(1.0, hover_border);
        w.hovered.fg_stroke.color = hover_fg;
        w.hovered.expansion = 0.0;
        w.active.weak_bg_fill = hover_bg;
        w.active.bg_fill = hover_bg;
        w.active.bg_stroke = Stroke::new(1.0, hover_border);
        w.active.fg_stroke.color = hover_fg;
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

fn egui_unnest_close_button(ui: &mut egui::Ui, scale: f32, p: &AppPalette) -> egui::Response {
    egui_styled_chip_button(
        ui,
        "✕",
        (11.0 * scale).round(),
        Vec2::new(6.0, 2.0),
        p.bg_card,
        p.bg_card_hover,
        p.border_subtle,
        p.danger,
        p.text_muted,
        p.danger,
    )
}

fn egui_reply_to_chip(
    ui: &mut egui::Ui,
    handle: &str,
    is_open: bool,
    scale: f32,
    p: &AppPalette,
) -> egui::Response {
    let lbl = if is_open {
        format!("↩ @{handle} ▾")
    } else {
        format!("↩ Replying to @{handle}")
    };
    egui_styled_chip_button(
        ui,
        &lbl,
        (11.0 * scale).round(),
        Vec2::new(6.0, 2.0),
        p.bg_input,
        p.bg_card_hover,
        if is_open { p.accent } else { p.border_subtle },
        p.accent,
        if is_open { p.accent_hover } else { p.accent },
        p.accent_hover,
    )
}

#[allow(clippy::too_many_arguments)]
fn render_egui_reply_pills_row(
    ui: &mut egui::Ui,
    tab_id: TabId,
    origin_status_id: u64,
    parent_path: XNestedPath,
    backlinks: &[XReplyBacklink],
    unloaded_replies: u64,
    tab: &XTabSession,
    scale: f32,
    p: &AppPalette,
    row_emits_ref: &std::cell::RefCell<Vec<XMessage>>,
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(6.0, 4.0);
        if backlinks.is_empty() {
            if unloaded_replies > 0 {
                let is_fetching = tab.loading_inline_threads.contains(&parent_path.leaf_id());
                let lbl = if is_fetching {
                    "⏳ Loading replies…".to_string()
                } else {
                    format!("💬 Show {} replies", format_compact_count(unloaded_replies))
                };
                let btn = egui_styled_chip_button(
                    ui,
                    &lbl,
                    (11.0 * scale).round(),
                    Vec2::new(6.0, 2.0),
                    p.bg_input,
                    p.bg_card_hover,
                    p.border_subtle,
                    p.accent,
                    p.accent,
                    p.accent_hover,
                );
                note_inner_response_consumption(ui.ctx(), &btn);
                if btn.clicked() {
                    row_emits_ref.borrow_mut().push(XMessage::LoadMoreForPost {
                        tab_id,
                        status_id: parent_path.leaf_id(),
                        parent_path: Some(parent_path),
                    });
                }
            }
            return;
        }
        ui.label(
            RichText::new("Replies:")
                .size((11.0 * scale).round())
                .color(p.text_muted),
        );
        for bl in backlinks {
            let is_open = tab.is_nested_open(parent_path, bl.status_id);
            let icon = if bl.is_quote { "❝" } else { "↪" };
            let lbl = format!("{icon} @{}", bl.author_handle);
            let btn = egui_styled_chip_button(
                ui,
                &lbl,
                (11.0 * scale).round(),
                Vec2::new(6.0, 2.0),
                if is_open { p.bg_input } else { p.bg_card_alt },
                p.bg_card_hover,
                if is_open { p.accent } else { p.border_subtle },
                p.accent,
                if is_open { p.accent } else { p.text_secondary },
                p.accent,
            );
            note_inner_response_consumption(ui.ctx(), &btn);
            if btn.clicked() {
                row_emits_ref.borrow_mut().push(XMessage::ToggleNestedTarget {
                    tab_id,
                    parent_path,
                    target_status_id: bl.status_id,
                });
            } else if btn.secondary_clicked() {
                row_emits_ref.borrow_mut().push(XMessage::ActivateQuotedPost {
                    tab_id,
                    origin_status_id,
                    quoted_status_id: bl.status_id,
                    quoted_author_handle: bl.author_handle.clone(),
                });
            }
        }
        if unloaded_replies > 0 {
            let leaf_sid = parent_path.leaf_id();
            let is_fetching = tab.loading_inline_threads.contains(&leaf_sid);
            let more_lbl = if is_fetching {
                "⏳ Loading…".to_string()
            } else {
                format!("⬇ +{} more", format_compact_count(unloaded_replies))
            };
            let btn = egui_styled_chip_button(
                ui,
                &more_lbl,
                (11.0 * scale).round(),
                Vec2::new(6.0, 2.0),
                p.bg_input,
                p.bg_card_hover,
                p.border_subtle,
                p.accent,
                p.accent,
                p.accent_hover,
            );
            note_inner_response_consumption(ui.ctx(), &btn);
            if btn.clicked() {
                row_emits_ref.borrow_mut().push(XMessage::LoadMoreForPost {
                    tab_id,
                    status_id: leaf_sid,
                    parent_path: Some(parent_path),
                });
            }
        }
    });
}

type NestedSlotEntry = (u64, Option<Vec<u64>>, CardSlotRects, Vec<egui::Rect>);

struct EguiXCardRenderCtx<'a> {
    tab_id: TabId,
    settings: &'a crate::model::settings::XSettings,
    tab: &'a XTabSession,
    store: &'a MediaStore,
    is_private: bool,
    scale: f32,
    timestamp_display_mode: TimestampDisplayMode,
    palette: &'a AppPalette,
    by_id: &'a HashMap<u64, XPost>,
    backlinks_map: &'a HashMap<u64, Vec<XReplyBacklink>>,
    own_author_ids: &'a HashSet<String>,
    rich_cache: Option<&'a RichTextCache<u64, XRichLink>>,
    search_hl: Option<&'a (String, CompiledTextMatcher)>,
    hint_mode: Option<&'a scry_core::HintModeState>,
    for_screenshot: bool,
}

impl EguiXCardRenderCtx<'_> {
    fn is_own_post(&self, post: &XPost) -> bool {
        let rest_id = post.author.rest_id.trim();
        !rest_id.is_empty() && self.own_author_ids.contains(rest_id)
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_trend_card(
    ui: &mut egui::Ui,
    rcx: &EguiXCardRenderCtx<'_>,
    idx: usize,
    item_key: u64,
    spec: &scry_core::UniversalCardSpec<'_>,
    is_focused: bool,
    is_matched: bool,
    trend: &crate::model::timeline::XTrendItem,
    pending_emits: Option<&mut Vec<XMessage>>,
) -> CardSlotRects {
    let p = rcx.palette;
    let scale = rcx.scale;
    let tab_id = rcx.tab_id;
    let width_mode = rcx.settings.card_width_mode;
    let max_card_w = rcx.settings.max_card_width as f32;
    let id_tag = if rcx.for_screenshot {
        "x_shot_trend"
    } else {
        "x_egui_trend_card"
    };
    let mut card = UniversalCard::new(idx, p)
        .id(Id::unique((id_tag, tab_id, item_key)))
        .width_mode(width_mode, max_card_w, Some(spec))
        .padding(card_padding_for_depth(0))
        .font_scale(scale)
        .for_screenshot(rcx.for_screenshot)
        .header_left(|ui| {
            ui.label(
                RichText::new(format!("#{}", trend.rank))
                    .size((12.5 * scale).round())
                    .color(p.text_muted),
            );
            ui.label(
                RichText::new(&trend.name)
                    .size((14.0 * scale).round())
                    .strong()
                    .color(p.accent),
            );
            if let Some(vol) = trend.tweet_volume {
                universal_card_colored_pill(
                    ui,
                    &format!("{} posts", format_compact_count(vol)),
                    (11.0 * scale).round(),
                    Vec2::new(6.0, 2.0),
                    4,
                    p.bg_input,
                    Stroke::new(1.0, p.border_subtle),
                    p.text_secondary,
                );
            }
        });
    if !rcx.for_screenshot {
        card = card
            .focused(is_focused)
            .matched(is_matched)
            .selectable(rcx.tab.stream.is_card_selected(item_key))
            .pointer_cursor(true)
            .sense_click(true);
    }
    if let Some(ref ctx_str) = trend.domain_context {
        let c_txt = ctx_str.clone();
        card = card.push_sub_header(move |ui| {
            ui.label(
                RichText::new(c_txt)
                    .size((11.5 * scale).round())
                    .color(p.text_secondary),
            );
        });
    }
    let resp = card.show(ui);
    if !rcx.for_screenshot
        && let Some(emits) = pending_emits
    {
        if resp.selection_toggled {
            emits.push(XMessage::TogglePostSelection {
                tab_id,
                status_id: item_key,
            });
        } else if resp.clicked {
            emits.push(XMessage::ActivateTrend {
                tab_id,
                query: trend.query.clone(),
            });
        }
    }
    CardSlotRects {
        card_rect: resp.card_rect,
        body_rect: resp.body_rect,
        media_rect: resp.media_rect,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_post_card(
    ui: &mut egui::Ui,
    rcx: &EguiXCardRenderCtx<'_>,
    idx: usize,
    item_key: u64,
    spec: &scry_core::UniversalCardSpec<'_>,
    is_focused: bool,
    is_matched: bool,
    focused_idx: usize,
    current_scroll_y: f32,
    post: &XPost,
    depth: u8,
    is_focal: bool,
    is_ancestor: bool,
    pending_emits: Option<&mut Vec<XMessage>>,
    synced_click_focus: Option<&mut bool>,
    root_media_rects: Option<&mut Vec<(u64, Vec<egui::Rect>)>>,
    nested_slots: Option<&std::cell::RefCell<Vec<NestedSlotEntry>>>,
) -> CardSlotRects {
    let p = rcx.palette;
    let scale = rcx.scale;
    let tab_id = rcx.tab_id;
    let tab = rcx.tab;
    let width_mode = rcx.settings.card_width_mode;
    let max_card_w = rcx.settings.max_card_width as f32;
    let for_screenshot = rcx.for_screenshot;

    let row_emits = std::cell::RefCell::new(Vec::<XMessage>::new());
    let root_tile_rects_cell = std::cell::RefCell::new(Vec::<egui::Rect>::new());
    let pad = card_padding_for_depth(depth);
    let id_tag = if for_screenshot {
        "x_shot_post"
    } else {
        "x_egui_post_card"
    };
    let mut card = UniversalCard::new(idx, p)
        .id(Id::unique((id_tag, tab_id, item_key)))
        .width_mode(width_mode, max_card_w, Some(spec))
        .padding(pad)
        .font_scale(scale)
        .for_screenshot(for_screenshot);

    if !for_screenshot {
        card = card
            .focused(is_focused)
            .matched(is_matched)
            .selectable(tab.stream.is_card_selected(post.status_id))
            .expanded_filter_stub(tab.stream.is_filter_stub_expanded(post.status_id))
            .sense_click(true);
    }

    if is_focal {
        card = card.semantic_border(Some((p.accent_green, 1.5)));
    }

    card = card.header_left(|ui| {
        let author_lbl = if post.author.verified {
            format!("{} ✓", post.author.name)
        } else if post.author.protected {
            format!("{} 🔒", post.author.name)
        } else {
            post.author.name.clone()
        };
        ui.label(
            RichText::new(author_lbl)
                .size((13.5 * scale).round())
                .strong()
                .color(p.text_primary),
        );
        ui.label(
            RichText::new(format!("@{}", post.author.handle))
                .size((12.5 * scale).round())
                .color(p.text_secondary),
        );
        let ts_display = format_x_post_timestamp(post, rcx.timestamp_display_mode);
        if !ts_display.is_empty() {
            ui.label(
                RichText::new(ts_display)
                    .size((11.5 * scale).round())
                    .color(p.text_muted),
            );
        }
        if is_focal {
            universal_card_colored_pill(
                ui,
                "Focal Post",
                (11.0 * scale).round(),
                Vec2::new(6.0, 2.0),
                4,
                p.bg_input,
                Stroke::new(1.0, p.accent_green),
                p.accent_green,
            );
        } else if is_ancestor {
            universal_card_colored_pill(
                ui,
                "Ancestor",
                (11.0 * scale).round(),
                Vec2::new(6.0, 2.0),
                4,
                p.bg_input,
                Stroke::new(1.0, p.border_subtle),
                p.text_secondary,
            );
        }
        if post.is_note_tweet {
            universal_card_colored_pill(
                ui,
                "Long-Form",
                (11.0 * scale).round(),
                Vec2::new(6.0, 2.0),
                4,
                p.bg_input,
                Stroke::new(1.0, p.accent),
                p.accent,
            );
        }
        if post.deleted {
            universal_card_colored_pill(
                ui,
                "Deleted",
                (11.0 * scale).round(),
                Vec2::new(6.0, 2.0),
                4,
                p.bg_input,
                Stroke::new(1.0, p.danger),
                p.danger,
            );
        }
    });

    if let Some(ref reposter) = post.reposted_by {
        let r_txt = format!(
            "🔁 Reposted by {} (@{})",
            reposter.name, reposter.handle
        );
        card = card.push_sub_header(move |ui| {
            ui.label(
                RichText::new(r_txt)
                    .size((11.5 * scale).round())
                    .color(p.text_secondary),
            );
        });
    }
    if let Some(ref r_handle) = post.in_reply_to_handle {
        let r_handle_cl = r_handle.clone();
        let root_path = XNestedPath::root(post.status_id);
        if !for_screenshot
            && let Some(parent_sid) = post.in_reply_to_status_id
        {
            let is_open = tab.is_nested_open(root_path, parent_sid);
            let row_emits_ref = &row_emits;
            card = card.push_sub_header(move |ui| {
                let btn = egui_reply_to_chip(ui, &r_handle_cl, is_open, scale, p);
                note_inner_response_consumption(ui.ctx(), &btn);
                if btn.clicked() {
                    row_emits_ref
                        .borrow_mut()
                        .push(XMessage::ToggleNestedTarget {
                            tab_id,
                            parent_path: root_path,
                            target_status_id: parent_sid,
                        });
                } else if btn.secondary_clicked() {
                    row_emits_ref
                        .borrow_mut()
                        .push(XMessage::ActivateQuotedPost {
                            tab_id,
                            origin_status_id: post.status_id,
                            quoted_status_id: parent_sid,
                            quoted_author_handle: r_handle_cl,
                        });
                }
            });
        } else {
            card = card.push_sub_header(move |ui| {
                render_egui_static_reply_to(ui, &r_handle_cl, (11.5 * scale).round(), p);
            });
        }
    }

    let root_path = XNestedPath::root(post.status_id);
    let backlinks = rcx
        .backlinks_map
        .get(&post.status_id)
        .cloned()
        .unwrap_or_default();
    let (unloaded_replies, _) = unloaded_reply_count_for_post(post, &backlinks, tab);
    if !backlinks.is_empty() || unloaded_replies > 0 {
        let row_emits_ref = &row_emits;
        let origin_sid = post.status_id;
        card = card.pills_row(move |ui| {
            render_egui_reply_pills_row(
                ui,
                tab_id,
                origin_sid,
                root_path,
                &backlinks,
                unloaded_replies,
                tab,
                scale,
                p,
                row_emits_ref,
            );
        });
    }

    if !post.text.is_empty() {
        let body_txt = post.text.clone();
        let post_sid = post.status_id;
        let row_emits_ref = &row_emits;
        card = card.body(move |ui| {
            if for_screenshot {
                render_egui_rich_body(
                    ui,
                    Id::unique(("x_shot_body", tab_id, post_sid)),
                    None,
                    None,
                    hash_rich_item_key(("shot_root", post_sid)),
                    &body_txt,
                    None,
                    (13.5 * scale).round(),
                    p,
                    true,
                    None,
                );
            } else {
                let mut push_msg = |m| row_emits_ref.borrow_mut().push(m);
                let body_id = egui_x_post_body_id(tab_id, post_sid);
                render_egui_rich_body_hinted(
                    ui,
                    body_id,
                    Some(body_id),
                    rcx.rich_cache,
                    hash_rich_item_key(("root_post", post_sid)),
                    &body_txt,
                    rcx.search_hl,
                    (13.5 * scale).round(),
                    p,
                    false,
                    rcx.hint_mode,
                    Some(post_sid),
                    Some((tab_id, &mut push_msg)),
                );
            }
        });
    }

    if !post.media.is_empty() {
        let row_emits_ref = &row_emits;
        let tile_rects_ref = &root_tile_rects_cell;
        card = card.media_after_body(move |ui| {
            let avail_w = ui.available_width().max(160.0);
            let media_count = post.media.len().min(4);
            let active_tile = tab.active_tile_for_root_post(post.status_id, media_count);
            let mut grid = CardMediaGrid::for_item(post.status_id)
                .tab_id(Some(tab_id))
                .layout_bounds(avail_w, 560.0)
                .after_body(true);
            for (t_idx, att) in post.media.iter().take(4).enumerate() {
                let tile_u8 = t_idx as u8;
                let sub = XSubKey::MediaTile(tile_u8);
                let exp = tab.stream.media_expansion_mode(post.status_id, Some(&sub));
                let blurred = post.possibly_sensitive
                    && rcx.settings.blur_sensitive_media
                    && !tab.stream.is_sensitive_revealed(post.status_id, Some(&sub));
                let is_sub = !for_screenshot
                    && is_focused
                    && (tab.stream.sub_focus == Some(sub)
                        || (media_count >= 2 && usize::from(active_tile) == t_idx));
                let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                let tk = tab.media_thumbs.get(&att.media_id).cloned();
                let fk = tab
                    .media_origs
                    .get(&att.media_id)
                    .filter(|k| is_renderable_inline_orig_key(k))
                    .cloned();
                grid = grid.push_tile(
                    CardMediaGridTile::new()
                        .thumbnail_maybe(tk)
                        .full_media_maybe(fk)
                        .thumbnail_dims(dims)
                        .natural_dims(dims)
                        .kind(attachment_tile_kind(att))
                        .expansion_mode(exp)
                        .sensitive_blurred(blurred)
                        .sub_focused(is_sub),
                );
            }
            let g_resp = grid.show(ui, rcx.store, p);
            if !for_screenshot {
                if let Ok(mut tr) = tile_rects_ref.try_borrow_mut() {
                    tr.extend(g_resp.tiles.iter().map(|t| t.rect));
                }
                for t_resp in g_resp.tiles {
                    let tile_u8 = t_resp.tile_index as u8;
                    if t_resp.reveal_sensitive_clicked {
                        row_emits_ref
                            .borrow_mut()
                            .push(XMessage::RevealSensitiveTile {
                                tab_id,
                                status_id: post.status_id,
                                tile_idx: tile_u8,
                            });
                    } else if t_resp.toggle_zoom_clicked {
                        row_emits_ref.borrow_mut().push(XMessage::ToggleMediaZoom {
                            tab_id,
                            status_id: post.status_id,
                            tile_idx: tile_u8,
                        });
                    } else if t_resp.clicked {
                        row_emits_ref
                            .borrow_mut()
                            .push(XMessage::ActivateMediaTile {
                                tab_id,
                                status_id: post.status_id,
                                tile_idx: tile_u8,
                            });
                    }
                }
            }
        });
    }

    let has_inline_confirm = !for_screenshot
        && (tab.pending_repost_confirm == Some(post.status_id)
            || tab.pending_delete_confirm == Some(post.status_id));
    let nested_nodes =
        project_x_nested_replies(tab, post.status_id, rcx.by_id, rcx.backlinks_map);
    if post.poll.is_some()
        || post.quoted_post.is_some()
        || has_inline_confirm
        || !nested_nodes.is_empty()
    {
        let row_emits_ref = &row_emits;
        card = card.extra_children(move |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            if let Some(ref poll) = post.poll {
                render_egui_poll(ui, poll, scale, p);
            }
            if let Some(ref qp) = post.quoted_post {
                if for_screenshot {
                    let _ = render_egui_quoted_post(
                        ui,
                        None,
                        post.status_id,
                        qp,
                        None,
                        scale,
                        rcx.timestamp_display_mode,
                        p,
                        true,
                        None,
                        None,
                    );
                } else {
                    let mut push_msg = |m| row_emits_ref.borrow_mut().push(m);
                    if render_egui_quoted_post(
                        ui,
                        rcx.rich_cache,
                        post.status_id,
                        qp,
                        rcx.search_hl,
                        scale,
                        rcx.timestamp_display_mode,
                        p,
                        false,
                        rcx.hint_mode,
                        Some((tab_id, &mut push_msg)),
                    ) {
                        row_emits_ref
                            .borrow_mut()
                            .push(XMessage::ActivateQuotedPost {
                                tab_id,
                                origin_status_id: post.status_id,
                                quoted_status_id: qp.status_id,
                                quoted_author_handle: qp.author.handle.clone(),
                            });
                    }
                }
            }
            if has_inline_confirm {
                let mut conf_msgs = Vec::new();
                render_egui_inline_confirmations(ui, tab_id, post, tab, scale, p, &mut conf_msgs);
                row_emits_ref.borrow_mut().extend(conf_msgs);
            }
            if !nested_nodes.is_empty() {
                render_egui_nested_nodes(
                    ui,
                    rcx,
                    &nested_nodes,
                    (!for_screenshot).then_some(row_emits_ref),
                    nested_slots,
                );
            }
        });
    }

    let is_own = rcx.is_own_post(post);
    let is_post_pinned = tab.is_archived() || tab.pinned_post_ids.contains(&post.status_id);
    let is_dl_play = !for_screenshot && tab.downloading_player_posts.contains(&post.status_id);
    let active_media_tile =
        usize::from(tab.active_tile_for_root_post(post.status_id, post.media.len()));
    let row_emits_ref = &row_emits;
    card = card.footer(move |ui| {
        let mut footer_msgs = Vec::new();
        render_egui_post_footer(
            ui,
            tab_id,
            post,
            active_media_tile,
            is_own,
            rcx.is_private,
            is_post_pinned,
            is_dl_play,
            scale,
            p,
            &mut footer_msgs,
        );
        if !for_screenshot {
            row_emits_ref.borrow_mut().extend(footer_msgs);
        }
    });

    let resp = card.show(ui);
    if !for_screenshot {
        let emitted = row_emits.into_inner();
        let inner_acted = !emitted.is_empty();
        if let Some(emits) = pending_emits {
            emits.extend(emitted);
            if resp.selection_toggled {
                emits.push(XMessage::TogglePostSelection {
                    tab_id,
                    status_id: post.status_id,
                });
            } else if resp.stub_toggle_clicked {
                emits.push(XMessage::ToggleFilterStubExpanded {
                    tab_id,
                    status_id: post.status_id,
                });
            } else if !inner_acted && resp.clicked && idx != focused_idx {
                if let Some(flag) = synced_click_focus {
                    *flag = true;
                }
                emits.push(XMessage::StreamFocusSynced {
                    tab_id,
                    focused_idx: idx,
                    sub_focus: None,
                    scroll_y: current_scroll_y,
                });
            }
        }
        let root_tile_rects = root_tile_rects_cell.into_inner();
        if !root_tile_rects.is_empty()
            && let Some(rects) = root_media_rects
        {
            rects.push((item_key, root_tile_rects));
        }
    }

    CardSlotRects {
        card_rect: resp.card_rect,
        body_rect: resp.body_rect,
        media_rect: resp.media_rect,
    }
}

fn render_egui_nested_nodes(
    ui: &mut egui::Ui,
    rcx: &EguiXCardRenderCtx<'_>,
    nodes: &[ProjectedXNestedNode],
    row_emits_ref: Option<&std::cell::RefCell<Vec<XMessage>>>,
    nested_slots_ref: Option<&std::cell::RefCell<Vec<NestedSlotEntry>>>,
) {
    let width_mode = rcx.settings.card_width_mode;
    let max_card_w = rcx.settings.max_card_width as f32;
    let avail_for_node =
        (ui.available_width() - NESTED_CARD_RAIL_INDENT_PX).max(MIN_NESTED_CARD_WIDTH_PX);
    let widths: Vec<NestedCardWidthTree> = nodes
        .iter()
        .map(|node| {
            resolve_nested_tree_outer_widths(
                node,
                width_mode,
                max_card_w,
                avail_for_node,
                NESTED_CARD_RAIL_OVERHEAD_PX,
                &|n| n.children.as_slice(),
                &|n, eff_max| {
                    let nested_spec = build_nested_node_card_spec(
                        n,
                        rcx.tab,
                        rcx.settings,
                        rcx.scale,
                        rcx.timestamp_display_mode,
                        &|mid| {
                            rcx.tab
                                .media_origs
                                .get(mid)
                                .is_some_and(|fk| rcx.store.is_media_available(fk.clone()))
                        },
                    );
                    resolve_card_outer_width(
                        ui.ctx(),
                        Some(&nested_spec),
                        CardWidthMode::Tight,
                        max_card_w,
                        eff_max,
                    )
                },
            )
        })
        .collect();
    render_egui_nested_nodes_with_widths(ui, rcx, nodes, &widths, row_emits_ref, nested_slots_ref);
}

fn render_egui_nested_nodes_with_widths(
    ui: &mut egui::Ui,
    rcx: &EguiXCardRenderCtx<'_>,
    nodes: &[ProjectedXNestedNode],
    widths: &[NestedCardWidthTree],
    row_emits_ref: Option<&std::cell::RefCell<Vec<XMessage>>>,
    nested_slots_ref: Option<&std::cell::RefCell<Vec<NestedSlotEntry>>>,
) {
    let tab_id = rcx.tab_id;
    let tab = rcx.tab;
    let store = rcx.store;
    let scale = rcx.scale;
    let p = rcx.palette;
    let width_mode = rcx.settings.card_width_mode;
    let max_card_w = rcx.settings.max_card_width as f32;
    let for_screenshot = rcx.for_screenshot;

    Frame::NONE
        .inner_margin(Margin {
            left: 0,
            right: 0,
            top: 4,
            bottom: 0,
        })
        .show(ui, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for (node, w_tree) in nodes.iter().zip(widths.iter()) {
                    let depth = node.path.depth();
                    let bg_color = if depth.is_multiple_of(2) {
                        p.bg_input_alt
                    } else {
                        p.bg_input
                    };
                    let is_sub_focused = !for_screenshot
                        && matches!(
                            tab.stream.sub_focus,
                            Some(XSubKey::NestedPost { path, .. }) if path == node.path
                        );
                    let path_copy = node.path;

                    let Some(ref post) = node.post else {
                        let lbl = if !for_screenshot && node.is_loading {
                            format!("⏳ Loading post #{}…", node.status_id)
                        } else {
                            format!("Post #{} unavailable", node.status_id)
                        };
                        let id_tag = if for_screenshot {
                            "x_shot_nested_missing"
                        } else {
                            "x_egui_nested_placeholder"
                        };
                        let resp =
                            show_nested_card_rail(ui, is_sub_focused, for_screenshot, p, |ui| {
                                let mut card = UniversalCard::new(depth, p)
                                    .id(Id::unique((id_tag, tab_id, path_copy)))
                                    .width_mode(width_mode, max_card_w, None)
                                    .outer_width(Some(w_tree.outer_width))
                                    .background_override(Some(bg_color))
                                    .padding([8.0, 12.0])
                                    .compact(true)
                                    .font_scale(scale)
                                    .for_screenshot(for_screenshot)
                                    .header_left(|ui| {
                                        ui.label(
                                            RichText::new(lbl)
                                                .size((12.0 * scale).round())
                                                .color(p.text_muted),
                                        );
                                    });
                                if !for_screenshot {
                                    card = card.focused(is_sub_focused).header_right(|ui| {
                                        let x_btn = egui_unnest_close_button(ui, scale, p);
                                        note_inner_response_consumption(ui.ctx(), &x_btn);
                                        if x_btn.clicked()
                                            && let Some(emits) = row_emits_ref
                                        {
                                            emits.borrow_mut().push(XMessage::UnnestPath {
                                                tab_id,
                                                path: path_copy,
                                            });
                                        }
                                    });
                                }
                                card.show(ui)
                            })
                            .inner;
                        if !for_screenshot
                            && let Some(slots) = nested_slots_ref
                        {
                            slots.borrow_mut().push((
                                path_copy.root_id(),
                                Some(path_copy.as_slice().to_vec()),
                                CardSlotRects {
                                    card_rect: resp.card_rect,
                                    body_rect: resp.body_rect,
                                    media_rect: resp.media_rect,
                                },
                                Vec::new(),
                            ));
                        }
                        continue;
                    };

                    let inner_emits = std::cell::RefCell::new(Vec::<XMessage>::new());
                    let nested_tile_rects_cell = std::cell::RefCell::new(Vec::<egui::Rect>::new());
                    let id_tag = if for_screenshot {
                        "x_shot_nested"
                    } else {
                        "x_egui_nested_card"
                    };
                    let mut card = UniversalCard::new(depth, p)
                        .id(Id::unique((id_tag, tab_id, path_copy)))
                        .width_mode(width_mode, max_card_w, None)
                        .outer_width(Some(w_tree.outer_width))
                        .background_override(Some(bg_color))
                        .padding([8.0, 12.0])
                        .font_scale(scale)
                        .for_screenshot(for_screenshot)
                        .header_left(|ui| {
                            let author_lbl = if post.author.verified {
                                format!("{} ✓", post.author.name)
                            } else if post.author.protected {
                                format!("{} 🔒", post.author.name)
                            } else {
                                post.author.name.clone()
                            };
                            ui.label(
                                RichText::new(author_lbl)
                                    .size((13.0 * scale).round())
                                    .strong()
                                    .color(p.text_primary),
                            );
                            ui.label(
                                RichText::new(format!("@{}", post.author.handle))
                                    .size((12.0 * scale).round())
                                    .color(p.text_secondary),
                            );
                            let ts_display =
                                format_x_post_timestamp(post, rcx.timestamp_display_mode);
                            if !ts_display.is_empty() {
                                ui.label(
                                    RichText::new(ts_display)
                                        .size((11.0 * scale).round())
                                        .color(p.text_muted),
                                );
                            }
                            if post.deleted {
                                universal_card_colored_pill(
                                    ui,
                                    "Deleted",
                                    (11.0 * scale).round(),
                                    Vec2::new(6.0, 2.0),
                                    4,
                                    p.bg_input,
                                    Stroke::new(1.0, p.danger),
                                    p.danger,
                                );
                            }
                        });
                    if !for_screenshot {
                        let inner_ref = &inner_emits;
                        card = card
                            .focused(is_sub_focused)
                            .sense_click(true)
                            .header_right(move |ui| {
                                let x_btn = egui_unnest_close_button(ui, scale, p);
                                note_inner_response_consumption(ui.ctx(), &x_btn);
                                if x_btn.clicked() {
                                    inner_ref.borrow_mut().push(XMessage::UnnestPath {
                                        tab_id,
                                        path: path_copy,
                                    });
                                }
                            });
                    }

                    if let Some(ref r_handle) = post.in_reply_to_handle {
                        let r_cl = r_handle.clone();
                        if !for_screenshot
                            && let Some(parent_sid) = post.in_reply_to_status_id
                            && !path_copy.contains(parent_sid)
                        {
                            let is_open = tab.is_nested_open(path_copy, parent_sid);
                            let inner_ref = &inner_emits;
                            card = card.push_sub_header(move |ui| {
                                let btn = egui_reply_to_chip(ui, &r_cl, is_open, scale, p);
                                note_inner_response_consumption(ui.ctx(), &btn);
                                if btn.clicked() {
                                    inner_ref.borrow_mut().push(XMessage::ToggleNestedTarget {
                                        tab_id,
                                        parent_path: path_copy,
                                        target_status_id: parent_sid,
                                    });
                                }
                            });
                        } else {
                            card = card.push_sub_header(move |ui| {
                                render_egui_static_reply_to(
                                    ui,
                                    &r_cl,
                                    (11.0 * scale).round(),
                                    p,
                                );
                            });
                        }
                    }

                    if !for_screenshot {
                        let (unloaded_replies, _) =
                            unloaded_reply_count_for_post(post, &node.backlinks, tab);
                        if !node.backlinks.is_empty() || unloaded_replies > 0 {
                            let inner_ref = &inner_emits;
                            let bl_slice = node.backlinks.as_slice();
                            let origin_sid = post.status_id;
                            card = card.pills_row(move |ui| {
                                render_egui_reply_pills_row(
                                    ui,
                                    tab_id,
                                    origin_sid,
                                    path_copy,
                                    bl_slice,
                                    unloaded_replies,
                                    tab,
                                    scale,
                                    p,
                                    inner_ref,
                                );
                            });
                        }
                    }

                    if !post.text.is_empty() {
                        let body_txt = post.text.clone();
                        let post_sid = post.status_id;
                        let inner_ref = &inner_emits;
                        card = card.body(move |ui| {
                            if for_screenshot {
                                render_egui_rich_body(
                                    ui,
                                    Id::unique(("x_shot_nested_body", tab_id, post_sid)),
                                    None,
                                    None,
                                    hash_rich_item_key(("shot_nested", post_sid)),
                                    &body_txt,
                                    None,
                                    (13.0 * scale).round(),
                                    p,
                                    true,
                                    None,
                                );
                            } else {
                                let mut push_msg = |m| inner_ref.borrow_mut().push(m);
                                render_egui_rich_body(
                                    ui,
                                    Id::unique(("x_egui_nested_body", tab_id, path_copy)),
                                    None,
                                    rcx.rich_cache,
                                    hash_rich_item_key(("nested_post", path_copy)),
                                    &body_txt,
                                    rcx.search_hl,
                                    (13.0 * scale).round(),
                                    p,
                                    false,
                                    Some((tab_id, &mut push_msg)),
                                );
                            }
                        });
                    }

                    if !post.media.is_empty() {
                        let inner_ref = &inner_emits;
                        let tile_rects_ref = &nested_tile_rects_cell;
                        let root_id = path_copy.root_id();
                        card = card.media_after_body(move |ui| {
                            let avail_w = ui.available_width().max(MIN_NESTED_CARD_WIDTH_PX);
                            let media_count = post.media.len().min(4);
                            let focused_media_tile = match tab.stream.sub_focus {
                                Some(XSubKey::NestedPost { path, media_tile })
                                    if path == path_copy =>
                                {
                                    media_tile
                                }
                                _ => None,
                            };
                            let active_tile = tab.active_tile_for_nested_path(
                                path_copy,
                                focused_media_tile,
                                media_count,
                            );
                            let mut grid = CardMediaGrid::for_item(post.status_id)
                                .tab_id(Some(tab_id))
                                .layout_bounds(avail_w, 480.0)
                                .after_body(true);
                            for (t_idx, att) in post.media.iter().take(4).enumerate() {
                                let tile_u8 = t_idx as u8;
                                let sub = XSubKey::NestedPost {
                                    path: path_copy,
                                    media_tile: Some(tile_u8),
                                };
                                let exp = tab.stream.media_expansion_mode(root_id, Some(&sub));
                                let blurred = post.possibly_sensitive
                                    && rcx.settings.blur_sensitive_media
                                    && !tab.stream.is_sensitive_revealed(root_id, Some(&sub));
                                let is_tile_focused = !for_screenshot
                                    && is_sub_focused
                                    && (focused_media_tile == Some(tile_u8)
                                        || (media_count >= 2
                                            && usize::from(active_tile) == t_idx));
                                let dims =
                                    att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                                let tk = tab.media_thumbs.get(&att.media_id).cloned();
                                let fk = tab
                                    .media_origs
                                    .get(&att.media_id)
                                    .filter(|k| is_renderable_inline_orig_key(k))
                                    .cloned();
                                grid = grid.push_tile(
                                    CardMediaGridTile::new()
                                        .thumbnail_maybe(tk)
                                        .full_media_maybe(fk)
                                        .thumbnail_dims(dims)
                                        .natural_dims(dims)
                                        .kind(attachment_tile_kind(att))
                                        .expansion_mode(exp)
                                        .sensitive_blurred(blurred)
                                        .sub_focused(is_tile_focused),
                                );
                            }
                            let g_resp = grid.show(ui, store, p);
                            if !for_screenshot {
                                if let Ok(mut tr) = tile_rects_ref.try_borrow_mut() {
                                    tr.extend(g_resp.tiles.iter().map(|t| t.rect));
                                }
                                for t_resp in g_resp.tiles {
                                    let tile_u8 = t_resp.tile_index as u8;
                                    if t_resp.reveal_sensitive_clicked {
                                        inner_ref.borrow_mut().push(
                                            XMessage::RevealNestedSensitiveTile {
                                                tab_id,
                                                path: path_copy,
                                                tile_idx: tile_u8,
                                            },
                                        );
                                    } else if t_resp.toggle_zoom_clicked {
                                        inner_ref.borrow_mut().push(
                                            XMessage::ToggleNestedMediaZoom {
                                                tab_id,
                                                path: path_copy,
                                                tile_idx: tile_u8,
                                            },
                                        );
                                    } else if t_resp.clicked {
                                        inner_ref.borrow_mut().push(
                                            XMessage::ActivateNestedMediaTile {
                                                tab_id,
                                                path: path_copy,
                                                tile_idx: tile_u8,
                                            },
                                        );
                                    }
                                }
                            }
                        });
                    }

                    let has_conf = !for_screenshot
                        && (tab.pending_repost_confirm == Some(post.status_id)
                            || tab.pending_delete_confirm == Some(post.status_id));
                    if post.poll.is_some()
                        || post.quoted_post.is_some()
                        || has_conf
                        || !node.children.is_empty()
                    {
                        let inner_ref = &inner_emits;
                        let child_slice = node.children.as_slice();
                        let child_widths = w_tree.children.as_slice();
                        card = card.extra_children(move |ui| {
                            ui.spacing_mut().item_spacing.y = 6.0;
                            if let Some(ref poll) = post.poll {
                                render_egui_poll(ui, poll, scale, p);
                            }
                            if let Some(ref qp) = post.quoted_post {
                                if for_screenshot {
                                    let _ = render_egui_quoted_post(
                                        ui,
                                        None,
                                        post.status_id,
                                        qp,
                                        None,
                                        scale,
                                        rcx.timestamp_display_mode,
                                        p,
                                        true,
                                        None,
                                        None,
                                    );
                                } else {
                                    let mut push_msg = |m| inner_ref.borrow_mut().push(m);
                                    if render_egui_quoted_post(
                                        ui,
                                        rcx.rich_cache,
                                        post.status_id,
                                        qp,
                                        rcx.search_hl,
                                        scale,
                                        rcx.timestamp_display_mode,
                                        p,
                                        false,
                                        rcx.hint_mode,
                                        Some((tab_id, &mut push_msg)),
                                    ) {
                                        inner_ref.borrow_mut().push(XMessage::ActivateQuotedPost {
                                            tab_id,
                                            origin_status_id: post.status_id,
                                            quoted_status_id: qp.status_id,
                                            quoted_author_handle: qp.author.handle.clone(),
                                        });
                                    }
                                }
                            }
                            if has_conf {
                                let mut conf_msgs = Vec::new();
                                render_egui_inline_confirmations(
                                    ui,
                                    tab_id,
                                    post,
                                    tab,
                                    scale,
                                    p,
                                    &mut conf_msgs,
                                );
                                inner_ref.borrow_mut().extend(conf_msgs);
                            }
                            if !child_slice.is_empty() {
                                render_egui_nested_nodes_with_widths(
                                    ui,
                                    rcx,
                                    child_slice,
                                    child_widths,
                                    (!for_screenshot).then_some(inner_ref),
                                    nested_slots_ref,
                                );
                            }
                        });
                    }

                    let is_own = rcx.is_own_post(post);
                    let is_pinned =
                        tab.is_archived() || tab.pinned_post_ids.contains(&post.status_id);
                    let is_dl_play =
                        !for_screenshot && tab.downloading_player_posts.contains(&post.status_id);
                    let nested_media_tile = match tab.stream.sub_focus {
                        Some(XSubKey::NestedPost { path, media_tile }) if path == node.path => {
                            media_tile
                        }
                        _ => None,
                    };
                    let active_media_tile = usize::from(tab.active_tile_for_nested_path(
                        node.path,
                        nested_media_tile,
                        post.media.len(),
                    ));
                    let inner_ref = &inner_emits;
                    card = card.footer(move |ui| {
                        let mut footer_msgs = Vec::new();
                        render_egui_post_footer(
                            ui,
                            tab_id,
                            post,
                            active_media_tile,
                            is_own,
                            rcx.is_private,
                            is_pinned,
                            is_dl_play,
                            scale,
                            p,
                            &mut footer_msgs,
                        );
                        if !for_screenshot {
                            inner_ref.borrow_mut().extend(footer_msgs);
                        }
                    });

                    let resp = show_nested_card_rail(ui, is_sub_focused, for_screenshot, p, |ui| {
                        card.show(ui)
                    })
                    .inner;
                    if !for_screenshot {
                        let nested_tile_rects = nested_tile_rects_cell.into_inner();
                        if let Some(slots) = nested_slots_ref {
                            slots.borrow_mut().push((
                                path_copy.root_id(),
                                Some(path_copy.as_slice().to_vec()),
                                CardSlotRects {
                                    card_rect: resp.card_rect,
                                    body_rect: resp.body_rect,
                                    media_rect: resp.media_rect,
                                },
                                nested_tile_rects,
                            ));
                        }
                        let emitted = inner_emits.into_inner();
                        let child_acted = !emitted.is_empty();
                        if let Some(emits) = row_emits_ref {
                            emits.borrow_mut().extend(emitted);
                            if !child_acted && resp.clicked {
                                mark_nested_click_consumed(ui.ctx());
                                emits.borrow_mut().push(XMessage::StreamFocusSynced {
                                    tab_id,
                                    focused_idx: tab.stream.focused_idx,
                                    sub_focus: Some(XSubKey::NestedPost {
                                        path: path_copy,
                                        media_tile: None,
                                    }),
                                    scroll_y: tab.stream.scroll_y,
                                });
                            }
                        }
                    }
                }
            });
        });
}

fn mark_nested_click_consumed(ctx: &egui::Context) {
    scry_egui::mark_card_pointer_consumed(ctx);
}

/// Responsive wrapping view header for `XEguiView` matching `scry-iced`'s `ResponsiveToolbarRow`:
/// lays out title, count pill, and route/filter/action buttons in natural left-to-right wrapping
/// flow so controls never collide with or overlap the header title at any window width.
pub fn ui_x_responsive_toolbar(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    title: &str,
    pill_text: Option<&str>,
    p: &AppPalette,
    render_controls: impl FnOnce(&mut egui::Ui, &mut dyn FnMut(&egui::Response)),
) -> egui::Rect {
    let pills: Vec<&str> = pill_text.into_iter().collect();
    ui_x_responsive_toolbar_with_pills(ui, id_salt, title, &pills, p, render_controls)
}

pub fn ui_x_responsive_toolbar_with_pills(
    ui: &mut egui::Ui,
    id_salt: impl Hash + std::fmt::Debug,
    title: &str,
    pills: &[&str],
    p: &AppPalette,
    render_controls: impl FnOnce(&mut egui::Ui, &mut dyn FnMut(&egui::Response)),
) -> egui::Rect {
    scry_egui::ui_responsive_toolbar_titled(
        ui,
        ("x_egui_toolbar", id_salt),
        title,
        pills,
        p,
        render_controls,
    )
}

fn render_egui_poll(ui: &mut egui::Ui, poll: &XPoll, scale: f32, p: &AppPalette) {
    let total = poll.total_votes();
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        for opt in &poll.options {
            let line = format_poll_option_line(&opt.label, opt.votes, total);
            Frame::NONE
                .fill(p.bg_input)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(80.0));
                    ui.label(
                        RichText::new(line)
                            .size((12.0 * scale).round())
                            .color(p.text_primary),
                    );
                });
        }
        let summary = if poll.counts_are_final {
            format!("📊 Final results · {} votes", format_compact_count(total))
        } else {
            format!("📊 Poll · {} votes", format_compact_count(total))
        };
        ui.label(
            RichText::new(summary)
                .size((11.0 * scale).round())
                .color(p.text_muted),
        );
    });
}

#[allow(clippy::too_many_arguments)]
fn render_egui_quoted_post(
    ui: &mut egui::Ui,
    rich_cache: Option<&RichTextCache<u64, XRichLink>>,
    origin_status_id: u64,
    qp: &XPost,
    search_hl: Option<&(String, CompiledTextMatcher)>,
    scale: f32,
    timestamp_display_mode: TimestampDisplayMode,
    p: &AppPalette,
    for_screenshot: bool,
    hint_mode: Option<&scry_core::HintModeState>,
    on_emit: Option<(TabId, &mut dyn FnMut(XMessage))>,
) -> bool {
    let tab_id_opt = on_emit.as_ref().map(|(tid, _)| *tid);
    let consumed_before = was_card_pointer_consumed(ui.ctx());
    let mut clicked = false;
    let frame_resp = Frame::NONE
        .fill(p.bg_input)
        .stroke(Stroke::new(1.0, p.border_color))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_min_width((ui.available_width() - 2.0).max(100.0));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    if !for_screenshot
                        && let Some(badge) =
                            hint_mode.and_then(|hm| hm.badge_for(&format!("x:quote:{origin_status_id}")))
                    {
                        scry_egui::hint_mode::ui_inline_hint_badge(ui, badge, p);
                    }
                    ui.label(
                        RichText::new(&qp.author.name)
                            .size((12.0 * scale).round())
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.label(
                        RichText::new(format!("@{}", qp.author.handle))
                            .size((11.5 * scale).round())
                            .color(p.text_secondary),
                    );
                    let qp_ts = format_x_post_timestamp(qp, timestamp_display_mode);
                    if !qp_ts.is_empty() {
                        ui.label(
                            RichText::new(qp_ts)
                                .size((11.0 * scale).round())
                                .color(p.text_muted),
                        );
                    }
                });
                let qid = tab_id_opt
                    .map(|tid| egui_x_quoted_body_id(tid, origin_status_id, qp.status_id))
                    .unwrap_or_else(|| Id::unique(("x_egui_quote_body", origin_status_id, qp.status_id)));
                render_egui_rich_body(
                    ui,
                    qid,
                    tab_id_opt.map(|tid| egui_x_quoted_body_id(tid, origin_status_id, qp.status_id)),
                    rich_cache,
                    hash_rich_item_key(("quoted_post", origin_status_id, qp.status_id)),
                    &qp.text,
                    search_hl,
                    (12.5 * scale).round(),
                    p,
                    for_screenshot,
                    on_emit,
                );
            });
        });

    if for_screenshot {
        return false;
    }

    let inner_link_consumed = !consumed_before && was_card_pointer_consumed(ui.ctx());
    let qrect = frame_resp.response.rect;
    let press_id = Id::unique(("x_egui_quote_press", tab_id_opt, origin_status_id, qp.status_id));
    let ctx = ui.ctx();
    if ui.rect_contains_pointer(qrect) {
        ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let (pressed_pos, released_pos) = ctx.input(|i| {
        let cur = i.pointer.interact_pos().or_else(|| i.pointer.latest_pos());
        let p_pos = i
            .pointer
            .button_pressed(egui::PointerButton::Primary)
            .then_some(cur)
            .flatten();
        let r_pos = i
            .pointer
            .button_released(egui::PointerButton::Primary)
            .then_some(cur)
            .flatten();
        (p_pos, r_pos)
    });
    if let Some(pos) = pressed_pos {
        if qrect.contains(pos) {
            ctx.data_mut(|d| d.insert_temp(press_id, pos));
            mark_card_pointer_consumed(ctx);
        } else {
            ctx.data_mut(|d| d.remove_temp::<egui::Pos2>(press_id));
        }
    }
    if let Some(cur) = released_pos {
        let prev = ctx.data_mut(|d| d.remove_temp::<egui::Pos2>(press_id));
        if !inner_link_consumed
            && let Some(orig) = prev
            && qrect.contains(cur)
            && orig.distance(cur) <= scry_egui::rich_text::EGUI_RICH_CLICK_SLOP_PX
        {
            mark_card_pointer_consumed(ctx);
            clicked = true;
        }
    }
    clicked
}

#[allow(clippy::too_many_arguments)]
fn render_egui_user_profile_header(
    ui: &mut egui::Ui,
    tab_id: TabId,
    prof: &XUserProfile,
    tab: &XTabSession,
    rich_cache: &RichTextCache<u64, XRichLink>,
    scale: f32,
    p: &AppPalette,
    emit: &mut dyn FnMut(XMessage),
) {
    let model = crate::core::view_models::build_x_profile_header_model(prof);
    Frame::NONE
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| {
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_color))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 12))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(200.0));
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if let Some(av_key) = tab.media_thumbs.get(&prof.avatar_media_id()) {
                            record_tab_private_media(ui.ctx(), tab_id, av_key);
                            let uri = media_key_to_uri(av_key);
                            ui.add(
                                Image::from_uri(uri)
                                    .texture_options(trilinear_mipmap_texture_options())
                                    .fit_to_exact_size(Vec2::splat(48.0))
                                    .corner_radius(CornerRadius::same(24)),
                            );
                        } else {
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                            ui.painter().rect(
                                rect,
                                CornerRadius::same(24),
                                p.bg_input,
                                Stroke::new(1.0, p.border_color),
                                egui::StrokeKind::Inside,
                            );
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                &model.avatar_initial,
                                egui::FontId::proportional((18.0 * scale).round()),
                                p.text_primary,
                            );
                        }

                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 4.0;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.label(
                                    RichText::new(&model.display_name)
                                        .size((16.0 * scale).round())
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.label(
                                    RichText::new(&model.handle_label)
                                        .size((13.5 * scale).round())
                                        .color(p.text_secondary),
                                );
                            });

                            ui.label(
                                RichText::new(&model.stats_label)
                                    .size((12.0 * scale).round())
                                    .color(p.text_muted),
                            );

                            if !prof.bio.is_empty() {
                                render_egui_rich_body(
                                    ui,
                                    Id::unique(("x_egui_profile_bio", tab_id)),
                                    None,
                                    Some(rich_cache),
                                    hash_rich_item_key(("profile_bio", &prof.handle)),
                                    &prof.bio,
                                    None,
                                    (13.0 * scale).round(),
                                    p,
                                    false,
                                    Some((tab_id, emit)),
                                );
                            }

                            if let (Some(site), Some(site_lbl)) =
                                (prof.website_url.as_ref(), model.website_label.as_deref())
                                && ui
                                    .button(
                                        RichText::new(site_lbl)
                                            .size((11.5 * scale).round())
                                            .color(p.accent),
                                    )
                                    .clicked()
                            {
                                emit(XMessage::OpenOutboundUrl {
                                    tab_id,
                                    url: site.clone(),
                                });
                            }
                        });
                    });
                });
        });
}

fn render_egui_trend_location_picker(
    ui: &mut egui::Ui,
    tab_id: TabId,
    active_woeid: u32,
    tab: &XTabSession,
    scale: f32,
    p: &AppPalette,
    emit: &mut dyn FnMut(XMessage),
) {
    let picker = crate::core::view_models::build_x_trend_location_picker_model(
        &tab.trend_locations,
        &tab.location_filter_query,
        active_woeid,
    );

    Frame::NONE
        .inner_margin(Margin::symmetric(16, 6))
        .show(ui, |ui| {
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_color))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(14, 10))
                .show(ui, |ui| {
                    ui.set_min_width((ui.available_width() - 2.0).max(200.0));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        ui.horizontal(|ui| {
                            let mut q = tab.location_filter_query.clone();
                            let resp = ui.add_sized(
                                [260.0, 26.0],
                                TextEdit::singleline(&mut q)
                                    .id(Id::unique(("x_egui_trend_loc_filter", tab_id)))
                                    .hint_text("Search country, city, or WOEID…"),
                            );
                            if resp.changed() {
                                emit(XMessage::SetTrendLocationFilter { tab_id, query: q });
                            }
                            if resp.lost_focus()
                                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                            {
                                emit(XMessage::SubmitTrendLocationFilter(tab_id));
                            }
                            ui.label(
                                RichText::new(&picker.summary_text)
                                    .size((12.0 * scale).round())
                                    .color(p.text_muted),
                            );
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                            for chip in &picker.chips {
                                if scry_egui::ui_toolbar_toggle_button(
                                    ui,
                                    &chip.label,
                                    chip.is_active,
                                    p,
                                )
                                .clicked()
                                {
                                    emit(XMessage::SelectTrendLocation {
                                        tab_id,
                                        woeid: chip.woeid,
                                    });
                                }
                            }
                        });
                    });
                });
        });
}

impl PluginView<XCore> for XEguiView {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        core: &XCore,
        tab_id: TabId,
        route: &XRoute,
        snap: PluginSnapshot<'_, XRoute, XTabSession, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(XMessage),
    ) {
        let p = ctx.palette;
        let scale = scry_core::post_font_scale(ctx.post_font_size);
        let tab_opt = snap.tab(tab_id);
        let mode = tab_opt
            .map(XTabSession::display_mode)
            .unwrap_or(core.settings.default_conversation_mode);

        let mut toolbar_pills: Vec<String> = Vec::new();
        if let Some(tab) = tab_opt {
            if let Some(th) = tab.thread() {
                let total_posts =
                    th.ancestors.len() + usize::from(th.focal_post.is_some()) + th.replies.len();
                toolbar_pills.push(format!("{total_posts} posts"));
            } else if let Some(tl) = tab.timeline() {
                if !tl.trends.is_empty() && tl.posts.is_empty() {
                    toolbar_pills.push(format!("{} trends", tl.trends.len()));
                } else {
                    toolbar_pills.push(format!("{} posts", tl.posts.len()));
                }
            }
            if let Some(refreshed_lbl) = scry_runtime::format_last_refreshed_pill(
                tab.last_refreshed_unix,
                ctx.timestamp_display_mode,
            )
            {
                toolbar_pills.push(refreshed_lbl);
            }
        }
        let route_title = format!("𝕏 {}", route.default_title());
        let toolbar_pill_refs: Vec<&str> = toolbar_pills.iter().map(String::as_str).collect();
        let manual_wave = tab_opt.map_or_else(
            scry_core::RefreshWave::default,
            XTabSession::effective_manual_refresh_wave,
        );
        if scry_egui::ui_responsive_toolbar_titled_with_refresh(
            ui,
            ("x_egui_toolbar", ("x_route_toolbar", tab_id)),
            &route_title,
            &toolbar_pill_refs,
            manual_wave,
            &p,
            |ui, _record_w| {
                match route {
                    XRoute::ConversationThread { .. } => {
                        if let Some(action) = scry_egui::ui_archive_toolbar_controls(
                            ui,
                            tab_opt.map(|t| t.archive_state).unwrap_or_default(),
                            snap.is_tab_private(tab_id),
                            tab_opt.is_some_and(|t| t.has_missing_full_media()),
                            &p,
                        ) {
                            match action {
                                scry_egui::ArchiveToolbarAction::ToggleArchive => {
                                    emit(XMessage::TogglePinThread(tab_id));
                                }
                                scry_egui::ArchiveToolbarAction::ArchiveFullMedia => {
                                    emit(XMessage::ArchiveThreadFullMedia(tab_id));
                                }
                            }
                        }
                        let threaded_active = mode == ConversationDisplayMode::ThreadedTree;
                        if scry_egui::icons::egui_toolbar_icon_toggle_button(
                            ui,
                            scry_core::IconId::Sitemap,
                            "Nested",
                            threaded_active,
                            &p,
                        )
                        .clicked()
                            && !threaded_active
                        {
                            emit(XMessage::ToggleConversationMode(tab_id));
                        }
                        let flat_active = mode == ConversationDisplayMode::FlatChronological;
                        if scry_egui::icons::egui_toolbar_icon_toggle_button(
                            ui,
                            scry_core::IconId::Clock,
                            "Flat",
                            flat_active,
                            &p,
                        )
                        .clicked()
                            && !flat_active
                        {
                            emit(XMessage::ToggleConversationMode(tab_id));
                        }
                        let hide_pre_op = core.settings.hide_posts_before_op;
                        if scry_egui::icons::egui_toolbar_icon_toggle_button(
                            ui,
                            scry_core::IconId::EyeSlash,
                            "Pre-OP",
                            hide_pre_op,
                            &p,
                        )
                        .clicked()
                        {
                            emit(XMessage::ToggleHidePostsBeforeOp(!hide_pre_op));
                        }
                    }
                    XRoute::HomeTimeline { mode: hmode } => {
                        let fl_active = *hmode == HomeTimelineMode::Following;
                        if scry_egui::ui_toolbar_toggle_button(ui, "Following", fl_active, &p)
                            .clicked()
                            && !fl_active
                        {
                            emit(XMessage::SwitchHomeMode {
                                tab_id,
                                mode: HomeTimelineMode::Following,
                            });
                        }
                        let fy_active = *hmode == HomeTimelineMode::ForYou;
                        if scry_egui::ui_toolbar_toggle_button(ui, "For You", fy_active, &p)
                            .clicked()
                            && !fy_active
                        {
                            emit(XMessage::SwitchHomeMode {
                                tab_id,
                                mode: HomeTimelineMode::ForYou,
                            });
                        }
                    }
                    XRoute::UserProfile { tab: ptab, .. } => {
                        for (t_val, lbl) in [
                            (UserProfileTab::Posts, "Posts"),
                            (UserProfileTab::Replies, "Replies"),
                            (UserProfileTab::Media, "Media"),
                        ] {
                            let active = *ptab == t_val;
                            if scry_egui::ui_toolbar_toggle_button(ui, lbl, active, &p).clicked()
                                && !active
                            {
                                emit(XMessage::SwitchUserProfileTab {
                                    tab_id,
                                    tab: t_val,
                                });
                            }
                        }
                    }
                    XRoute::Search { tab: stab, .. } => {
                        for (s_val, lbl) in [
                            (SearchTab::Top, "Top"),
                            (SearchTab::Latest, "Latest"),
                            (SearchTab::Media, "Media"),
                        ] {
                            let active = *stab == s_val;
                            if scry_egui::ui_toolbar_toggle_button(ui, lbl, active, &p).clicked()
                                && !active
                            {
                                emit(XMessage::SwitchSearchTab {
                                    tab_id,
                                    tab: s_val,
                                });
                            }
                        }
                    }
                    XRoute::Trends { woeid, explore_tab } => {
                        let reg_active = explore_tab.is_none();
                        if reg_active {
                            let loc_name = tab_opt
                                .and_then(|t| {
                                    t.timeline()
                                        .and_then(|tl| tl.resolved_location_name.clone())
                                        .or_else(|| {
                                            t.trend_locations
                                                .iter()
                                                .find(|l| l.woeid == *woeid)
                                                .map(|l| l.name.clone())
                                        })
                                })
                                .unwrap_or_else(|| {
                                    if *woeid == 1 {
                                        "Worldwide".to_string()
                                    } else {
                                        format!("WOEID {woeid}")
                                    }
                                });
                            let picker_open = tab_opt.is_some_and(|t| t.location_picker_open);
                            if scry_egui::icons::egui_toolbar_icon_toggle_button(
                                ui,
                                scry_core::IconId::Globe,
                                &format!("Location: {loc_name}"),
                                picker_open,
                                &p,
                            )
                            .clicked()
                            {
                                emit(XMessage::ToggleTrendLocationPicker(tab_id));
                            }
                        }
                        if scry_egui::icons::egui_toolbar_icon_toggle_button(
                            ui,
                            scry_core::IconId::Thumbtack,
                            "Regional",
                            reg_active,
                            &p,
                        )
                        .clicked()
                            && !reg_active
                        {
                            emit(XMessage::SwitchExploreCategory {
                                tab_id,
                                category: None,
                            });
                        }
                        for cat in ExploreCategory::ALL {
                            let active = *explore_tab == Some(cat);
                            if scry_egui::ui_toolbar_toggle_button(ui, cat.label(), active, &p)
                                .clicked()
                                && !active
                            {
                                emit(XMessage::SwitchExploreCategory {
                                    tab_id,
                                    category: Some(cat),
                                });
                            }
                        }
                    }
                    XRoute::Bookmarks | XRoute::List { .. } => {}
                }

                if route.supports_catalog_view() {
                    let is_cat = tab_opt.is_some_and(|t| {
                        t.effective_listing_view_mode(route, &core.settings)
                            == scry_core::ListingViewMode::Catalog
                    });
                    if scry_egui::icons::egui_toolbar_icon_toggle_button(
                        ui,
                        scry_core::IconId::WindowRestore,
                        "Catalog",
                        is_cat,
                        &p,
                    )
                    .clicked()
                    {
                        emit(XMessage::ToggleListingViewMode(tab_id));
                    }
                }

                if !matches!(route, XRoute::Trends { explore_tab: None, .. }) {
                    let hr = tab_opt.is_some_and(XTabSession::hide_reposts);
                    if scry_egui::icons::egui_toolbar_icon_toggle_button(
                        ui,
                        scry_core::IconId::Retweet,
                        "Hide Reposts",
                        hr,
                        &p,
                    )
                    .clicked()
                    {
                        emit(XMessage::ToggleHideReposts(tab_id));
                    }
                    let mo = tab_opt.is_some_and(XTabSession::media_only);
                    if scry_egui::icons::egui_toolbar_icon_toggle_button(
                        ui,
                        scry_core::IconId::Image,
                        "Media Only",
                        mo,
                        &p,
                    )
                    .clicked()
                    {
                        emit(XMessage::ToggleMediaOnly(tab_id));
                    }
                }

                if tab_opt.is_some_and(XTabSession::has_more_focal_posts) {
                    let loading_more = tab_opt
                        .is_some_and(|t| t.loading_more || !t.expanding_cursors.is_empty());
                    let more_icon = if loading_more {
                        scry_core::IconId::Spinner
                    } else {
                        scry_core::IconId::Download
                    };
                    let more_lbl = if loading_more { "More…" } else { "More" };
                    if scry_egui::icons::egui_toolbar_icon_toggle_button(
                        ui,
                        more_icon,
                        more_lbl,
                        loading_more,
                        &p,
                    )
                    .clicked()
                        && !loading_more
                    {
                        emit(XMessage::LoadMoreFocal(tab_id));
                    }
                }

                if let Some(tab) = tab_opt
                    && (tab.stream.selected_count() > 0 || tab.stream.is_selected_only())
                {
                    let sel_n = tab.stream.selected_count();
                    if scry_egui::icons::egui_toolbar_icon_toggle_button(
                        ui,
                        scry_core::IconId::Check,
                        &format!("Selected ({sel_n})"),
                        tab.stream.is_selected_only(),
                        &p,
                    )
                    .clicked()
                    {
                        emit(XMessage::ToggleSelectedOnly(tab_id));
                    }
                    if scry_egui::icons::egui_toolbar_icon_label_button(
                        ui,
                        scry_core::IconId::Xmark,
                        "Clear",
                        &p,
                    )
                    .clicked()
                    {
                        emit(XMessage::ClearPostSelection(tab_id));
                    }
                }

                let auto_on = tab_opt.is_some_and(|t| t.auto_refresh);
                if scry_egui::icons::egui_toolbar_icon_toggle_button(
                    ui,
                    scry_core::IconId::RotateRight,
                    "Auto",
                    auto_on,
                    &p,
                )
                .clicked()
                {
                    emit(XMessage::ToggleAutoRefresh(tab_id));
                }

                let compose_open = snap.is_panel_open(X_COMPOSER_PANEL_KEY);
                if scry_egui::icons::egui_toolbar_icon_toggle_button(
                    ui,
                    scry_core::IconId::Pen,
                    "Compose",
                    compose_open,
                    &p,
                )
                .clicked()
                {
                    emit(XMessage::ToggleComposerPanel);
                }
            },
        ) {
            emit(XMessage::RefreshTab(tab_id));
        }

        if let Some(tab) = tab_opt
            && matches!(route, XRoute::UserProfile { .. })
            && let Some(ref prof) = tab.user_profile
        {
            let rich_cache = self.ensure_rich_cache(tab_id, ctx.is_private);
            render_egui_user_profile_header(
                ui,
                tab_id,
                prof,
                tab,
                &rich_cache,
                scale,
                &p,
                emit,
            );
        }

        if let Some(tab) = tab_opt
            && let XRoute::Trends {
                woeid,
                explore_tab: None,
            } = route
            && tab.location_picker_open
        {
            render_egui_trend_location_picker(ui, tab_id, *woeid, tab, scale, &p, emit);
        }

        let is_catalog = tab_opt.is_some_and(|t| {
            t.effective_listing_view_mode(route, &core.settings)
                == scry_core::ListingViewMode::Catalog
        });
        self.render_egui_stream_surface(ui, core, tab_id, tab_opt, is_catalog, snap, ctx, emit);
    }

    fn supports_custom_container_view(&self, _core: &XCore) -> bool {
        true
    }

    fn ui_container(
        &mut self,
        ui: &mut egui::Ui,
        core: &XCore,
        container_id: TabId,
        descendants: &[(TabId, XRoute)],
        snap: PluginSnapshot<'_, XRoute, XTabSession, MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(XMessage),
    ) -> bool {
        let p = ctx.palette;
        let tab_opt = snap.tab(container_id);

        let container_pill = tab_opt
            .and_then(XTabSession::timeline)
            .map(|tl| format!("{} posts", tl.posts.len()));
        let container_pills: Vec<&str> = container_pill.as_deref().into_iter().collect();
        let container_title = format!("𝕏 Merged Stream ({} tabs)", descendants.len());
        let manual_wave = tab_opt.map_or_else(
            scry_core::RefreshWave::default,
            XTabSession::effective_manual_refresh_wave,
        );
        if scry_egui::ui_responsive_toolbar_titled_with_refresh(
            ui,
            ("x_egui_toolbar", ("x_container_toolbar", container_id)),
            &container_title,
            &container_pills,
            manual_wave,
            &p,
            |ui, _record_w| {
                let hr = tab_opt.is_some_and(XTabSession::hide_reposts);
                if scry_egui::icons::egui_toolbar_icon_toggle_button(
                    ui,
                    scry_core::IconId::Retweet,
                    "Hide Reposts",
                    hr,
                    &p,
                )
                .clicked()
                {
                    emit(XMessage::ToggleHideReposts(container_id));
                }
                let mo = tab_opt.is_some_and(XTabSession::media_only);
                if scry_egui::icons::egui_toolbar_icon_toggle_button(
                    ui,
                    scry_core::IconId::Image,
                    "Media Only",
                    mo,
                    &p,
                )
                .clicked()
                {
                    emit(XMessage::ToggleMediaOnly(container_id));
                }
                if let Some(tab) = tab_opt
                    && (tab.stream.selected_count() > 0 || tab.stream.is_selected_only())
                {
                    let sel_n = tab.stream.selected_count();
                    if scry_egui::icons::egui_toolbar_icon_toggle_button(
                        ui,
                        scry_core::IconId::Check,
                        &format!("Selected ({sel_n})"),
                        tab.stream.is_selected_only(),
                        &p,
                    )
                    .clicked()
                    {
                        emit(XMessage::ToggleSelectedOnly(container_id));
                    }
                    if scry_egui::icons::egui_toolbar_icon_label_button(
                        ui,
                        scry_core::IconId::Xmark,
                        "Clear",
                        &p,
                    )
                    .clicked()
                    {
                        emit(XMessage::ClearPostSelection(container_id));
                    }
                }

                let bg_wave = tab_opt.map_or_else(
                    scry_core::RefreshWave::default,
                    XTabSession::effective_background_refresh_wave,
                );
                let auto_on = tab_opt.is_some_and(|t| t.auto_refresh);
                if scry_egui::icons::egui_toolbar_icon_toggle_button(
                    ui,
                    scry_core::IconId::RotateRight,
                    &bg_wave.auto_button_label("Auto"),
                    auto_on || bg_wave.is_active(),
                    &p,
                )
                .clicked()
                {
                    emit(XMessage::ToggleAutoRefresh(container_id));
                }
                let compose_open = snap.is_panel_open(X_COMPOSER_PANEL_KEY);
                if scry_egui::icons::egui_toolbar_icon_toggle_button(
                    ui,
                    scry_core::IconId::Pen,
                    "Compose",
                    compose_open,
                    &p,
                )
                .clicked()
                {
                    emit(XMessage::ToggleComposerPanel);
                }
            },
        ) {
            emit(XMessage::RefreshTab(container_id));
        }

        self.render_egui_stream_surface(
            ui,
            core,
            container_id,
            tab_opt,
            false,
            snap,
            ctx,
            emit,
        );
        true
    }

    fn panel_meta(
        &self,
        core: &XCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'_, XRoute, XTabSession, MediaStore>,
    ) -> Option<EguiPanelMeta> {
        composer_panel_meta(core, panel_key, target_tab, snap)
    }

    fn ui_panel(
        &mut self,
        ui: &mut egui::Ui,
        core: &XCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'_, XRoute, XTabSession, MediaStore>,
        palette: &AppPalette,
        _is_detached: bool,
        emit: &mut dyn FnMut(XMessage),
    ) -> Option<EguiPanelMeta> {
        ui_composer_panel(ui, core, panel_key, target_tab, snap, palette, emit)
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(Arc::new(|payload, private_bytes| {
            let job = payload
                .downcast_ref::<XScreenshotJob>()
                .ok_or_else(|| "Invalid XScreenshotJob payload".to_string())?;
            render_x_screenshot_job(job, private_bytes)
        }))
    }

    fn on_focus_target(&mut self, target: &FocusTarget, ctx: &egui::Context) {
        apply_egui_composer_focus(target, ctx);
    }

    fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        let is_priv = self.tabs.is_private(intent.tab_id);
        let entry = self.tabs.get_or_default(intent.tab_id, is_priv);
        if !matches!(intent.op, scry_runtime::ScrollOp::ScrollBy(_)) {
            entry.stream.suppress_core_focus_clamp();
        }
        entry.stream.queue_scroll_intent(intent);
        entry.catalog_scroll.push_op(intent.op.clone());
    }

    fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        if let Some(entry) = self.tabs.get_mut(tab_id) {
            entry.projection = None;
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

/// Renders a toolkit-free [`XScreenshotJob`] to a chrome-free PNG offscreen via `scry-egui`'s
/// `wgpu` offscreen rasterizer.
pub fn render_x_screenshot_job(
    job: &XScreenshotJob,
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    if job.captured_items.is_empty() {
        return Err("No X stream cards to capture".to_string());
    }
    let palette = job.effective_theme.to_palette();
    let media_store = MediaStore::with_shared_private_bytes(private_bytes.clone());
    let tab = &job.tab_state;
    let timestamp_display_mode = TimestampDisplayMode::SystemTime;
    let scale = job.font_scale.clamp(0.5, 3.0);
    let (by_id, backlinks_map) =
        build_tab_reply_index_filtered(tab, job.settings.hide_posts_before_op);

    let rcx = EguiXCardRenderCtx {
        tab_id: job.tab_id,
        settings: &job.settings,
        tab,
        store: &media_store,
        is_private: job.is_private,
        scale,
        timestamp_display_mode,
        palette: &palette,
        by_id: &by_id,
        backlinks_map: &backlinks_map,
        own_author_ids: &job.own_author_ids,
        rich_cache: None,
        search_hl: None,
        hint_mode: None,
        for_screenshot: true,
    };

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
                    for (idx, item) in job.captured_items.iter().enumerate() {
                        let mut spec = build_stream_item_card_spec_with_index(
                            item,
                            tab,
                            &job.settings,
                            scale,
                            false,
                            timestamp_display_mode,
                            &by_id,
                            &backlinks_map,
                            &job.own_author_ids,
                            job.is_private,
                            &|mid| {
                                tab.media_origs
                                    .get(mid)
                                    .is_some_and(|fk| media_store.is_media_available(fk.clone()))
                            },
                        );
                        if matches!(item, XStreamItem::Post { .. }) && !spec.header_items.is_empty()
                        {
                            spec.header_items.remove(0);
                        }
                        let item_key = item.stream_key();

                        match item {
                            XStreamItem::Trend { trend } => {
                                let _ = render_egui_trend_card(
                                    ui, &rcx, idx, item_key, &spec, false, false, trend, None,
                                );
                            }
                            XStreamItem::Post {
                                post,
                                depth,
                                is_focal,
                                is_ancestor,
                            } => {
                                let _ = render_egui_post_card(
                                    ui,
                                    &rcx,
                                    idx,
                                    item_key,
                                    &spec,
                                    false,
                                    false,
                                    0,
                                    0.0,
                                    post,
                                    *depth,
                                    *is_focal,
                                    *is_ancestor,
                                    None,
                                    None,
                                    None,
                                    None,
                                );
                            }
                            _ => {}
                        }
                    }
                });
            });
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn post_font_size_changes_egui_filter_hash() {
        let core = XCore::new();
        let tab = XTabSession::default();
        let h_13 = XEguiView::compute_filter_hash(&core, &tab, TimestampDisplayMode::SystemTime, 13);
        let h_20 = XEguiView::compute_filter_hash(&core, &tab, TimestampDisplayMode::SystemTime, 20);
        assert_ne!(
            h_13, h_20,
            "Changing post_font_size from 13 to 20 must invalidate egui filter_hash"
        );
    }
}
