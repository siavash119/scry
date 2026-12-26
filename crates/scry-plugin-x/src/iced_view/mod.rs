pub mod composer;

use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use scry_core::{
    CardWidthMode, MIN_NESTED_CARD_WIDTH_PX, NESTED_CARD_RAIL_INDENT_PX,
    NESTED_CARD_RAIL_OVERHEAD_PX, NestedCardWidthTree, PluginTabStore, TabId,
    TimestampDisplayMode, child_nested_avail_width, clamp_stream_item_key,
    nested_card_rail_overhead, resolve_nested_tree_outer_widths,
};
use scry_iced::{
    AppPalette, AuthRecoveryBanner, CardMediaGrid, CardMediaGridTile, DockablePanelContent,
    IntoRegisteredPlugin, KeyedVirtualColumn, MeasuredLayoutCache, MediaCache,
    OffscreenScreenshotRenderer, PageLayout, PluginInputRole, PluginSnapshot, PluginStateRef,
    PluginView, PluginViewContext, PluginViewUpdateResult, RegisteredPluginBundle,
    RenderedScreenshot, RwLockTabViewCache, SharedPrivateBytes, StreamScrollFilter, UniversalCard,
    VIRTUAL_STREAM_CARD_SPACING, ViewEvent, VirtualSliceMountSpec, build_iced_rich_text_spans,
    compute_stream_geometry_key, compute_universal_card_geometry,
    execute_scroll_intents_with_scroll_prefs, link_yielding_click_area,
    mount_virtual_stream_slice, render_rich_text_spans, resolve_stream_card_width,
    should_emit_stream_scroll, stream_media_tile_id, text_input_style,
    toolbar_toggle_button_style, universal_card_nested_rail,
};
use scry_plugin_sdk::{CompiledTextMatcher, PluginUpdateContext, ScrollIntent};
use iced::widget::{
    Id, Space, button, column, container, image, rich_text, row, scrollable, span, text,
    text_editor, text_input,
};
use iced::{Alignment, Element, Length, Padding, Task, Widget};

use crate::core::card_spec::{
    build_nested_node_card_spec, build_stream_item_card_spec_with_index, card_padding_for_depth,
    attachment_tile_kind, format_compact_count, format_poll_option_line, format_x_post_timestamp,
    is_renderable_inline_orig_key,
    unloaded_reply_count_for_post,
};
use crate::core::nested_replies::{
    ProjectedXNestedNode, XReplyBacklink, project_x_nested_replies,
};
use crate::core::{
    X_COMPOSER_PANEL_KEY, XCore, XMessage, XScreenshotJob, XStreamProjection, XTabSession,
};
use crate::model::post::{
    XNestedPath, XPoll, XPost, XRichLink, XStreamItem, XSubKey, build_x_rich_spans,
};
use crate::model::route::XRoute;
use crate::model::timeline::{
    XUserProfile,
};

use self::composer::{
    X_COMPOSER_BODY_INPUT_ID, XIcedComposerBuffers, render_iced_inline_confirmations,
    render_iced_post_footer, view_composer_panel,
};

#[derive(Debug, Clone)]
pub enum XIcedViewMsg {
    SyncViewport {
        tab_id: TabId,
        scroll_y: f32,
        viewport_width: f32,
        viewport_height: f32,
        content_height: f32,
    },
    FocusItem {
        tab_id: TabId,
        index: usize,
    },
    ComposerEditorAction {
        is_private: bool,
        action: text_editor::Action,
    },
}

fn x_scroller_id(tab_id: TabId) -> Id {
    Id::from(format!("x_stream_scroller_{tab_id}"))
}

pub fn x_card_id(tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!(
        "x_card_{}_{}",
        tab_id,
        clamp_stream_item_key(item_key)
    ))
}

pub fn x_card_body_id(tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!(
        "x_card_body_{}_{}",
        tab_id,
        clamp_stream_item_key(item_key)
    ))
}

fn x_nested_card_id(tab_id: TabId, path_slice: &[u64]) -> Id {
    let mut s = format!("x_nested_card_{tab_id}");
    for &id in path_slice {
        s.push('_');
        s.push_str(&id.to_string());
    }
    Id::from(s)
}

fn x_nested_body_id(tab_id: TabId, path_slice: &[u64]) -> Id {
    let mut s = format!("x_nested_body_{tab_id}");
    for &id in path_slice {
        s.push('_');
        s.push_str(&id.to_string());
    }
    Id::from(s)
}

pub fn x_quoted_card_id(tab_id: TabId, origin_status_id: u64, quoted_id: u64) -> Id {
    Id::from(format!("x_quoted_card_{tab_id}_{origin_status_id}_{quoted_id}"))
}

pub fn x_nested_media_tile_id(tab_id: TabId, path_slice: &[u64], tile_idx: usize) -> Id {
    let mut s = format!("x_nested_media_{tab_id}");
    for &id in path_slice {
        s.push('_');
        s.push_str(&id.to_string());
    }
    s.push('_');
    s.push_str(&tile_idx.to_string());
    Id::from(s)
}

fn x_nested_media_tile_zoom_id(tab_id: TabId, path_slice: &[u64], tile_idx: usize) -> Id {
    let mut s = format!("x_nested_media_zoom_{tab_id}");
    for &id in path_slice {
        s.push('_');
        s.push_str(&id.to_string());
    }
    s.push('_');
    s.push_str(&tile_idx.to_string());
    Id::from(s)
}

fn x_nested_media_tile_hscroll_id(tab_id: TabId, path_slice: &[u64], tile_idx: usize) -> Id {
    let mut s = format!("x_nested_media_hscroll_{tab_id}");
    for &id in path_slice {
        s.push('_');
        s.push_str(&id.to_string());
    }
    s.push('_');
    s.push_str(&tile_idx.to_string());
    Id::from(s)
}

#[derive(Debug, Default)]
pub struct XIcedView {
    layout_caches: RwLockTabViewCache<Arc<RwLock<MeasuredLayoutCache>>>,
    composer_buffers: XIcedComposerBuffers,
    scroll_prefs: scry_core::ScrollPrefs,
    hover_channel: scry_iced::QuoteHoverChannel,
}

impl XIcedView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has_stashed_tab(&self, tab_id: TabId) -> bool {
        self.layout_caches.has_stashed(tab_id)
    }

    pub fn has_live_tab(&self, tab_id: TabId) -> bool {
        self.layout_caches.has_live(tab_id)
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

    fn resolve_projection(core: &XCore, tab: &XTabSession) -> XStreamProjection {
        tab.projection(&core.settings)
    }

    #[allow(clippy::too_many_arguments)]
    fn render_stream_surface<'a>(
        &'a self,
        core: &'a XCore,
        tab_id: TabId,
        tab_opt: Option<&'a XTabSession>,
        is_catalog: bool,
        snap: PluginSnapshot<'a, XRoute, XTabSession>,
        ctx: PluginViewContext<'a>,
        toolbar_el: Element<'a, ViewEvent<XMessage, XIcedViewMsg>>,
        mut outer_col: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>>,
    ) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
        let p = ctx.palette;
        let scale = scry_core::post_font_scale(ctx.post_font_size);

        if let Some(tab) = tab_opt
            && let Some(ref recovery) = tab.auth_recovery
        {
            let is_priv = snap.is_tab_private(tab_id);
            let active_src = core.cookie_store.shared().cookie_import_source();
            let src_opts = core.cookie_store.shared().available_import_sources();
            let banner = AuthRecoveryBanner::new(recovery, &p)
                .scope(format!("x_tab_{tab_id}"))
                .font_scale(scale)
                .import_source(&active_src, &src_opts)
                .on_action(move |action| {
                    ViewEvent::Core(XMessage::AuthRecovery {
                        tab_id: Some(tab_id),
                        is_private: is_priv,
                        action,
                    })
                })
                .into_element();
            outer_col.push(
                container(banner)
                    .padding(Padding {
                        top: 12.0,
                        right: 16.0,
                        bottom: 4.0,
                        left: 16.0,
                    })
                    .width(Length::Fill)
                    .boxed(),
            );
        }

        let Some(tab) = tab_opt else {
            outer_col.push(
                container(text("Loading…").size(14).color(p.text_muted))
                    .padding(24)
                    .boxed(),
            );
            return PageLayout::view(
                toolbar_el,
                column(outer_col).height(Length::Fill).boxed(),
                &p,
            );
        };

        let XStreamProjection {
            items,
            by_id: by_id_rc,
            backlinks: backlinks_rc,
            ..
        } = Self::resolve_projection(core, tab);
        if items.is_empty() {
            let status_msg = if tab.loading {
                "Loading conversation…"
            } else if let Some(ref err) = tab.error_message {
                err.as_str()
            } else if tab.has_loaded_content() {
                "No posts match the active filters."
            } else {
                "No posts available for this route yet."
            };
            outer_col.push(
                container(text(status_msg.to_string()).size(14).color(p.text_muted))
                    .padding(24)
                    .boxed(),
            );
            return PageLayout::view(
                toolbar_el,
                column(outer_col).height(Length::Fill).boxed(),
                &p,
            );
        }

        let active_highlight_q = if let Some(s) = ctx.search {
            (s.highlight_enabled && !s.query.trim().is_empty()).then_some(s.query.trim())
        } else {
            (tab.search_highlight_enabled && !tab.search_query.trim().is_empty())
                .then_some(tab.search_query.trim())
        };
        let search_matcher = active_highlight_q.map(CompiledTextMatcher::compile_search);
        let match_set: HashSet<usize> = if let Some(hl_q) = active_highlight_q {
            core.matching_indices_for_tab(tab, hl_q).into_iter().collect()
        } else {
            HashSet::new()
        };

        let focused_idx = tab.stream.focused_idx.min(items.len() - 1);
        let width_mode = core.settings.card_width_mode;
        let max_card_width = core.settings.max_card_width as f32;
        let timestamp_display_mode = ctx.timestamp_display_mode;
        let state_hash = Self::compute_state_hash_with_search(
            core,
            tab,
            active_highlight_q,
            timestamp_display_mode,
            ctx.post_font_size,
        );
        let vp_w = tab.stream.viewport_width.max(320.0);
        let vp_h = tab.stream.viewport_height.max(240.0);
        let media_cache = snap.media;
        let is_priv = ctx.is_private;
        let measured_cache = self.layout_cache_for_tab(tab_id, is_priv);

        if is_catalog {
            let mut tiles: Vec<scry_core::CatalogTileSpec> = Vec::new();
            let mut tile_meta: Vec<(u64, String)> = Vec::new();
            let mut focused_tile_idx: Option<usize> = None;
            let mut load_more_state: Option<(bool, bool)> = None;
            for (idx, it) in items.iter().enumerate() {
                match it {
                    XStreamItem::Post { post, .. } => {
                        let is_focused = idx == focused_idx;
                        if is_focused {
                            focused_tile_idx = Some(tiles.len());
                        }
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
                            tile.thumbnail_dims = media_cache.resolve_full_dimensions(k.clone());
                        }
                        tiles.push(tile);
                        tile_meta.push((post.status_id, post.author.handle.clone()));
                    }
                    XStreamItem::LoadMoreTimeline { .. } => {
                        let is_focused = idx == focused_idx;
                        if is_focused {
                            focused_tile_idx = Some(tiles.len());
                        }
                        load_more_state = Some((tab.loading_more, is_focused));
                    }
                    _ => {}
                }
            }
            let metrics = scry_core::compute_catalog_card_metrics(scale);
            let layout_mode = core.settings.gallery_layout_mode;
            let avail_inner_w = (vp_w - 2.0 * scry_core::GRID_VIEWPORT_PADDING)
                .max(metrics.outer_width);
            let load_more_tile = load_more_state.map(|(loading, is_focused)| {
                scry_iced::catalog::CatalogLoadMoreTile {
                    label: if loading {
                        "Loading more…".to_string()
                    } else {
                        "Load More Posts".to_string()
                    },
                    loading,
                    is_focused,
                    on_press: (!loading).then_some(ViewEvent::Core(
                        XMessage::LoadNextTimelinePage(tab_id),
                    )),
                }
            });
            let load_more_h = metrics.thumb_box.min(120.0);
            let total_grid_items = tiles.len() + usize::from(load_more_tile.is_some());
            let grid_layout = scry_core::UniformGridLayout::from_item_heights(
                total_grid_items,
                avail_inner_w,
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
            let cat_geom_key = compute_stream_geometry_key(
                vp_w,
                vp_h,
                scale,
                width_mode,
                max_card_width,
                state_hash ^ 0xCA7A_1060 ^ ((layout_mode as u64) << 4),
                false,
            );
            let tile_meta_rc = Arc::new(tile_meta);
            let tile_meta_mid = Arc::clone(&tile_meta_rc);
            let cmd_held = ctx.modifiers.command();
            let stream_el = scry_iced::catalog::view_catalog_grid(
                scry_iced::catalog::CatalogGridViewSpec {
                    layout: &grid_layout,
                    metrics,
                    layout_mode,
                    stream: &tab.stream,
                    cache: &measured_cache,
                    geometry_key: cat_geom_key,
                    scroller_id: x_scroller_id(tab_id),
                    autoscroll_scope_key: tab_id,
                    viewport_height: vp_h,
                    focused_item_idx: focused_tile_idx,
                    smooth_wheel_scrolling: self.scroll_prefs.smooth_wheel,
                    header: None,
                    footer: None,
                    load_more: load_more_tile,
                    hint_mode: ctx.hint_mode,
                },
                &tiles,
                media_cache,
                &p,
                move |_, item_key| x_card_id(tab_id, item_key),
                move |idx, _| {
                    let (status_id, handle) = tile_meta_rc
                        .get(idx)
                        .cloned()
                        .unwrap_or_default();
                    ViewEvent::Core(XMessage::OpenConversationThread {
                        tab_id,
                        status_id,
                        author_hint: Some(handle),
                        background: cmd_held,
                    })
                },
                move |idx, _| {
                    let (status_id, handle) = tile_meta_mid.get(idx)?.clone();
                    Some(ViewEvent::Core(XMessage::OpenConversationThread {
                        tab_id,
                        status_id,
                        author_hint: Some(handle),
                        background: true,
                    }))
                },
                move |vp| {
                    ViewEvent::View(XIcedViewMsg::SyncViewport {
                        tab_id,
                        scroll_y: vp.absolute_offset().y,
                        viewport_width: vp.bounds.width,
                        viewport_height: vp.bounds.height,
                        content_height: vp.content.height,
                    })
                },
            );
            if !outer_col.is_empty() {
                outer_col.push(Space::new().height(Length::Fixed(2.0)).boxed());
            }
            let banner_slot = column(outer_col).width(Length::Fill).boxed();
            return PageLayout::view(
                toolbar_el,
                column![banner_slot, stream_el]
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .boxed(),
                &p,
            );
        }

        let stream_padding: Padding = 16.0.into();
        let h_stream_pad = (stream_padding.left + stream_padding.right).max(0.0);
        let geometry_key = compute_stream_geometry_key(
            vp_w,
            vp_h,
            scale,
            width_mode,
            max_card_width,
            state_hash,
            false,
        );
        let mut own_ids = HashSet::new();
        if let Some(twid) = core.cookie_store.logged_in_twid(is_priv) {
            own_ids.insert(twid);
        }
        let own_ids_rc = Arc::new(own_ids);
        let match_rc = Arc::new(match_set);

        let build_spec = |idx: usize| {
            let is_hit = match_rc.contains(&idx);
            build_stream_item_card_spec_with_index(
                &items[idx],
                tab,
                &core.settings,
                scale,
                is_hit,
                timestamp_display_mode,
                &by_id_rc,
                &backlinks_rc,
                &own_ids_rc,
                is_priv,
                &|mid| {
                    tab.media_origs
                        .get(mid)
                        .is_some_and(|fk| media_cache.store().is_media_available(fk.clone()))
                },
            )
        };

        let hint_active = ctx.hint_mode.is_some_and(|hm| hm.active);
        let mut col = KeyedVirtualColumn::new(Arc::clone(&measured_cache), geometry_key)
            .spacing(VIRTUAL_STREAM_CARD_SPACING)
            .padding(stream_padding)
            .cache_item_layouts(!hint_active);

        let _ = mount_virtual_stream_slice(
            &mut col,
            VirtualSliceMountSpec {
                stream: &tab.stream,
                cache: &measured_cache,
                geometry_key,
                len: items.len(),
                focused_vis_idx: Some(focused_idx),
                spacing: VIRTUAL_STREAM_CARD_SPACING,
                unvirtualized: false,
                skip_premeasure_below_threshold: false,
                viewport_height_override: None,
            },
            |idx| items[idx].stream_key(),
            |idx, exact| {
                let spec = build_spec(idx);
                let eff_max_w = if width_mode == CardWidthMode::Tight && spec.has_expanded_media() {
                    0.0
                } else {
                    max_card_width
                };
                let (_, outer_w, outer_h) = compute_universal_card_geometry(
                    &spec,
                    width_mode,
                    eff_max_w,
                    vp_w,
                    vp_h,
                    h_stream_pad,
                    exact,
                );
                (outer_w, outer_h)
            },
            |idx, cached_exact| {
                let spec_for_w = build_spec(idx);
                let eff_max_w =
                    if width_mode == CardWidthMode::Tight && spec_for_w.has_expanded_media() {
                        0.0
                    } else {
                        max_card_width
                    };
                let (width_len, outer_w) = resolve_stream_card_width(
                    width_mode,
                    eff_max_w,
                    vp_w,
                    vp_h,
                    h_stream_pad,
                    cached_exact,
                    || spec_for_w,
                );
                let item = &items[idx];
                let item_key = item.stream_key();
                let is_focused = idx == focused_idx;
                let is_matched = match_rc.contains(&idx);

                match item {
                    XStreamItem::CollapsedFilterStub {
                        post,
                        matched_rule_label,
                        depth,
                    } => {
                        let pad = card_padding_for_depth(*depth);
                        let stub = scry_iced::CollapsedCardStubSpec::new(
                            format!("post by @{}", post.author.handle),
                            Some(std::borrow::Cow::Borrowed(matched_rule_label.as_str())),
                        );
                        UniversalCard::new(idx, &p)
                            .id(x_card_id(tab_id, item_key))
                            .body_id(x_card_body_id(tab_id, item_key))
                            .width(width_len)
                            .padding(Padding {
                                top: 6.0,
                                right: pad.right,
                                bottom: 6.0,
                                left: pad.left,
                            })
                            .font_scale(scale)
                            .focused(is_focused)
                            .matched(is_matched)
                            .pointer_cursor(true)
                            .modifiers(ctx.modifiers)
                            .selectable(
                                tab.stream.is_card_selected(post.status_id),
                                ViewEvent::Core(XMessage::TogglePostSelection {
                                    tab_id,
                                    status_id: post.status_id,
                                }),
                            )
                            .collapsed_stub(
                                stub,
                                ViewEvent::Core(XMessage::ToggleFilterStubExpanded {
                                    tab_id,
                                    status_id: post.status_id,
                                }),
                            )
                            .into_element()
                    }
                    XStreamItem::ShowMoreReplies { cursor_item } => {
                        let is_expanding = tab.expanding_cursors.contains(&cursor_item.cursor);
                        let (icon_id, lbl) = if is_expanding {
                            (scry_core::IconId::Spinner, "Loading replies…".to_string())
                        } else {
                            (scry_core::IconId::Comment, cursor_item.label.clone())
                        };
                        let pad = card_padding_for_depth(cursor_item.depth);
                        UniversalCard::new(idx, &p)
                            .id(x_card_id(tab_id, item_key))
                            .body_id(x_card_body_id(tab_id, item_key))
                            .width(width_len)
                            .padding(Padding {
                                top: pad.top,
                                right: pad.right,
                                bottom: pad.bottom,
                                left: pad.left,
                            })
                            .font_scale(scale)
                            .focused(is_focused)
                            .pointer_cursor(true)
                            .push_header_item(scry_iced::icons::icon_label(
                                icon_id,
                                (12.0 * scale).round(),
                                p.accent,
                                lbl,
                                (13.0 * scale).round(),
                                p.accent,
                            ))
                            .on_press(ViewEvent::Core(XMessage::ExpandReplyCursor {
                                tab_id,
                                cursor: cursor_item.cursor.clone(),
                            }))
                            .into_element()
                    }
                    XStreamItem::Trend { trend } => {
                        let rcx = IcedXCardRenderCtx {
                            tab_id,
                            settings: &core.settings,
                            tab,
                            view_ctx: &ctx,
                            media_cache,
                            search_matcher: search_matcher.as_ref(),
                            by_id: &by_id_rc,
                            backlinks_map: &backlinks_rc,
                            own_author_ids: &own_ids_rc,
                            scale,
                            palette: &p,
                            for_screenshot: false,
                            hover_channel: None,
                        };
                        render_iced_trend_card(
                            &rcx,
                            idx,
                            item_key,
                            width_len,
                            is_focused,
                            is_matched,
                            trend,
                        )
                    }
                    XStreamItem::LoadMoreTimeline { .. } => {
                        let (icon_id, lbl) = if tab.loading_more {
                            (scry_core::IconId::Spinner, "Loading more posts…")
                        } else {
                            (scry_core::IconId::Download, "Load more posts")
                        };
                        let pad = card_padding_for_depth(0);
                        UniversalCard::new(idx, &p)
                            .id(x_card_id(tab_id, item_key))
                            .body_id(x_card_body_id(tab_id, item_key))
                            .width(width_len)
                            .padding(Padding {
                                top: pad.top,
                                right: pad.right,
                                bottom: pad.bottom,
                                left: pad.left,
                            })
                            .font_scale(scale)
                            .focused(is_focused)
                            .pointer_cursor(true)
                            .push_header_item(scry_iced::icons::icon_label(
                                icon_id,
                                (12.0 * scale).round(),
                                p.accent,
                                lbl,
                                (13.0 * scale).round(),
                                p.accent,
                            ))
                            .on_press(ViewEvent::Core(XMessage::LoadNextTimelinePage(tab_id)))
                            .into_element()
                    }
                    XStreamItem::Post {
                        post,
                        depth,
                        is_focal,
                        is_ancestor,
                    } => {
                        // Always pass the persistent `hover_channel` so `quote_hover_target` never
                        // flips card widget tags in `Tree::diff` when toggling `HintMode` or
                        // `quote_hover_preview`. `QuoteHoverPreviewOverlay::diff` clears
                        // `channel.active_key` whenever `!overlay_enabled`.
                        let rcx = IcedXCardRenderCtx {
                            tab_id,
                            settings: &core.settings,
                            tab,
                            view_ctx: &ctx,
                            media_cache,
                            search_matcher: search_matcher.as_ref(),
                            by_id: &by_id_rc,
                            backlinks_map: &backlinks_rc,
                            own_author_ids: &own_ids_rc,
                            scale,
                            palette: &p,
                            for_screenshot: false,
                            hover_channel: Some(&self.hover_channel),
                        };
                        render_iced_post_card(
                            &rcx,
                            idx,
                            item_key,
                            width_len,
                            outer_w,
                            is_focused,
                            is_matched,
                            post,
                            *depth,
                            *is_focal,
                            *is_ancestor,
                        )
                    }
                }
            },
        );

        let scroll_filter = StreamScrollFilter::from_stream(&tab.stream);
        let stream_el = scry_iced::scroll_ops::autoscroll_scrollable_keyed(
            tab_id,
            scrollable(col.into_element())
                .id(x_scroller_id(tab_id))
                .smooth_scroll(self.scroll_prefs.smooth_wheel)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |vp| {
                    should_emit_stream_scroll(scroll_filter, vp).then_some(ViewEvent::View(
                        XIcedViewMsg::SyncViewport {
                            tab_id,
                            scroll_y: vp.viewport.absolute_offset().y,
                            viewport_width: vp.viewport.bounds.width,
                            viewport_height: vp.viewport.bounds.height,
                            content_height: vp.viewport.content.height,
                        },
                    ))
                }),
        );

        // Always keep `stream_el` at a fixed child index (`1`) inside a `Column` so adding or
        // removing status/error banners in `outer_col` never alters `stream_el`'s widget path in
        // Iced's `Tree::diff` (preserving `scrollable` offset across banner toggles).
        if !outer_col.is_empty() {
            outer_col.push(Space::new().height(Length::Fixed(2.0)).boxed());
        }
        let banner_slot = column(outer_col).width(Length::Fill).boxed();
        let page_el = PageLayout::view(
            toolbar_el,
            column![banner_slot, stream_el]
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed(),
            &p,
        );
        let overlay_enabled = ctx.quote_hover_preview && ctx.hint_mode.is_none();
        let by_id_hover = Arc::clone(&by_id_rc);
        let own_ids_hover = Arc::clone(&own_ids_rc);
        let ts_mode = ctx.timestamp_display_mode;
        // Always keep `QuoteHoverPreviewOverlay` mounted at the root so toggling modals,
        // `HintMode`, or `quote_hover_preview` never flips the root widget tag in `Tree::diff`.
        scry_iced::QuoteHoverPreviewOverlay::new(
            page_el,
            self.hover_channel.clone(),
            tab_id,
            overlay_enabled,
            p,
            scale,
            Some(media_cache),
            move |key| {
                let sid = crate::core::nested_replies::parse_x_quote_hover_key(key)?;
                if let Some(post) = by_id_hover.get(&sid) {
                    let rest_id = post.author.rest_id.trim();
                    let is_you = !rest_id.is_empty() && own_ids_hover.contains(rest_id);
                    let thumb_key = post
                        .media
                        .first()
                        .and_then(|m| tab.media_thumbs.get(&m.media_id));
                    Some(crate::core::nested_replies::build_x_quote_hover_preview_card(
                        post, is_you, thumb_key, ts_mode,
                    ))
                } else {
                    Some(scry_core::QuoteHoverPreviewCard::unavailable(format!(
                        "Post #{sid} — not loaded"
                    )))
                }
            },
        )
        .boxed()
    }

    fn compute_state_hash_with_search(
        core: &XCore,
        tab: &XTabSession,
        active_highlight_query: Option<&str>,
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
        core.settings.show_community_notes.hash(&mut h);
        tab.stream.layout_geometry_hash().hash(&mut h);
        tab.media_origs.len().hash(&mut h);
        // NOTE: Do NOT hash `tab.media_thumbs.len()` here — incoming thumbnails must never wipe
        // `MeasuredLayoutCache` during `j`/`k` scrolling (catalog tiles hash `t.thumbnail` per row).
        tab.user_profile.is_some().hash(&mut h);
        tab.trend_locations.len().hash(&mut h);
        tab.pending_repost_confirm.hash(&mut h);
        tab.pending_delete_confirm.hash(&mut h);
        tab.loading_inline_threads.len().hash(&mut h);
        tab.downloading_player_posts.len().hash(&mut h);
        active_highlight_query.hash(&mut h);
        timestamp_display_mode.hash(&mut h);
        post_font_size.hash(&mut h);
        h.finish()
    }
}

impl IntoRegisteredPlugin for XCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, XIcedView::new())
    }
}

pub type XRichBodyLink = XRichLink;

/// Builds syntax-highlighted [`iced::widget::text::Span`] fragments for an X post body, coloring
/// `@handle` mentions, `#hashtags`, and inline `http(s)://` URLs in `palette.accent` while keeping
/// surrounding prose in `palette.text_primary`.
pub fn build_x_highlighted_spans<'a>(
    raw_text: &str,
    p: &AppPalette,
    interactive_links: bool,
) -> Vec<iced::widget::text::Span<'a, XRichBodyLink>> {
    let spans = build_x_rich_spans(raw_text, &[]);
    build_iced_rich_text_spans(&spans, p.text_primary, p, interactive_links)
}

fn dispatch_iced_x_link(
    tab_id: TabId,
    lnk: XRichLink,
) -> ViewEvent<XMessage, XIcedViewMsg> {
    match lnk {
        XRichLink::Mention(handle) => ViewEvent::Core(XMessage::ActivateMention { tab_id, handle }),
        XRichLink::Hashtag(tag) => ViewEvent::Core(XMessage::ActivateHashtag { tab_id, tag }),
        XRichLink::Url(url) => ViewEvent::Core(XMessage::OpenOutboundUrl { tab_id, url }),
    }
}

fn render_iced_static_reply_to<'a>(
    reply_handle: &str,
    font_sz: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    rich_text([
        span("↩ Replying to ").color(p.text_muted),
        span(format!("@{reply_handle}")).color(p.accent),
    ])
    .on_link_click(iced::never)
    .size(font_sz)
    .wrapping(iced::widget::text::Wrapping::WordOrGlyph)
    .boxed()
}

#[allow(clippy::too_many_arguments)]
fn render_clickable_body_hinted<'a>(
    tab_id: TabId,
    raw_text: &str,
    search_matcher: Option<&CompiledTextMatcher>,
    scale: f32,
    p: &AppPalette,
    for_screenshot: bool,
    hint_mode: Option<&scry_core::HintModeState>,
    hint_status_id: Option<u64>,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let font_sz = (13.5 * scale).round();
    let match_ranges = search_matcher
        .map(|m| m.find_ranges(raw_text))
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
    render_rich_text_spans(
        &spans,
        font_sz,
        p.text_primary,
        p,
        true,
        for_screenshot,
        move |lnk| dispatch_iced_x_link(tab_id, lnk),
    )
}

fn render_clickable_body<'a>(
    tab_id: TabId,
    raw_text: &str,
    search_matcher: Option<&CompiledTextMatcher>,
    scale: f32,
    p: &AppPalette,
    for_screenshot: bool,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    render_clickable_body_hinted(
        tab_id,
        raw_text,
        search_matcher,
        scale,
        p,
        for_screenshot,
        None,
        None,
    )
}

fn render_poll_element<'a>(
    poll: &XPoll,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let total = poll.total_votes();
    let mut rows: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = Vec::new();
    for opt in &poll.options {
        let line = format_poll_option_line(&opt.label, opt.votes, total);
        rows.push(
            container(
                text(line)
                    .size((12.0 * scale).round())
                    .color(p.text_primary),
            )
            .padding([5, 10])
            .width(Length::Fill)
            .style(move |_t| iced::widget::container::Style {
                background: Some(p_copy.bg_input.into()),
                border: iced::Border {
                    color: p_copy.border_subtle,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed(),
        );
    }
    let status_lbl = if poll.counts_are_final {
        format!("Final results · {} votes", format_compact_count(total))
    } else {
        format!("Poll · {} votes", format_compact_count(total))
    };
    let status_sz = (11.0 * scale).round();
    rows.push(scry_iced::icons::icon_label(
        scry_core::IconId::ChartColumn,
        status_sz,
        p.text_muted,
        status_lbl,
        status_sz,
        p.text_muted,
    ));
    column(rows).spacing(4).width(Length::Fill).boxed()
}

fn render_iced_author_name<'a>(
    name: &str,
    verified: bool,
    protected: bool,
    size: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let badge = if verified {
        Some(scry_core::IconId::Check)
    } else if protected {
        Some(scry_core::IconId::Lock)
    } else {
        None
    };
    if let Some(badge) = badge {
        row![
            text(name.to_string()).size(size).color(p.text_primary),
            scry_iced::icons::icon(badge, (size - 2.0).max(9.0), p.text_primary),
        ]
        .spacing(4)
        .align_y(Alignment::Center)
        .boxed()
    } else {
        text(name.to_string())
            .size(size)
            .color(p.text_primary)
            .boxed()
    }
}

fn render_iced_reply_action_pill<'a>(
    icon_id: scry_core::IconId,
    label: String,
    rest_bg: iced::Color,
    h_pad: u16,
    scale: f32,
    p: &AppPalette,
    on_press: ViewEvent<XMessage, XIcedViewMsg>,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let sz = (11.0 * scale).round();
    button(
        row![
            scry_iced::icons::hover_icon(icon_id, sz, p_copy.accent, p_copy.accent_hover),
            text(label)
                .size(sz)
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding([2, h_pad])
    .style(move |_theme, status| {
        let hov = matches!(status, iced::widget::button::Status::Hovered);
        iced::widget::button::Style {
            background: Some(if hov { p_copy.bg_card_hover } else { rest_bg }.into()),
            text_color: if hov {
                p_copy.accent_hover
            } else {
                p_copy.accent
            },
            border: iced::Border {
                color: if hov {
                    p_copy.accent
                } else {
                    p_copy.border_subtle
                },
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        }
    })
    .on_press(on_press)
    .boxed()
}

#[allow(clippy::too_many_arguments)]
fn render_iced_reply_to_chip<'a>(
    tab_id: TabId,
    parent_path: XNestedPath,
    parent_status_id: u64,
    reply_handle: &str,
    is_open: bool,
    is_alt_card: bool,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let rest_bg = if is_alt_card {
        p_copy.bg_card
    } else {
        p_copy.bg_card_alt
    };
    let lbl = if is_open {
        format!("↩ @{reply_handle} ▾")
    } else {
        format!("↩ Replying to @{reply_handle}")
    };
    button(text(lbl).size((11.0 * scale).round()))
        .padding([2, 6])
        .style(move |_theme, status| {
            let hov = matches!(status, iced::widget::button::Status::Hovered);
            iced::widget::button::Style {
                background: Some(if hov { p_copy.bg_card_hover } else { rest_bg }.into()),
                text_color: if is_open || hov {
                    p_copy.accent
                } else {
                    p_copy.text_secondary
                },
                border: iced::Border {
                    color: if is_open || hov {
                        p_copy.accent
                    } else {
                        p_copy.border_subtle
                    },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .on_press(ViewEvent::Core(XMessage::ToggleNestedTarget {
            tab_id,
            parent_path,
            target_status_id: parent_status_id,
        }))
        .boxed()
}

#[allow(clippy::too_many_arguments)]
fn render_iced_reply_pills_row<'a>(
    tab_id: TabId,
    parent_path: XNestedPath,
    backlinks: &[XReplyBacklink],
    unloaded_replies: u64,
    tab: &XTabSession,
    is_alt_card: bool,
    scale: f32,
    p: &AppPalette,
    hover_channel: Option<&scry_iced::QuoteHoverChannel>,
) -> Option<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> {
    let p_copy = *p;
    let rest_bg = if is_alt_card {
        p_copy.bg_card
    } else {
        p_copy.bg_card_alt
    };
    if backlinks.is_empty() {
        if unloaded_replies == 0 {
            return None;
        }
        let is_fetching = tab.loading_inline_threads.contains(&parent_path.leaf_id());
        let (chip_icon, lbl) = if is_fetching {
            (scry_core::IconId::Spinner, "Loading replies…".to_string())
        } else {
            (
                scry_core::IconId::Comment,
                format!("Show {} replies", format_compact_count(unloaded_replies)),
            )
        };
        return Some(render_iced_reply_action_pill(
            chip_icon,
            lbl,
            rest_bg,
            7,
            scale,
            p,
            ViewEvent::Core(XMessage::LoadMoreForPost {
                tab_id,
                status_id: parent_path.leaf_id(),
                parent_path: Some(parent_path),
            }),
        ));
    }

    let mut pills: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> =
        Vec::with_capacity(backlinks.len() + 2);
    pills.push(
        text("Replies:")
            .size((11.0 * scale).round())
            .color(p.text_muted)
            .boxed(),
    );
    let immediate_parent_sid = parent_path.immediate_parent_id();
    for bl in backlinks {
        let is_open = tab.is_nested_open(parent_path, bl.status_id);
        let is_parent_ref = immediate_parent_sid == Some(bl.status_id);
        let icon = if bl.is_quote { "❝" } else { "↪" };
        let lbl = format!("{icon} @{}", bl.author_handle);
        let target_sid = bl.status_id;
        let mut lbl_widget = text(lbl)
            .size((11.0 * scale).round())
            .wrapping(iced::widget::text::Wrapping::None);
        if is_parent_ref {
            lbl_widget = lbl_widget.font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            });
        }
        let pill_btn = button(lbl_widget)
        .padding([2, 6])
        .style(move |_theme, status| {
            let hov = matches!(status, iced::widget::button::Status::Hovered);
            iced::widget::button::Style {
                background: Some(if hov { p_copy.bg_card_hover } else { rest_bg }.into()),
                text_color: if is_open || hov || is_parent_ref {
                    p_copy.accent
                } else {
                    p_copy.text_secondary
                },
                border: iced::Border {
                    color: if is_open || hov {
                        p_copy.accent
                    } else {
                        p_copy.border_subtle
                    },
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .on_press(ViewEvent::Core(XMessage::ToggleNestedTarget {
            tab_id,
            parent_path,
            target_status_id: target_sid,
        }))
        .boxed();
        let pill_el = if let Some(ch) = hover_channel {
            scry_iced::quote_hover_trigger(
                pill_btn,
                crate::core::nested_replies::x_quote_hover_key(target_sid),
                ch.clone(),
            )
        } else {
            pill_btn
        };
        pills.push(pill_el);
    }
    if unloaded_replies > 0 {
        let leaf_sid = parent_path.leaf_id();
        let is_fetching = tab.loading_inline_threads.contains(&leaf_sid);
        let (more_icon, more_lbl) = if is_fetching {
            (scry_core::IconId::Spinner, "Loading…".to_string())
        } else {
            (
                scry_core::IconId::ChevronDown,
                format!("+{} more", format_compact_count(unloaded_replies)),
            )
        };
        pills.push(render_iced_reply_action_pill(
            more_icon,
            more_lbl,
            rest_bg,
            6,
            scale,
            p,
            ViewEvent::Core(XMessage::LoadMoreForPost {
                tab_id,
                status_id: leaf_sid,
                parent_path: Some(parent_path),
            }),
        ));
    }
    Some(
        row(pills)
            .spacing(6)
            .align_y(Alignment::Center)
            .wrap()
            .boxed(),
    )
}

struct IcedXCardRenderCtx<'a> {
    tab_id: TabId,
    settings: &'a crate::model::settings::XSettings,
    tab: &'a XTabSession,
    view_ctx: &'a PluginViewContext<'a>,
    media_cache: &'a MediaCache,
    search_matcher: Option<&'a CompiledTextMatcher>,
    by_id: &'a HashMap<u64, XPost>,
    backlinks_map: &'a HashMap<u64, Vec<XReplyBacklink>>,
    own_author_ids: &'a HashSet<String>,
    scale: f32,
    palette: &'a AppPalette,
    for_screenshot: bool,
    hover_channel: Option<&'a scry_iced::QuoteHoverChannel>,
}

impl IcedXCardRenderCtx<'_> {
    fn is_own_post(&self, post: &XPost) -> bool {
        let rest_id = post.author.rest_id.trim();
        !rest_id.is_empty() && self.own_author_ids.contains(rest_id)
    }
}

fn render_iced_trend_card<'a>(
    rcx: &IcedXCardRenderCtx<'_>,
    idx: usize,
    item_key: u64,
    width_len: Length,
    is_focused: bool,
    is_matched: bool,
    trend: &crate::model::timeline::XTrendItem,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let spec = crate::core::page_spec::project_x_trend_stream_card(
        rcx.tab_id,
        item_key,
        trend,
        is_focused,
        rcx.tab.stream.is_card_selected(item_key),
        is_matched,
        rcx.settings.card_width_mode,
        rcx.settings.max_card_width,
        rcx.for_screenshot,
    );
    let outer_w_override = match width_len {
        Length::Fixed(w) => Some(w),
        _ => None,
    };
    let overrides = scry_iced::StandardIcedCardOverrides {
        card_id: (!rcx.for_screenshot).then(|| x_card_id(rcx.tab_id, item_key)),
        outer_width_override: outer_w_override,
        ..Default::default()
    };
    let media_ctx = scry_iced::StandardIcedMediaCtx::from_plugin_ctx(rcx.media_cache, rcx.view_ctx);
    scry_iced::render_standard_standalone_card(
        &spec,
        idx,
        "x",
        rcx.tab_id,
        outer_w_override.unwrap_or(rcx.settings.max_card_width as f32),
        0.0,
        rcx.scale,
        rcx.for_screenshot,
        rcx.palette,
        rcx.view_ctx.hint_mode,
        Some(media_ctx),
        None,
        &overrides,
    )
    .map(ViewEvent::Core)
    .boxed()
}

fn x_status_pill<'a, M: 'a>(
    label: &'static str,
    scale: f32,
    bg: iced::Color,
    border: iced::Color,
    fg: iced::Color,
) -> Element<'a, M> {
    container(text(label).size((11.0 * scale).round()).color(fg))
        .padding([2, 6])
        .style(move |_theme| iced::widget::container::Style {
            background: Some(bg.into()),
            text_color: Some(fg),
            border: iced::Border {
                color: border,
                width: 1.0,
                radius: 4.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

#[allow(clippy::too_many_arguments)]
fn render_iced_author_handle_link<'a>(
    tab_id: TabId,
    handle: &str,
    size: f32,
    hint_badge: Option<scry_core::HintBadgeView<'_>>,
    modifiers: iced::keyboard::Modifiers,
    for_screenshot: bool,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let raw_clean = handle.trim().trim_start_matches('@');
    let display = format!("@{raw_clean}");
    let Some(clean) = (!for_screenshot)
        .then(|| crate::core::normalize_x_handle(handle))
        .flatten()
    else {
        return text(display).size(size).color(p.text_secondary).boxed();
    };
    let p_copy = *p;
    let primary_msg = if modifiers.control() || modifiers.command() {
        XMessage::ActivateMentionBackground {
            tab_id,
            handle: clean.to_string(),
        }
    } else {
        XMessage::ActivateMention {
            tab_id,
            handle: clean.to_string(),
        }
    };
    let bg_msg = XMessage::ActivateMentionBackground {
        tab_id,
        handle: clean.to_string(),
    };
    let btn = button(
        text(display)
            .size(size)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding(0)
    .style(move |_theme, status| {
        let hov = matches!(
            status,
            iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed
        );
        iced::widget::button::Style {
            background: None,
            text_color: if hov {
                p_copy.accent
            } else {
                p_copy.text_secondary
            },
            border: iced::Border::default(),
            ..Default::default()
        }
    })
    .on_press(ViewEvent::Core(primary_msg));

    let link_el: Element<'a, ViewEvent<XMessage, XIcedViewMsg>> =
        iced::widget::mouse_area(btn)
            .on_middle_press(ViewEvent::Core(bg_msg))
            .interaction(iced::mouse::Interaction::Pointer)
            .boxed();

    if let Some(badge) = hint_badge {
        row![scry_iced::hint_mode::view_hint_badge(badge, p), link_el]
            .spacing(4)
            .align_y(Alignment::Center)
            .boxed()
    } else {
        link_el
    }
}

#[allow(clippy::too_many_arguments)]
fn render_iced_post_card<'a>(
    rcx: &IcedXCardRenderCtx<'_>,
    idx: usize,
    item_key: u64,
    width_len: Length,
    outer_w: f32,
    is_focused: bool,
    is_matched: bool,
    post: &XPost,
    depth: u8,
    is_focal: bool,
    is_ancestor: bool,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p = rcx.palette;
    let scale = rcx.scale;
    let tab_id = rcx.tab_id;
    let tab = rcx.tab;
    let pad = card_padding_for_depth(depth);
    let inner_w = (outer_w - pad.left - pad.right - 4.0).max(160.0);

    let mut card = UniversalCard::new(idx, p)
        .width(width_len)
        .padding(Padding {
            top: pad.top,
            right: pad.right,
            bottom: pad.bottom,
            left: pad.left,
        })
        .font_scale(scale)
        .for_screenshot(rcx.for_screenshot);

    if !rcx.for_screenshot {
        let is_expanded_stub = tab.stream.is_filter_stub_expanded(post.status_id);
        card = card
            .id(x_card_id(tab_id, item_key))
            .body_id(x_card_body_id(tab_id, item_key))
            .focused(is_focused)
            .matched(is_matched)
            .modifiers(rcx.view_ctx.modifiers)
            .selectable(
                tab.stream.is_card_selected(post.status_id),
                ViewEvent::Core(XMessage::TogglePostSelection {
                    tab_id,
                    status_id: post.status_id,
                }),
            )
            .expanded_filter_stub_maybe(is_expanded_stub.then(|| {
                ViewEvent::Core(XMessage::ToggleFilterStubExpanded {
                    tab_id,
                    status_id: post.status_id,
                })
            }))
            .on_press(ViewEvent::View(XIcedViewMsg::FocusItem {
                tab_id,
                index: idx,
            }));
    }

    if is_focal {
        card = card.semantic_border(Some((p.accent_green, 1.5)));
    }

    let author_hint = (!rcx.for_screenshot)
        .then(|| {
            rcx.view_ctx
                .hint_mode
                .and_then(|hm| hm.badge_for(&crate::core::author_hint_id(post.status_id)))
        })
        .flatten();
    card = card
        .push_header_item(render_iced_author_name(
            &post.author.name,
            post.author.verified,
            post.author.protected,
            (13.5 * scale).round(),
            p,
        ))
        .push_header_item(render_iced_author_handle_link(
            tab_id,
            &post.author.handle,
            (12.5 * scale).round(),
            author_hint,
            rcx.view_ctx.modifiers,
            rcx.for_screenshot,
            p,
        ));

    let ts_display = format_x_post_timestamp(post, rcx.view_ctx.timestamp_display_mode);
    if !ts_display.is_empty() {
        card = card.push_header_item(
            text(ts_display)
                .size((11.5 * scale).round())
                .color(p.text_muted)
                .boxed(),
        );
    }
    if is_focal {
        card = card.push_header_item(x_status_pill(
            "Focal Post",
            scale,
            p.bg_input,
            p.accent_green,
            p.accent_green,
        ));
    } else if is_ancestor {
        card = card.push_header_item(x_status_pill(
            "Ancestor",
            scale,
            p.bg_input,
            p.border_subtle,
            p.text_secondary,
        ));
    }
    if post.is_note_tweet {
        card = card.push_header_item(x_status_pill(
            "Long-Form",
            scale,
            p.bg_input,
            p.accent,
            p.accent,
        ));
    }
    if post.deleted {
        card = card.push_header_item(x_status_pill(
            "Deleted",
            scale,
            p.bg_input,
            p.danger,
            p.danger,
        ));
    }

    if let Some(ref reposter) = post.reposted_by {
        let repost_sz = (11.5 * scale).round();
        let reposter_hint = (!rcx.for_screenshot)
            .then(|| {
                rcx.view_ctx
                    .hint_mode
                    .and_then(|hm| hm.badge_for(&crate::core::reposter_hint_id(post.status_id)))
            })
            .flatten();
        card = card.push_sub_header(
            row![
                scry_iced::icons::icon(scry_core::IconId::Retweet, repost_sz, p.text_secondary),
                text(format!("Reposted by {}", reposter.name))
                    .size(repost_sz)
                    .color(p.text_secondary),
                render_iced_author_handle_link(
                    tab_id,
                    &reposter.handle,
                    repost_sz,
                    reposter_hint,
                    rcx.view_ctx.modifiers,
                    rcx.for_screenshot,
                    p,
                ),
            ]
            .spacing(5)
            .align_y(Alignment::Center)
            .boxed(),
        );
    }
    if let Some(ref r_handle) = post.in_reply_to_handle {
        let root_path = XNestedPath::root(post.status_id);
        if !rcx.for_screenshot
            && let Some(parent_sid) = post.in_reply_to_status_id
        {
            let is_parent_open = tab.is_nested_open(root_path, parent_sid);
            card = card.push_sub_header(render_iced_reply_to_chip(
                tab_id,
                root_path,
                parent_sid,
                r_handle,
                is_parent_open,
                !idx.is_multiple_of(2),
                scale,
                p,
            ));
        } else {
            card = card.push_sub_header(render_iced_static_reply_to(
                r_handle,
                (11.5 * scale).round(),
                p,
            ));
        }
    }

    let root_path = XNestedPath::root(post.status_id);
    let backlinks = rcx
        .backlinks_map
        .get(&post.status_id)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let (unloaded_replies, _) = unloaded_reply_count_for_post(post, backlinks, tab);
    if let Some(pills_el) = render_iced_reply_pills_row(
        tab_id,
        root_path,
        backlinks,
        unloaded_replies,
        tab,
        !idx.is_multiple_of(2),
        scale,
        p,
        rcx.hover_channel,
    ) {
        card = card.pills_row(pills_el);
    }

    if !post.text.is_empty() {
        card = card.body(render_clickable_body_hinted(
            tab_id,
            &post.text,
            rcx.search_matcher,
            scale,
            p,
            rcx.for_screenshot,
            rcx.view_ctx.hint_mode,
            Some(post.status_id),
        ));
    }

    if !post.media.is_empty() {
        let media_count = post.media.len().min(4);
        let active_tile = tab.active_tile_for_root_post(post.status_id, media_count);
        let max_exp_h = if rcx.for_screenshot {
            560.0
        } else {
            (rcx.view_ctx.window_size.height - 140.0).max(560.0)
        };
        let mut grid = CardMediaGrid::for_item(post.status_id)
            .layout_bounds(inner_w, max_exp_h)
            .after_body(true)
            .for_screenshot(rcx.for_screenshot)
            .view_context(rcx.view_ctx);
        for (t_idx, att) in post.media.iter().take(4).enumerate() {
            let tile_u8 = t_idx as u8;
            let sub = XSubKey::MediaTile(tile_u8);
            let exp = tab.stream.media_expansion_mode(post.status_id, Some(&sub));
            let blurred = post.possibly_sensitive
                && rcx.settings.blur_sensitive_media
                && !tab.stream.is_sensitive_revealed(post.status_id, Some(&sub));
            let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
            let tk = tab.media_thumbs.get(&att.media_id).cloned();
            let fk = tab
                .media_origs
                .get(&att.media_id)
                .filter(|k| is_renderable_inline_orig_key(k))
                .cloned();

            let mut tile = CardMediaGridTile::for_item_tile(post.status_id, t_idx)
                .thumbnail_maybe(tk)
                .full_media_maybe(fk)
                .thumbnail_dims(dims)
                .natural_dims(dims)
                .kind(attachment_tile_kind(att))
                .expansion_mode(exp)
                .sensitive_blurred(blurred);
            if !rcx.for_screenshot {
                let is_sub = is_focused
                    && (tab.stream.sub_focus == Some(sub)
                        || (media_count >= 2 && usize::from(active_tile) == t_idx));
                tile = tile
                    .sub_focused(is_sub)
                    .on_press(ViewEvent::Core(XMessage::ActivateMediaTile {
                        tab_id,
                        status_id: post.status_id,
                        tile_idx: tile_u8,
                    }))
                    .on_toggle_zoom(ViewEvent::Core(XMessage::ToggleMediaZoom {
                        tab_id,
                        status_id: post.status_id,
                        tile_idx: tile_u8,
                    }))
                    .on_reveal_sensitive(ViewEvent::Core(XMessage::RevealSensitiveTile {
                        tab_id,
                        status_id: post.status_id,
                        tile_idx: tile_u8,
                    }));
            }
            grid = grid.push_tile(tile);
        }
        card = card.card_media_grid(grid.build(rcx.media_cache, p));
    }

    if rcx.settings.show_community_notes
        && let Some(ref note) = post.community_note
    {
        card = card.push_extra_child(render_iced_community_note(
            tab_id,
            note,
            scale,
            rcx.for_screenshot,
            p,
        ));
    }
    if let Some(ref poll) = post.poll {
        card = card.push_extra_child(render_poll_element(poll, scale, p));
    }
    if let Some(ref qp) = post.quoted_post {
        card = card.push_extra_child(render_quoted_post_element(
            rcx,
            post.status_id,
            qp,
            (rcx.settings.card_width_mode == CardWidthMode::Tight).then_some(inner_w),
        ));
    }
    if !rcx.for_screenshot
        && let Some(confirm_bar) = render_iced_inline_confirmations(tab_id, post, tab, scale, p)
    {
        card = card.push_extra_child(confirm_bar);
    }

    let is_own = rcx.is_own_post(post);
    let is_post_pinned = tab.is_archived() || tab.pinned_post_ids.contains(&post.status_id);
    let is_author_filtered =
        crate::core::is_author_handle_filtered(&rcx.settings.filter_rules, &post.author.handle);
    let is_dl_play = !rcx.for_screenshot && tab.downloading_player_posts.contains(&post.status_id);
    let active_media_tile = usize::from(tab.active_tile_for_root_post(post.status_id, post.media.len()));
    card = card.footer(render_iced_post_footer(
        tab_id,
        post,
        active_media_tile,
        is_own,
        rcx.view_ctx.is_private,
        is_post_pinned,
        is_author_filtered,
        is_dl_play,
        rcx.for_screenshot,
        scale,
        p,
    ));

    let nested_nodes =
        project_x_nested_replies(tab, post.status_id, rcx.by_id, rcx.backlinks_map);
    if !nested_nodes.is_empty() {
        let child_avail = child_nested_avail_width(
            outer_w,
            nested_card_rail_overhead(pad, NESTED_CARD_RAIL_INDENT_PX),
        );
        card = card.push_extra_child(render_iced_nested_nodes(rcx, &nested_nodes, child_avail));
    }

    let el = card.into_element();
    if !rcx.for_screenshot
        && let Some(ch) = rcx.hover_channel
    {
        scry_iced::quote_hover_target(
            el,
            crate::core::nested_replies::x_quote_hover_key(post.status_id),
            ch.clone(),
            p,
        )
    } else {
        el
    }
}

fn resolve_iced_nested_tree_widths(
    node: &ProjectedXNestedNode,
    tab: &XTabSession,
    settings: &crate::model::settings::XSettings,
    media_cache: &MediaCache,
    avail_outer_w: f32,
    scale: f32,
    timestamp_display_mode: TimestampDisplayMode,
) -> NestedCardWidthTree {
    resolve_nested_tree_outer_widths(
        node,
        settings.card_width_mode,
        settings.max_card_width as f32,
        avail_outer_w,
        NESTED_CARD_RAIL_OVERHEAD_PX,
        &|n| n.children.as_slice(),
        &|n, eff_max| {
            let nested_spec = build_nested_node_card_spec(
                n,
                tab,
                settings,
                scale,
                timestamp_display_mode,
                &|mid| {
                    tab.media_origs
                        .get(mid)
                        .is_some_and(|fk| media_cache.store().is_media_available(fk.clone()))
                },
            );
            let (_, raw_outer_w, _) = compute_universal_card_geometry(
                &nested_spec,
                CardWidthMode::Tight,
                eff_max,
                eff_max,
                720.0,
                0.0,
                true,
            );
            raw_outer_w
        },
    )
}

fn iced_nested_node_lengths(mode: CardWidthMode, outer_width: f32) -> (Length, Length, f32) {
    let child_inner_w = (outer_width - 26.0).max(MIN_NESTED_CARD_WIDTH_PX);
    if mode == CardWidthMode::Tight {
        (
            Length::Fixed(outer_width),
            Length::Fixed(outer_width + NESTED_CARD_RAIL_INDENT_PX),
            child_inner_w,
        )
    } else {
        (Length::Fill, Length::Fill, child_inner_w)
    }
}

fn render_iced_nested_nodes<'a>(
    rcx: &IcedXCardRenderCtx<'_>,
    nodes: &[ProjectedXNestedNode],
    avail_outer_w: f32,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let widths: Vec<NestedCardWidthTree> = nodes
        .iter()
        .map(|node| {
            resolve_iced_nested_tree_widths(
                node,
                rcx.tab,
                rcx.settings,
                rcx.media_cache,
                avail_outer_w,
                rcx.scale,
                rcx.view_ctx.timestamp_display_mode,
            )
        })
        .collect();
    render_iced_nested_nodes_with_widths(rcx, nodes, &widths)
}

fn render_iced_nested_nodes_with_widths<'a>(
    rcx: &IcedXCardRenderCtx<'_>,
    nodes: &[ProjectedXNestedNode],
    widths: &[NestedCardWidthTree],
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p = rcx.palette;
    let scale = rcx.scale;
    let tab_id = rcx.tab_id;
    let tab = rcx.tab;
    let width_mode = rcx.settings.card_width_mode;
    let for_screenshot = rcx.for_screenshot;
    let mut cards: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> =
        Vec::with_capacity(nodes.len());

    for (node, w_tree) in nodes.iter().zip(widths.iter()) {
        let depth = node.path.depth();
        let (card_w_len, rail_w_len, child_inner_w) =
            iced_nested_node_lengths(width_mode, w_tree.outer_width);
        let bg_color = scry_iced::nested_card_surface(p, depth.is_multiple_of(2));
        let is_sub_focused = !for_screenshot
            && matches!(
                tab.stream.sub_focus,
                Some(XSubKey::NestedPost { path, .. }) if path == node.path
            );
        let make_unnest_btn = || {
            scry_iced::nested_card_close_button(
                (11.0 * scale).round(),
                p,
                ViewEvent::Core(XMessage::UnnestPath {
                    tab_id,
                    path: node.path,
                }),
            )
        };

        let Some(ref post) = node.post else {
            let stub_sz = (12.0 * scale).round();
            let header_el: Element<'_, ViewEvent<XMessage, XIcedViewMsg>> =
                if !for_screenshot && node.is_loading {
                    scry_iced::icons::icon_label(
                        scry_core::IconId::Spinner,
                        stub_sz,
                        p.text_muted,
                        format!("Loading post #{}…", node.status_id),
                        stub_sz,
                        p.text_muted,
                    )
                } else {
                    text(format!("Post #{} unavailable", node.status_id))
                        .size(stub_sz)
                        .color(p.text_muted)
                        .boxed()
                };
            let mut card = UniversalCard::new(depth, p)
                .width(card_w_len)
                .background_override(Some(bg_color))
                .padding(Padding::from([8.0, 12.0]))
                .compact(true)
                .font_scale(scale)
                .for_screenshot(for_screenshot)
                .push_header_item(header_el);
            if !for_screenshot {
                card = card
                    .id(x_nested_card_id(tab_id, node.path.as_slice()))
                    .body_id(x_nested_body_id(tab_id, node.path.as_slice()))
                    .focused(is_sub_focused)
                    .push_right_header_item(make_unnest_btn());
            }
            cards.push(universal_card_nested_rail(
                card.into_element(),
                rail_w_len,
                is_sub_focused,
                for_screenshot,
                p,
            ));
            continue;
        };

        let nested_author_hint = (!for_screenshot)
            .then(|| {
                rcx.view_ctx.hint_mode.and_then(|hm| {
                    hm.badge_for(&crate::core::nested_author_hint_id(node.path.as_slice()))
                })
            })
            .flatten();
        let mut card = UniversalCard::new(depth, p)
            .width(card_w_len)
            .background_override(Some(bg_color))
            .padding(Padding::from([8.0, 12.0]))
            .font_scale(scale)
            .for_screenshot(for_screenshot)
            .push_header_item(render_iced_author_name(
                &post.author.name,
                post.author.verified,
                post.author.protected,
                (13.0 * scale).round(),
                p,
            ))
            .push_header_item(render_iced_author_handle_link(
                tab_id,
                &post.author.handle,
                (12.0 * scale).round(),
                nested_author_hint,
                rcx.view_ctx.modifiers,
                for_screenshot,
                p,
            ));
        if !for_screenshot {
            card = card
                .id(x_nested_card_id(tab_id, node.path.as_slice()))
                .body_id(x_nested_body_id(tab_id, node.path.as_slice()))
                .focused(is_sub_focused)
                .push_right_header_item(make_unnest_btn())
                .on_press(ViewEvent::Core(XMessage::StreamFocusSynced {
                    tab_id,
                    focused_idx: tab.stream.focused_idx,
                    sub_focus: Some(XSubKey::NestedPost {
                        path: node.path,
                        media_tile: None,
                    }),
                    scroll_y: tab.stream.scroll_y,
                }));
        }

        let ts_display = format_x_post_timestamp(post, rcx.view_ctx.timestamp_display_mode);
        if !ts_display.is_empty() {
            card = card.push_header_item(
                text(ts_display)
                    .size((11.0 * scale).round())
                    .color(p.text_muted)
                    .boxed(),
            );
        }
        if post.deleted {
            card = card.push_header_item(x_status_pill(
                "Deleted",
                scale,
                p.bg_input,
                p.danger,
                p.danger,
            ));
        }

        if let Some(ref r_handle) = post.in_reply_to_handle {
            if !for_screenshot
                && let Some(parent_sid) = post.in_reply_to_status_id
                && !node.path.contains(parent_sid)
            {
                let is_open = tab.is_nested_open(node.path, parent_sid);
                card = card.push_sub_header(render_iced_reply_to_chip(
                    tab_id,
                    node.path,
                    parent_sid,
                    r_handle,
                    is_open,
                    !depth.is_multiple_of(2),
                    scale,
                    p,
                ));
            } else {
                card = card.push_sub_header(render_iced_static_reply_to(
                    r_handle,
                    (11.0 * scale).round(),
                    p,
                ));
            }
        }

        if !for_screenshot {
            let (unloaded_replies, _) = unloaded_reply_count_for_post(post, &node.backlinks, tab);
            if let Some(pills_el) = render_iced_reply_pills_row(
                tab_id,
                node.path,
                &node.backlinks,
                unloaded_replies,
                tab,
                !depth.is_multiple_of(2),
                scale,
                p,
                rcx.hover_channel,
            ) {
                card = card.pills_row(pills_el);
            }
        }

        if !post.text.is_empty() {
            card = card.body(render_clickable_body(
                tab_id,
                &post.text,
                rcx.search_matcher,
                scale,
                p,
                for_screenshot,
            ));
        }

        if !post.media.is_empty() {
            let root_id = node.path.root_id();
            let media_count = post.media.len().min(4);
            let focused_media_tile = match tab.stream.sub_focus {
                Some(XSubKey::NestedPost { path, media_tile }) if path == node.path => media_tile,
                _ => None,
            };
            let active_tile =
                tab.active_tile_for_nested_path(node.path, focused_media_tile, media_count);
            let max_exp_h = if rcx.for_screenshot {
                480.0
            } else {
                (rcx.view_ctx.window_size.height - 140.0).max(480.0)
            };
            let mut grid = CardMediaGrid::for_item(post.status_id)
                .layout_bounds(child_inner_w.max(MIN_NESTED_CARD_WIDTH_PX), max_exp_h)
                .after_body(true)
                .for_screenshot(rcx.for_screenshot)
                .view_context(rcx.view_ctx);
            for (t_idx, att) in post.media.iter().take(4).enumerate() {
                let tile_u8 = t_idx as u8;
                let sub = XSubKey::NestedPost {
                    path: node.path,
                    media_tile: Some(tile_u8),
                };
                let exp = tab.stream.media_expansion_mode(root_id, Some(&sub));
                let blurred = post.possibly_sensitive
                    && rcx.settings.blur_sensitive_media
                    && !tab.stream.is_sensitive_revealed(root_id, Some(&sub));
                let dims = att.width.zip(att.height).filter(|&(w, h)| w > 0 && h > 0);
                let tk = tab.media_thumbs.get(&att.media_id).cloned();
                let fk = tab
                    .media_origs
                    .get(&att.media_id)
                    .filter(|k| is_renderable_inline_orig_key(k))
                    .cloned();

                let tile = if for_screenshot {
                    CardMediaGridTile::for_item_tile(post.status_id, t_idx)
                        .thumbnail_maybe(tk)
                        .full_media_maybe(fk)
                        .thumbnail_dims(dims)
                        .natural_dims(dims)
                        .kind(attachment_tile_kind(att))
                        .expansion_mode(exp)
                        .sensitive_blurred(blurred)
                } else {
                    let is_tile_focused = is_sub_focused
                        && (focused_media_tile == Some(tile_u8)
                            || (media_count >= 2 && usize::from(active_tile) == t_idx));
                    CardMediaGridTile::new()
                        .id(x_nested_media_tile_id(tab_id, node.path.as_slice(), t_idx))
                        .zoom_button_id(x_nested_media_tile_zoom_id(
                            tab_id,
                            node.path.as_slice(),
                            t_idx,
                        ))
                        .hscroll_id(x_nested_media_tile_hscroll_id(
                            tab_id,
                            node.path.as_slice(),
                            t_idx,
                        ))
                        .thumbnail_maybe(tk)
                        .full_media_maybe(fk)
                        .thumbnail_dims(dims)
                        .natural_dims(dims)
                        .kind(attachment_tile_kind(att))
                        .expansion_mode(exp)
                        .sensitive_blurred(blurred)
                        .sub_focused(is_tile_focused)
                        .on_press(ViewEvent::Core(XMessage::ActivateNestedMediaTile {
                            tab_id,
                            path: node.path,
                            tile_idx: tile_u8,
                        }))
                        .on_toggle_zoom(ViewEvent::Core(XMessage::ToggleNestedMediaZoom {
                            tab_id,
                            path: node.path,
                            tile_idx: tile_u8,
                        }))
                        .on_reveal_sensitive(ViewEvent::Core(XMessage::RevealNestedSensitiveTile {
                            tab_id,
                            path: node.path,
                            tile_idx: tile_u8,
                        }))
                };
                grid = grid.push_tile(tile);
            }
            card = card.card_media_grid(grid.build(rcx.media_cache, p));
        }

        if rcx.settings.show_community_notes
            && let Some(ref note) = post.community_note
        {
            card = card.push_extra_child(render_iced_community_note(
                tab_id,
                note,
                scale,
                for_screenshot,
                p,
            ));
        }
        if let Some(ref poll) = post.poll {
            card = card.push_extra_child(render_poll_element(poll, scale, p));
        }
        if let Some(ref qp) = post.quoted_post {
            card = card.push_extra_child(render_quoted_post_element(
                rcx,
                post.status_id,
                qp,
                (width_mode == CardWidthMode::Tight).then_some(child_inner_w),
            ));
        }
        if !for_screenshot
            && let Some(confirm_bar) =
                render_iced_inline_confirmations(tab_id, post, tab, scale, p)
        {
            card = card.push_extra_child(confirm_bar);
        }

        let is_own = rcx.is_own_post(post);
        let is_pinned = tab.is_archived() || tab.pinned_post_ids.contains(&post.status_id);
        let is_author_filtered =
            crate::core::is_author_handle_filtered(&rcx.settings.filter_rules, &post.author.handle);
        let is_dl_play = !for_screenshot && tab.downloading_player_posts.contains(&post.status_id);
        let nested_media_tile = match tab.stream.sub_focus {
            Some(XSubKey::NestedPost { path, media_tile }) if path == node.path => media_tile,
            _ => None,
        };
        let active_media_tile = usize::from(tab.active_tile_for_nested_path(
            node.path,
            nested_media_tile,
            post.media.len(),
        ));
        card = card.footer(render_iced_post_footer(
            tab_id,
            post,
            active_media_tile,
            is_own,
            rcx.view_ctx.is_private,
            is_pinned,
            is_author_filtered,
            is_dl_play,
            for_screenshot,
            scale,
            p,
        ));

        if !node.children.is_empty() {
            card = card.push_extra_child(render_iced_nested_nodes_with_widths(
                rcx,
                &node.children,
                &w_tree.children,
            ));
        }

        let nested_el = if !for_screenshot
            && let Some(ch) = rcx.hover_channel
        {
            scry_iced::quote_hover_target(
                card.into_element(),
                crate::core::nested_replies::x_quote_hover_key(post.status_id),
                ch.clone(),
                p,
            )
        } else {
            card.into_element()
        };
        cards.push(universal_card_nested_rail(
            nested_el,
            rail_w_len,
            is_sub_focused,
            for_screenshot,
            p,
        ));
    }

    let container_w = if width_mode == CardWidthMode::Tight {
        Length::Shrink
    } else {
        Length::Fill
    };
    container(column(cards).spacing(6).width(container_w))
        .padding(Padding {
            top: 4.0,
            right: 0.0,
            bottom: 0.0,
            left: 0.0,
        })
        .width(container_w)
        .boxed()
}

fn render_iced_community_note<'a>(
    tab_id: TabId,
    note: &crate::model::post::XCommunityNote,
    scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let hdr_sz = (11.5 * scale).round();
    let heading = if note.subtitle.trim().is_empty() {
        "Readers added context"
    } else {
        note.subtitle.as_str()
    };
    let header = row![
        scry_iced::icons::icon(scry_core::IconId::NoteSticky, hdr_sz, p.accent),
        text(heading.to_string())
            .size(hdr_sz)
            .font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            })
            .color(p.text_secondary),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let body = render_clickable_body(tab_id, &note.text, None, scale * 0.94, p, for_screenshot);
    container(column![header, body].spacing(4).width(Length::Fill))
        .padding([7, 10])
        .width(Length::Fill)
        .style(move |_theme| iced::widget::container::Style {
            background: Some(p_copy.bg_input.into()),
            text_color: Some(p_copy.text_primary),
            border: iced::Border {
                color: p_copy.border_color,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .boxed()
}

fn render_iced_quoted_media_strip<'a>(
    rcx: &IcedXCardRenderCtx<'_>,
    qp: &XPost,
) -> Option<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> {
    if qp.media.is_empty() {
        return None;
    }
    let p = rcx.palette;
    let p_copy = *p;
    let blurred = qp.possibly_sensitive && rcx.settings.blur_sensitive_media;
    let count = qp.media.len().min(4);
    let (tile_w, tile_h) = crate::core::quoted_media_tile_dims(count);
    let placeholder_tile = |content: Element<'a, ViewEvent<XMessage, XIcedViewMsg>>| {
        container(content)
            .width(Length::Fixed(tile_w))
            .height(Length::Fixed(tile_h))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_t| iced::widget::container::Style {
                background: Some(p_copy.bg_input.into()),
                border: iced::Border {
                    color: p_copy.border_subtle,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    };
    let mut tiles: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = Vec::with_capacity(count);
    for att in qp.media.iter().take(4) {
        let is_video = matches!(
            att.kind,
            crate::model::post::XMediaKind::Video | crate::model::post::XMediaKind::Gif
        );
        let tile_el: Element<'a, ViewEvent<XMessage, XIcedViewMsg>> = if blurred {
            placeholder_tile(
                row![
                    scry_iced::icons::icon(scry_core::IconId::EyeSlash, 13.0, p.text_muted),
                    text("Sensitive").size(11.0).color(p.text_muted),
                ]
                .spacing(4)
                .align_y(Alignment::Center)
                .boxed(),
            )
        } else if let Some(tk) = rcx.tab.media_thumbs.get(&att.media_id) {
            let handle = if rcx.for_screenshot {
                rcx.media_cache.resolve_handle_ref(tk)
            } else {
                rcx.media_cache.resolve_handle_ref_nonblocking(tk)
            };
            let img_el: Element<'a, ViewEvent<XMessage, XIcedViewMsg>> = image(handle)
                .width(Length::Fixed(tile_w))
                .height(Length::Fixed(tile_h))
                .content_fit(iced::ContentFit::Cover)
                .boxed();
            if is_video {
                iced::widget::stack![
                    img_el,
                    container(
                        container(scry_iced::icons::icon(
                            scry_core::IconId::Play,
                            12.0,
                            iced::Color::WHITE,
                        ))
                        .padding([4, 6])
                        .style(|_t| iced::widget::container::Style {
                            background: Some(iced::Color::from_rgba(0.0, 0.0, 0.0, 0.65).into()),
                            border: iced::Border {
                                radius: 12.0.into(),
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                    )
                    .width(Length::Fixed(tile_w))
                    .height(Length::Fixed(tile_h))
                    .align_x(Alignment::Center)
                    .align_y(Alignment::Center),
                ]
                .boxed()
            } else {
                img_el
            }
        } else {
            let icon_id = if is_video {
                scry_core::IconId::Play
            } else {
                scry_core::IconId::Image
            };
            placeholder_tile(scry_iced::icons::icon(icon_id, 14.0, p.text_muted))
        };
        tiles.push(tile_el);
    }
    Some(
        row(tiles)
            .spacing(6)
            .align_y(Alignment::Center)
            .wrap()
            .boxed(),
    )
}

fn render_quoted_post_element<'a>(
    rcx: &IcedXCardRenderCtx<'_>,
    origin_status_id: u64,
    qp: &XPost,
    tight_max_w: Option<f32>,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let tab_id = rcx.tab_id;
    let search_matcher = rcx.search_matcher;
    let scale = rcx.scale;
    let timestamp_display_mode = rcx.view_ctx.timestamp_display_mode;
    let p = rcx.palette;
    let modifiers = rcx.view_ctx.modifiers;
    let for_screenshot = rcx.for_screenshot;
    let hint_mode = rcx.view_ctx.hint_mode;
    let p_copy = *p;
    let match_ranges = search_matcher
        .map(|m| m.find_ranges(&qp.text))
        .unwrap_or_default();
    let qp_spans = build_x_rich_spans(&qp.text, &match_ranges);
    let qp_body = render_rich_text_spans(
        &qp_spans,
        (12.5 * scale).round(),
        p.text_primary,
        p,
        true,
        for_screenshot,
        move |lnk| dispatch_iced_x_link(tab_id, lnk),
    );
    let mut header_items = Vec::with_capacity(4);
    if !for_screenshot
        && let Some(badge) = hint_mode.and_then(|hm| hm.badge_for(&format!("x:quote:{origin_status_id}")))
    {
        header_items.push(scry_iced::hint_mode::view_hint_badge(badge, p));
    }
    header_items.push(render_iced_author_name(
        &qp.author.name,
        qp.author.verified,
        qp.author.protected,
        (12.0 * scale).round(),
        p,
    ));
    let qauthor_hint = (!for_screenshot)
        .then(|| {
            hint_mode.and_then(|hm| {
                hm.badge_for(&crate::core::quoted_author_hint_id(origin_status_id))
            })
        })
        .flatten();
    header_items.push(render_iced_author_handle_link(
        tab_id,
        &qp.author.handle,
        (11.5 * scale).round(),
        qauthor_hint,
        modifiers,
        for_screenshot,
        p,
    ));
    let qp_ts = format_x_post_timestamp(qp, timestamp_display_mode);
    if !qp_ts.is_empty() {
        header_items.push(
            text(qp_ts)
                .size((11.0 * scale).round())
                .color(p.text_muted)
                .boxed(),
        );
    }
    let mut inner_items: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = vec![
        row(header_items)
            .spacing(6)
            .align_y(Alignment::Center)
            .wrap()
            .boxed(),
        qp_body,
    ];
    if let Some(media_strip) = render_iced_quoted_media_strip(rcx, qp) {
        inner_items.push(media_strip);
    }
    let inner = column(inner_items).spacing(5).width(Length::Fill);

    let box_width = tight_max_w
        .map(|w| Length::Fixed(w.max(120.0)))
        .unwrap_or(Length::Fill);
    let mut box_el = container(inner)
        .padding([8, 10])
        .width(box_width);
    if !for_screenshot {
        box_el = box_el.id(x_quoted_card_id(tab_id, origin_status_id, qp.status_id));
    }
    let box_el = box_el
        .style(move |_theme| iced::widget::container::Style {
            background: Some(scry_iced::nested_card_surface(&p_copy, false).into()),
            text_color: Some(p_copy.text_primary),
            border: iced::Border {
                color: p_copy.border_color,
                width: 1.0,
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .boxed();

    link_yielding_click_area(
        box_el,
        (!for_screenshot).then(|| {
            ViewEvent::Core(XMessage::ActivateQuotedPost {
                tab_id,
                origin_status_id,
                quoted_status_id: qp.status_id,
                quoted_author_handle: qp.author.handle.clone(),
            })
        }),
    )
}

#[allow(clippy::too_many_arguments)]
fn render_user_profile_header<'a>(
    tab_id: TabId,
    prof: &XUserProfile,
    tab: &XTabSession,
    media_cache: &MediaCache,
    is_author_filtered: bool,
    ui_font_size: u16,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let model = crate::core::view_models::build_x_profile_header_model(prof);
    let avatar_el: Element<'a, ViewEvent<XMessage, XIcedViewMsg>> =
        if let Some(av_key) = tab.media_thumbs.get(&prof.avatar_media_id()) {
            let handle = media_cache.resolve_handle_ref_nonblocking(av_key);
            image(handle)
                .width(Length::Fixed(48.0))
                .height(Length::Fixed(48.0))
                .boxed()
        } else {
            container(
                text(model.avatar_initial)
                    .size((18.0 * scale).round())
                    .color(p.text_primary),
            )
            .width(Length::Fixed(48.0))
            .height(Length::Fixed(48.0))
            .align_x(Alignment::Center)
            .align_y(Alignment::Center)
            .style(move |_t| iced::widget::container::Style {
                background: Some(p_copy.bg_input.into()),
                border: iced::Border {
                    color: p_copy.border_color,
                    width: 1.0,
                    radius: 24.0.into(),
                },
                ..Default::default()
            })
            .boxed()
        };

    let mut header_row_items: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = vec![
        render_iced_author_name(
            &model.display_name,
            model.is_verified,
            model.is_protected,
            (16.0 * scale).round(),
            p,
        ),
        text(model.handle_label)
            .size((13.5 * scale).round())
            .color(p.text_secondary)
            .boxed(),
    ];
    if let Some(clean_prof_handle) = crate::core::normalize_x_handle(&prof.handle) {
        let filter_lbl = if is_author_filtered {
            "Filtered".to_string()
        } else {
            format!("Filter @{clean_prof_handle}")
        };
        header_row_items.push(scry_iced::toolbar::toolbar_toggle_button_scaled(
            filter_lbl,
            is_author_filtered,
            p,
            ui_font_size,
            ViewEvent::Core(XMessage::ToggleFilterAuthor {
                tab_id,
                handle: clean_prof_handle.to_string(),
            }),
        ));
    }

    let mut info_col: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = vec![
        row(header_row_items)
            .spacing(8)
            .align_y(Alignment::Center)
            .wrap()
            .boxed(),
        text(model.stats_label)
            .size((12.0 * scale).round())
            .color(p.text_muted)
            .boxed(),
    ];

    if !prof.bio.is_empty() {
        info_col.push(render_clickable_body(
            tab_id,
            &prof.bio,
            None,
            scale,
            p,
            false,
        ));
    }
    if let (Some(site), Some(site_lbl)) = (prof.website_url.as_ref(), model.website_label) {
        let site_url = site.clone();
        let site_sz = (11.5 * scale).round();
        info_col.push(
            button(
                row![
                    scry_iced::icons::hover_icon(
                        scry_core::IconId::ArrowUpRightFromSquare,
                        site_sz,
                        p_copy.accent,
                        p_copy.accent_hover,
                    ),
                    text(site_lbl)
                        .size(site_sz)
                        .wrapping(iced::widget::text::Wrapping::None),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
                .padding([3, 8])
                .style(move |_theme, status| {
                    let hov = matches!(status, iced::widget::button::Status::Hovered);
                    iced::widget::button::Style {
                        background: Some(
                            if hov {
                                p_copy.bg_card_hover
                            } else {
                                p_copy.bg_input
                            }
                            .into(),
                        ),
                        text_color: p_copy.accent,
                        border: iced::Border {
                            color: p_copy.border_subtle,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    }
                })
                .on_press(ViewEvent::Core(XMessage::OpenOutboundUrl {
                    tab_id,
                    url: site_url,
                }))
                .boxed(),
        );
    }

    let card_inner = row![avatar_el, column(info_col).spacing(5).width(Length::Fill)]
        .spacing(12)
        .align_y(Alignment::Start);

    container(
        container(card_inner)
            .padding([12, 16])
            .width(Length::Fill)
            .style(move |_t| iced::widget::container::Style {
                background: Some(p_copy.bg_surface.into()),
                border: iced::Border {
                    color: p_copy.border_color,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
    )
    .padding(Padding {
        top: 10.0,
        right: 16.0,
        bottom: 4.0,
        left: 16.0,
    })
    .width(Length::Fill)
    .boxed()
}

const X_TREND_LOCATION_FILTER_INPUT_ID: &str = "x_trend_loc_filter";

fn render_trend_location_picker<'a>(
    tab_id: TabId,
    active_woeid: u32,
    tab: &'a XTabSession,
    scale: f32,
    p: &AppPalette,
) -> Element<'a, ViewEvent<XMessage, XIcedViewMsg>> {
    let p_copy = *p;
    let picker = crate::core::view_models::build_x_trend_location_picker_model(
        &tab.trend_locations,
        &tab.location_filter_query,
        active_woeid,
    );

    let filter_input = text_input("Search country, city, or WOEID…", &tab.location_filter_query)
        .id(Id::new(X_TREND_LOCATION_FILTER_INPUT_ID))
        .on_input(move |q| {
            ViewEvent::Core(XMessage::SetTrendLocationFilter { tab_id, query: q })
        })
        .on_submit(ViewEvent::Core(XMessage::SubmitTrendLocationFilter(tab_id)))
        .padding(6)
        .width(Length::Fixed(260.0))
        .style(move |_t, status| text_input_style(&p_copy, status))
        .boxed();

    let chips: Vec<Element<'a, ViewEvent<XMessage, XIcedViewMsg>>> = picker
        .chips
        .into_iter()
        .map(|chip| {
            let is_active = chip.is_active;
            let target_woeid = chip.woeid;
            button(text(chip.label).size((11.5 * scale).round()))
                .padding([4, 8])
                .style(move |_t, status| toolbar_toggle_button_style(&p_copy, is_active, status))
                .on_press(ViewEvent::Core(XMessage::SelectTrendLocation {
                    tab_id,
                    woeid: target_woeid,
                }))
                .boxed()
        })
        .collect();

    let panel = column![
        row![
            filter_input,
            text(picker.summary_text)
                .size((12.0 * scale).round())
                .color(p.text_muted)
                .boxed(),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .wrap()
        .boxed(),
        row(chips).spacing(6).wrap().boxed(),
    ]
    .spacing(8)
    .width(Length::Fill);

    container(
        container(panel)
            .padding([10, 14])
            .width(Length::Fill)
            .style(move |_t| iced::widget::container::Style {
                background: Some(p_copy.bg_surface.into()),
                border: iced::Border {
                    color: p_copy.border_color,
                    width: 1.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }),
    )
    .padding(Padding {
        top: 8.0,
        right: 16.0,
        bottom: 4.0,
        left: 16.0,
    })
    .width(Length::Fill)
    .boxed()
}

impl PluginView<XCore> for XIcedView {
    type ViewMessage = XIcedViewMsg;

    fn sync_before_view(
        &mut self,
        core: &XCore,
        _tabs: &PluginTabStore<XTabSession>,
        _media: &mut MediaCache,
    ) {
        self.composer_buffers.sync_from_core(core);
    }

    fn view<'a>(
        &'a self,
        core: &'a XCore,
        tab_id: TabId,
        route: &XRoute,
        snap: PluginSnapshot<'a, XRoute, XTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<XMessage, Self::ViewMessage>> {
        let p = ctx.palette;
        let scale = scry_core::post_font_scale(ctx.post_font_size);
        let tab_opt = snap.tab(tab_id);
        let is_priv = snap.is_tab_private(tab_id);
        let compose_open = snap.is_panel_open(X_COMPOSER_PANEL_KEY);
        let page = crate::core::page_spec::project_x_page_spec(
            core,
            tab_id,
            route,
            tab_opt,
            is_priv,
            compose_open,
            ctx.timestamp_display_mode,
        );
        let toolbar_el = scry_iced::toolbar::view_toolbar_spec_scaled(
            page.toolbar,
            &p,
            ctx.ui_font_size,
        )
            .map(ViewEvent::Core)
            .boxed();

        let mut outer_col: Vec<Element<'a, ViewEvent<XMessage, Self::ViewMessage>>> = Vec::new();

        if let Some(tab) = tab_opt
            && matches!(route, XRoute::UserProfile { .. })
            && let Some(ref prof) = tab.user_profile
        {
            outer_col.push(render_user_profile_header(
                tab_id,
                prof,
                tab,
                snap.media,
                core.is_author_filtered(&prof.handle),
                ctx.ui_font_size,
                scale,
                &p,
            ));
        }

        if let Some(tab) = tab_opt
            && let XRoute::Trends {
                woeid,
                explore_tab: None,
            } = route
            && tab.location_picker_open
        {
            outer_col.push(render_trend_location_picker(tab_id, *woeid, tab, scale, &p));
        }

        self.render_stream_surface(
            core,
            tab_id,
            tab_opt,
            page.is_catalog,
            snap,
            ctx,
            toolbar_el,
            outer_col,
        )
    }

    fn supports_custom_container_view(&self, _core: &XCore) -> bool {
        true
    }

    fn view_container<'a>(
        &'a self,
        core: &'a XCore,
        container_id: TabId,
        descendants: &[(TabId, XRoute)],
        snap: PluginSnapshot<'a, XRoute, XTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Option<Element<'a, ViewEvent<XMessage, Self::ViewMessage>>> {
        let p = ctx.palette;
        let tab_opt = snap.tab(container_id);
        let compose_open = snap.is_panel_open(X_COMPOSER_PANEL_KEY);
        let toolbar_spec = crate::core::page_spec::build_x_container_toolbar_spec(
            container_id,
            descendants.len(),
            tab_opt,
            compose_open,
        );
        let toolbar_el = scry_iced::toolbar::view_toolbar_spec_scaled(
            toolbar_spec,
            &p,
            ctx.ui_font_size,
        )
            .map(ViewEvent::Core)
            .boxed();

        Some(self.render_stream_surface(
            core,
            container_id,
            tab_opt,
            false,
            snap,
            ctx,
            toolbar_el,
            Vec::new(),
        ))
    }

    fn view_panel<'a>(
        &'a self,
        core: &'a XCore,
        panel_key: &str,
        target_tab: Option<TabId>,
        snap: PluginSnapshot<'a, XRoute, XTabSession>,
        _window_size: iced::Size,
        _is_detached: bool,
        palette: AppPalette,
    ) -> Option<DockablePanelContent<'a, ViewEvent<XMessage, Self::ViewMessage>>> {
        view_composer_panel(&self.composer_buffers, core, panel_key, target_tab, snap, palette)
    }

    fn resolve_input_widget_id(&self, role: &PluginInputRole) -> Option<Id> {
        match role {
            PluginInputRole::ComposerBody => Some(Id::new(X_COMPOSER_BODY_INPUT_ID)),
            PluginInputRole::Custom("trend_location_filter") => {
                Some(Id::new(X_TREND_LOCATION_FILTER_INPUT_ID))
            }
            PluginInputRole::Custom(crate::core::X_LIVE_SEARCH_INPUT_ROLE) => {
                Some(Id::new(crate::core::X_LIVE_SEARCH_INPUT_ID))
            }
            _ => None,
        }
    }

    fn handle_view_message(
        &mut self,
        core: &mut XCore,
        _ctx: PluginUpdateContext,
        mut state: PluginStateRef<'_, XRoute, XTabSession>,
        msg: Self::ViewMessage,
    ) -> PluginViewUpdateResult<XCore, Self::ViewMessage> {
        match msg {
            XIcedViewMsg::ComposerEditorAction { is_private, action } => {
                if let Some(new_text) = self.composer_buffers.apply_action(is_private, action) {
                    let lane = core.composer_lane_mut(is_private);
                    lane.draft.text = new_text;
                    lane.status_error = None;
                    core.persist_normal_draft_if_allowed(is_private);
                }
                (None, Task::none())
            }
            XIcedViewMsg::SyncViewport {
                tab_id,
                scroll_y,
                viewport_width,
                viewport_height,
                content_height,
            } => {
                if let Some(tstate) = state.tab_mut(tab_id) {
                    tstate.stream.scroll_y = scroll_y.max(0.0);
                    if viewport_width > 0.0 {
                        tstate.stream.viewport_width = viewport_width;
                    }
                    if viewport_height > 0.0 {
                        tstate.stream.viewport_height = viewport_height;
                    }
                    if content_height >= 0.0 {
                        tstate.stream.content_height = content_height;
                    }
                }
                (None, Task::none())
            }
            XIcedViewMsg::FocusItem { tab_id, index } => {
                if let Some(tstate) = state.tab_mut(tab_id) {
                    let _ = tstate.stream.set_focus(index, None);
                }
                (None, Task::none())
            }
        }
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.scroll_prefs = settings.scroll_prefs();
    }

    fn on_core_outcome(
        &mut self,
        _core: &XCore,
        _ctx: PluginUpdateContext,
        _state: PluginStateRef<'_, XRoute, XTabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<XMessage, Self::ViewMessage>> {
        if scroll_intents.is_empty() {
            return Task::none();
        }
        execute_scroll_intents_with_scroll_prefs(
            scroll_intents,
            self.scroll_prefs,
            |tid, _| x_scroller_id(tid),
            |tid, item_key, sub_path, slot| match slot {
                slot @ (scry_plugin_sdk::ScrollSlot::Media
                | scry_plugin_sdk::ScrollSlot::MediaAttachment(_)) => {
                    let slot_idx = slot.media_attachment_index();
                    let tile = if slot_idx > 0 {
                        slot_idx
                    } else {
                        sub_path
                            .filter(|p| p.len() == 1)
                            .and_then(|p| p.first().copied())
                            .unwrap_or(0) as usize
                    };
                    if let Some(p) = sub_path.filter(|s| s.len() >= 2) {
                        x_nested_media_tile_id(tid, p, tile)
                    } else {
                        stream_media_tile_id(item_key, tile)
                    }
                }
                scry_plugin_sdk::ScrollSlot::Body => {
                    if let Some(p) = sub_path.filter(|s| s.len() >= 2) {
                        x_nested_body_id(tid, p)
                    } else {
                        x_card_body_id(tid, item_key)
                    }
                }
                scry_plugin_sdk::ScrollSlot::Card => {
                    if let Some(p) = sub_path.filter(|s| s.len() >= 2) {
                        x_nested_card_id(tid, p)
                    } else {
                        x_card_id(tid, item_key)
                    }
                }
            },
        )
    }

    fn on_core_event(
        &mut self,
        core: &XCore,
        ctx: PluginUpdateContext,
        state: PluginStateRef<'_, XRoute, XTabSession>,
        event: &scry_iced::PluginEvent<XRoute>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<XMessage, Self::ViewMessage>> {
        if let scry_iced::PluginEvent::TabRestored {
            tab_id, is_private, ..
        } = event
        {
            let eff_priv = *is_private || state.is_tab_private(*tab_id);
            let _ = self.layout_cache_for_tab(*tab_id, eff_priv);
        }
        self.on_core_outcome(core, ctx, state, scroll_intents)
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(std::sync::Arc::new(
            |payload, private_bytes, _fallback_palette| {
                let job = payload
                    .downcast_ref::<XScreenshotJob>()
                    .ok_or_else(|| "Invalid XScreenshotJob payload".to_string())?;
                render_x_screenshot_job(job, private_bytes)
            },
        ))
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

    fn on_prune_closed(&mut self, retained_ids: &HashSet<TabId>) {
        self.layout_caches.prune_closed(retained_ids);
    }

    fn on_all_private_closed(&mut self) {
        self.layout_caches.purge_all_private();
        self.composer_buffers.private_content = text_editor::Content::new();
        self.composer_buffers.private_synced.clear();
    }
}

/// Renders a toolkit-free [`XScreenshotJob`] to a chrome-free PNG offscreen via
/// `StandardScreenshotJob` and `scry_iced::render_standard_screenshot_job`.
pub fn render_x_screenshot_job(
    job: &XScreenshotJob,
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    if job.captured_items.is_empty() {
        return Err("No X stream cards to capture".to_string());
    }
    let std_job = crate::core::page_spec::project_x_screenshot_job(job);
    scry_iced::render_standard_screenshot_job(&std_job, private_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::post::XAuthor;
    use crate::model::settings::XSettings;

    fn make_short_nested_node() -> ProjectedXNestedNode {
        let root_path = XNestedPath::root(100);
        let child_path = root_path.push(200).expect("child nested path");
        ProjectedXNestedNode {
            path: child_path,
            parent_path: root_path,
            status_id: 200,
            post: Some(XPost {
                status_id: 200,
                author: XAuthor {
                    rest_id: "u_200".to_string(),
                    handle: "alice".to_string(),
                    name: "Alice".to_string(),
                    ..Default::default()
                },
                text: "Short nested reply.".to_string(),
                created_at_display: "2026-01-01".to_string(),
                created_at_unix: 1_767_225_600,
                in_reply_to_status_id: Some(100),
                in_reply_to_handle: Some("bob".to_string()),
                like_count: 1,
                ..Default::default()
            }),
            is_loading: false,
            backlinks: Vec::new(),
            children: Vec::new(),
        }
    }

    #[test]
    fn post_font_size_changes_iced_state_hash() {
        let core = XCore::new();
        let tab = XTabSession::default();
        let h_13 = XIcedView::compute_state_hash_with_search(
            &core,
            &tab,
            None,
            TimestampDisplayMode::SystemTime,
            13,
        );
        let h_20 = XIcedView::compute_state_hash_with_search(
            &core,
            &tab,
            None,
            TimestampDisplayMode::SystemTime,
            20,
        );
        assert_ne!(
            h_13, h_20,
            "Changing post_font_size from 13 to 20 must invalidate iced state_hash"
        );
    }

    #[test]
    fn iced_nested_node_widths_snug_in_tight_and_fill_in_fixed() {
        let tab = XTabSession::default();
        let node = make_short_nested_node();
        let media_cache = MediaCache::new();

        let tight_settings = XSettings {
            card_width_mode: CardWidthMode::Tight,
            max_card_width: 960,
            ..Default::default()
        };

        let tight_tree = resolve_iced_nested_tree_widths(
            &node,
            &tab,
            &tight_settings,
            &media_cache,
            940.0,
            1.0,
            TimestampDisplayMode::SystemTime,
        );
        let (card_len, rail_len, _) =
            iced_nested_node_lengths(tight_settings.card_width_mode, tight_tree.outer_width);
        match (card_len, rail_len) {
            (Length::Fixed(card_w), Length::Fixed(rail_w)) => {
                assert!(
                    card_w < 620.0,
                    "Tight nested card width should be snug (< 620px), got {card_w}px"
                );
                assert!(
                    (rail_w - (card_w + NESTED_CARD_RAIL_INDENT_PX)).abs() < 0.01,
                    "Rail width should equal card_w + NESTED_CARD_RAIL_INDENT_PX"
                );
            }
            other => panic!("Expected Fixed widths in Tight mode, got {other:?}"),
        }

        let mut fixed_settings = tight_settings;
        fixed_settings.card_width_mode = CardWidthMode::Fixed;
        let fixed_tree = resolve_iced_nested_tree_widths(
            &node,
            &tab,
            &fixed_settings,
            &media_cache,
            940.0,
            1.0,
            TimestampDisplayMode::SystemTime,
        );
        let (card_len, rail_len, _) =
            iced_nested_node_lengths(fixed_settings.card_width_mode, fixed_tree.outer_width);
        assert_eq!(card_len, Length::Fill);
        assert_eq!(rail_len, Length::Fill);
    }
}
