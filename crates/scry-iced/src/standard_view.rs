//! Generic `StandardIcedView` adapter for `scry-iced`.
//!
//! Renders any toolkit-free [`scry_core::StreamPageSpec<M>`] with full parity across:
//! - declarative [`scry_core::ToolbarSpec<M>`] header (`view_toolbar_spec`),
//! - inline [`AuthRecoveryBanner`] in both Catalog and Stream modes,
//! - virtualized `CatalogGrid` with exclusive `Load More` tile,
//! - virtualized `KeyedVirtualColumn` stream of flat and recursively nested
//!   [`scry_core::NestedCardNode<StreamCardSpec<M>>`] cards with bottom-up `Tight`/`Fixed`/`Expand`
//!   font-measured widths,
//! - per-tab `RwLockTabViewCache` layout measurement with strict private-tab eviction, and
//! - offscreen `StreamScreenshot` rendering.

use std::collections::HashSet;
use std::hash::Hash;
use std::sync::{Arc, RwLock};

use iced::widget::{Id, button, column, container, mouse_area, row, text};
use iced::{Alignment, Element, Length, Task, Widget};
use scry_core::{
    AuthRecoveryAction, CardLayoutSettings, CardMediaTileKind, CardPadding, CardWidthMode,
    CollapsedCardStubSpec, CookieImportSource, CookieImportSourceOption, HintModeState,
    NESTED_CARD_RAIL_INDENT_PX, NestedCardNode, NestedCardWidthTree, STANDARD_NESTED_CARD_PADDING,
    STANDARD_ROOT_CARD_PADDING, ScrollPrefs, StreamCardSpec, StreamLoadMoreSpec,
    StreamMediaLayout, StreamPageBody, StreamPageSpec, StreamTone, TabId, VirtualStream,
    child_nested_avail_width, compute_catalog_card_metrics, compute_nested_card_outer_width,
    nested_card_rail_overhead, post_font_scale, resolve_nested_card_tree_widths,
    stream_card_hint_id, stream_embed_hint_id, stream_quoted_card_hint_id,
    stream_quoted_span_hint_id, stream_span_hint_id,
};
use scry_runtime::ScrollIntent;

use crate::catalog::{CatalogGridViewSpec, CatalogLoadMoreTile, view_catalog_grid};
use crate::media::{CardMedia, CardMediaKind};
use crate::toolbar::view_toolbar_spec_scaled;
use crate::universal_card::{
    universal_card_action_button_scaled, universal_card_clickable_pill_scaled,
    universal_card_pill_scaled,
};
use crate::{
    AppPalette, AuthRecoveryBanner, CardMediaGrid, CardMediaGridTile, KeyedVirtualColumn,
    MeasuredLayoutCache, MediaCache, PageLayout, PluginViewContext, RenderedScreenshot,
    RwLockTabViewCache, UniversalCard, VirtualSliceMountSpec, card_padding_to_iced,
    compute_stream_geometry_key, compute_universal_card_width, mount_virtual_stream_slice,
    render_element_to_rendered_screenshot, wrap_screenshot_card_column,
};

/// Deterministic Iced scroller widget ID for a [`StandardIcedView`] tab.
pub fn standard_scroller_id(prefix: &str, tab_id: TabId) -> Id {
    Id::from(format!("{prefix}_stream_scroller_{tab_id}"))
}

/// Deterministic Iced card widget ID for a [`StandardIcedView`] card.
pub fn standard_card_id(prefix: &str, tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!("{prefix}_card_{tab_id}_{item_key}"))
}

/// Deterministic Iced body widget ID for a [`StandardIcedView`] card.
pub fn standard_body_id(prefix: &str, tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!("{prefix}_card_body_{tab_id}_{item_key}"))
}

fn format_nested_widget_id(prefix: &str, kind: &str, tab_id: TabId, path: &[u64]) -> Id {
    let mut s = format!("{prefix}_nested_{kind}_{tab_id}_");
    for (i, seg) in path.iter().enumerate() {
        if i > 0 {
            s.push('_');
        }
        s.push_str(&seg.to_string());
    }
    Id::from(s)
}

/// Deterministic Iced card widget ID for a nested reply card addressed by `path`.
pub fn standard_nested_card_id(prefix: &str, tab_id: TabId, path: &[u64]) -> Id {
    format_nested_widget_id(prefix, "card", tab_id, path)
}

/// Deterministic Iced body widget ID for a nested reply card addressed by `path`.
pub fn standard_nested_body_id(prefix: &str, tab_id: TabId, path: &[u64]) -> Id {
    format_nested_widget_id(prefix, "body", tab_id, path)
}

/// Deterministic Iced media-slot widget ID for a [`StandardIcedView`] card's inline media grid.
pub fn standard_media_id(prefix: &str, tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!("{prefix}_media_{tab_id}_{item_key}"))
}

use scry_core::scaled_font_pt;

fn tone_color(tone: StreamTone, p: &AppPalette) -> iced::Color {
    match tone {
        StreamTone::Primary => p.text_primary,
        StreamTone::Secondary => p.text_secondary,
        StreamTone::Muted => p.text_muted,
        StreamTone::Accent => p.accent,
        StreamTone::Success => p.accent_green,
        StreamTone::Warning => p.accent_orange,
        StreamTone::Danger => p.danger,
    }
}

#[derive(Clone, Copy)]
struct IcedCardMeasureCtx<'a> {
    viewport_height: f32,
    font_scale: f32,
    for_screenshot: bool,
    media_cache: Option<&'a MediaCache>,
}

fn iced_card_tight_width<M>(
    spec: &StreamCardSpec<M>,
    padding: CardPadding,
    avail_w: f32,
    mctx: IcedCardMeasureCtx<'_>,
) -> f32 {
    let u_spec = spec.to_universal_card_spec_with_media(
        mctx.font_scale,
        padding,
        mctx.for_screenshot,
        mctx.viewport_height,
        |tile| {
            mctx.media_cache
                .and_then(|c| c.store().resolve_stream_media_tile_dims(tile))
                .or_else(|| tile.natural_dims.filter(|&(w, h)| w > 0 && h > 0))
        },
    );
    compute_universal_card_width(
        &u_spec,
        avail_w.max(160.0),
        spec.effective_max_width_px(mctx.for_screenshot),
    )
}

fn iced_card_outer_width<M>(
    spec: &StreamCardSpec<M>,
    padding: CardPadding,
    avail_w: f32,
    mctx: IcedCardMeasureCtx<'_>,
) -> f32 {
    let own_tight_w = if spec.width_mode == CardWidthMode::Tight {
        iced_card_tight_width(spec, padding, avail_w, mctx)
    } else {
        0.0
    };
    compute_nested_card_outer_width(
        spec.width_mode,
        spec.effective_max_width_px(mctx.for_screenshot),
        avail_w.max(160.0),
        own_tight_w,
        0.0,
        0.0,
    )
}

fn resolve_iced_nested_widths<M>(
    root: &NestedCardNode<StreamCardSpec<M>>,
    stream_avail_w: f32,
    max_visual_depth: u16,
    mctx: IcedCardMeasureCtx<'_>,
) -> NestedCardWidthTree {
    let root_overhead =
        nested_card_rail_overhead(STANDARD_ROOT_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    let nested_overhead =
        nested_card_rail_overhead(STANDARD_NESTED_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    resolve_nested_card_tree_widths(
        root,
        stream_avail_w.max(200.0),
        max_visual_depth,
        STANDARD_ROOT_CARD_PADDING,
        STANDARD_NESTED_CARD_PADDING,
        root_overhead,
        nested_overhead,
        &|spec| spec.width_mode,
        &|spec| spec.effective_max_width_px(mctx.for_screenshot),
        &|spec, padding, avail_w| {
            iced_card_tight_width(
                spec,
                spec.padding_override.unwrap_or(padding),
                avail_w,
                mctx,
            )
        },
    )
}

/// Callback invoked when a catalog grid viewport scrolls
/// `(tab_id, scroll_y, cols, vp_w, vp_h, content_h)`.
pub type StandardCatalogScrollCallback<M> = Box<dyn Fn(TabId, f32, usize, f32, f32, f32) -> M>;

/// Event callbacks supplied by a plugin when delegating a tab's rendering to [`StandardIcedView`].
pub struct StandardIcedCallbacks<M> {
    pub on_scroll: Box<dyn Fn(TabId, f32, f32, f32, f32) -> M>,
    pub on_catalog_scroll: Option<StandardCatalogScrollCallback<M>>,
    pub on_auth_action: Box<dyn Fn(TabId, AuthRecoveryAction) -> M>,
    pub cookie_source: Option<(CookieImportSource, Vec<CookieImportSourceOption>)>,
    pub noop: M,
}

/// Reusable Iced view-state holder for any standard site plugin (`Forum`, `HN`, ...).
#[derive(Default)]
pub struct StandardIcedView {
    scroll_prefs: ScrollPrefs,
    layout_caches: RwLockTabViewCache<Arc<RwLock<MeasuredLayoutCache>>>,
    hover_channel: crate::quote_hover_preview::QuoteHoverChannel,
}

impl StandardIcedView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sync_scroll_prefs(&mut self, prefs: ScrollPrefs) {
        self.scroll_prefs = prefs;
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

    pub fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        self.layout_caches.stash(tab_id, is_private);
    }

    pub fn on_tab_closed(&mut self, tab_id: TabId) {
        self.layout_caches.remove(tab_id);
    }

    pub fn on_tab_reset(&mut self, tab_id: TabId) {
        self.layout_caches.reset(tab_id);
    }

    pub fn on_prune_closed(&mut self, retained_live_or_closed_ids: &HashSet<TabId>) {
        self.layout_caches.prune_closed(retained_live_or_closed_ids);
    }

    pub fn on_all_private_closed(&mut self) {
        self.layout_caches.purge_all_private();
    }

    pub fn execute_scroll_intents<M: Send + 'static>(
        &mut self,
        prefix: &str,
        scroll_intents: &[ScrollIntent],
    ) -> Task<M> {
        if scroll_intents.is_empty() {
            return Task::none();
        }
        let pfx1 = prefix.to_string();
        let pfx2 = prefix.to_string();
        crate::scroll_ops::execute_scroll_intents_with_scroll_prefs(
            scroll_intents,
            self.scroll_prefs,
            move |tid, _| standard_scroller_id(&pfx1, tid),
            move |tid, item_key, _, slot| match slot {
                scry_runtime::ScrollSlot::Media
                | scry_runtime::ScrollSlot::MediaAttachment(_) => {
                    standard_media_id(&pfx2, tid, item_key)
                }
                scry_runtime::ScrollSlot::Card | scry_runtime::ScrollSlot::Body => {
                    standard_card_id(&pfx2, tid, item_key)
                }
            },
        )
    }

    /// Renders a complete [`StreamPageSpec<M>`] (toolbar + auth recovery + error + Catalog or
    /// virtualized Stream) into an Iced [`Element`].
    #[allow(clippy::too_many_arguments)]
    pub fn view_page<'a, M, SubKey>(
        &'a self,
        tab_id: TabId,
        is_private: bool,
        stream: &'a VirtualStream<SubKey>,
        media_cache: &'a MediaCache,
        layout_settings: CardLayoutSettings,
        page: StreamPageSpec<M>,
        ctx: PluginViewContext<'a>,
        callbacks: StandardIcedCallbacks<M>,
    ) -> Element<'a, M>
    where
        M: Clone + Send + 'static,
        SubKey: Clone + Eq + Hash,
    {
        self.view_page_with_header(
            tab_id,
            is_private,
            stream,
            media_cache,
            layout_settings,
            page,
            None,
            ctx,
            callbacks,
        )
    }

    /// Like [`Self::view_page`], with an optional custom top-of-body header element (e.g. X
    /// `UserProfile` banner or `TrendLocationPicker`) rendered above the stream/catalog.
    #[allow(clippy::too_many_arguments)]
    pub fn view_page_with_header<'a, M, SubKey>(
        &'a self,
        tab_id: TabId,
        is_private: bool,
        stream: &'a VirtualStream<SubKey>,
        media_cache: &'a MediaCache,
        layout_settings: CardLayoutSettings,
        page: StreamPageSpec<M>,
        page_header: Option<Element<'a, M>>,
        ctx: PluginViewContext<'a>,
        callbacks: StandardIcedCallbacks<M>,
    ) -> Element<'a, M>
    where
        M: Clone + Send + 'static,
        SubKey: Clone + Eq + Hash,
    {
        let p = ctx.palette;
        let font_scale = post_font_scale(ctx.post_font_size);
        let prefix = page.plugin_prefix;
        let toolbar_el = view_toolbar_spec_scaled(page.toolbar, &p, ctx.ui_font_size);

        let on_auth_arc = Arc::new(callbacks.on_auth_action);
        let auth_banner: Option<Element<'a, M>> = page.auth_recovery.as_ref().map(|ar| {
            let on_auth = Arc::clone(&on_auth_arc);
            let mut banner = AuthRecoveryBanner::new(ar, &p)
                .scope(format!("{prefix}_tab_{tab_id}"))
                .font_scale(font_scale);
            if let Some((ref active_src, ref src_opts)) = callbacks.cookie_source {
                banner = banner.import_source(active_src, src_opts);
            }
            banner
                .on_action(move |action| on_auth(tab_id, action))
                .into_element()
        });

        let mut empty_action = page.empty_action;
        let error_banner: Option<Element<'a, M>> = page.error.as_ref().map(|err| {
            let mut err_row = row![
                text(format!("Error: {err}"))
                    .size(scaled_font_pt(12.5, font_scale))
                    .color(p.danger)
                    .width(Length::Fill)
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if auth_banner.is_none()
                && let Some(act) = empty_action.take()
            {
                err_row = err_row.push(crate::toolbar::toolbar_button_scaled(
                    act.label,
                    &p,
                    ctx.ui_font_size,
                    act.on_click,
                ));
            }
            container(err_row)
            .padding([8, 12])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(p.bg_surface)),
                border: iced::Border {
                    color: p.danger,
                    width: 1.0,
                    radius: 6.0.into(),
                },
                ..Default::default()
            })
            .boxed()
        });

        let measured_cache = self.layout_cache_for_tab(tab_id, is_private);
        let scroller_id = standard_scroller_id(prefix, tab_id);
        let vp_w = if stream.viewport_width >= 200.0 {
            stream.viewport_width
        } else {
            ctx.window_size.width.max(320.0)
        };
        let vp_h = if stream.viewport_height >= 160.0 {
            stream.viewport_height
        } else {
            ctx.window_size.height.max(240.0)
        };
        let geometry_key = compute_stream_geometry_key(
            vp_w,
            vp_h,
            font_scale,
            layout_settings.card_width_mode,
            layout_settings.max_card_width as f32,
            page.state_hash,
            false,
        );

        let on_scroll_cb = Arc::new(callbacks.on_scroll);
        let on_cat_scroll_cb = callbacks.on_catalog_scroll.map(Arc::new);
        let noop_msg = callbacks.noop;
        let prev_scroll = stream.scroll_y;
        let prev_vp_w = stream.viewport_width;
        let prev_vp_h = stream.viewport_height;
        let prev_content_h = stream.content_height;

        // Always keep `self.hover_channel` attached to `quote_hover_target` wrappers so toggling
        // `HintMode` or `quote_hover_preview` never flips post-card widget tags in `Tree::diff`.
        // `QuoteHoverPreviewOverlay::diff` clears `channel.active_key` whenever `!overlay_enabled`.
        let hover_channel = Some(self.hover_channel.clone());
        let hover_previews = page.hover_previews;

        let has_top_chrome = auth_banner.is_some() || error_banner.is_some();
        let main_body_el: Element<'a, M> = match page.body {
            StreamPageBody::Catalog {
                tiles,
                load_more,
                empty_message,
            } => {
                if page.is_loading && tiles.is_empty() {
                    if !has_top_chrome {
                        centered_empty_state(
                            page.loading_message,
                            None,
                            font_scale,
                            ctx.ui_font_size,
                            &p,
                        )
                    } else {
                        let mut banner_col: iced::widget::Column<Element<'a, M>> =
                            column![].spacing(8).padding([8, 16]).width(Length::Fill);
                        if let Some(a) = auth_banner {
                            banner_col = banner_col.push(a);
                        } else if let Some(e) = error_banner {
                            banner_col = banner_col.push(e);
                        }
                        banner_col = banner_col.push(
                            text(page.loading_message)
                                .size(scaled_font_pt(13.0, font_scale))
                                .color(p.text_muted)
                                .boxed(),
                        );
                        banner_col.boxed()
                    }
                } else if tiles.is_empty() && !has_top_chrome {
                    centered_empty_state(
                        empty_message,
                        empty_action,
                        font_scale,
                        ctx.ui_font_size,
                        &p,
                    )
                } else {
                    let tile_specs: Vec<scry_core::CatalogTileSpec> = tiles
                        .iter()
                        .map(|t| {
                            let mut spec = t.spec.clone();
                            if spec.thumbnail_dims.is_none()
                                && let Some(ref key) = spec.thumbnail
                            {
                                spec.thumbnail_dims =
                                    media_cache.resolve_full_dimensions(key.clone());
                            }
                            spec
                        })
                        .collect();
                    let click_msgs: Vec<M> = tiles.iter().map(|t| t.on_click.clone()).collect();
                    let mid_msgs: Vec<Option<M>> =
                        tiles.iter().map(|t| t.on_middle_click.clone()).collect();
                    let tile_count = tile_specs.len();
                    let has_more = load_more.is_some();
                    let total_items = tile_count.saturating_add(usize::from(has_more));
                    let metrics = compute_catalog_card_metrics(font_scale);
                    let layout_mode = layout_settings.gallery_layout_mode;
                    let load_more_h = metrics.thumb_box.min(120.0);
                    let load_more_tile = load_more.map(|lm| CatalogLoadMoreTile {
                        label: if lm.is_loading {
                            "Loading more...".to_string()
                        } else {
                            lm.label
                        },
                        is_focused: lm.is_focused,
                        loading: lm.is_loading,
                        on_press: Some(lm.on_click),
                    });
                    let grid_layout = scry_core::UniformGridLayout::from_item_heights(
                        total_items,
                        (vp_w - 2.0 * scry_core::GRID_VIEWPORT_PADDING).max(metrics.outer_width),
                        metrics.outer_width,
                        scry_core::GRID_CARD_GAP,
                        scry_core::GRID_CARD_GAP,
                        |idx| {
                            if let Some(tile) = tile_specs.get(idx) {
                                scry_core::compute_catalog_tile_height(tile, metrics, layout_mode)
                            } else {
                                load_more_h
                            }
                        },
                    );
                    let cols = grid_layout.cols.max(1);
                    let focused_item_idx = if load_more_tile.as_ref().is_some_and(|l| l.is_focused)
                    {
                        Some(tile_count)
                    } else if tile_count > 0 {
                        Some(stream.focused_idx.min(tile_count - 1))
                    } else {
                        None
                    };
                    let header_el = build_header_banners(auth_banner, error_banner);
                    let on_scroll = Arc::clone(&on_scroll_cb);
                    let on_cat_scroll = on_cat_scroll_cb.clone();
                    let prefix_owned = prefix.to_string();
                    let noop_for_click = noop_msg.clone();
                    let noop_for_scroll = noop_msg.clone();

                    view_catalog_grid(
                        CatalogGridViewSpec {
                            layout: &grid_layout,
                            metrics,
                            layout_mode,
                            stream,
                            cache: &measured_cache,
                            geometry_key: geometry_key
                                ^ 0x574D_CA7A
                                ^ ((layout_mode as u64) << 4),
                            scroller_id,
                            autoscroll_scope_key: tab_id,
                            viewport_height: vp_h,
                            focused_item_idx,
                            smooth_wheel_scrolling: self.scroll_prefs.smooth_wheel,
                            header: header_el,
                            footer: None,
                            load_more: load_more_tile,
                            hint_mode: ctx.hint_mode,
                        },
                        &tile_specs,
                        media_cache,
                        &p,
                        move |_idx, item_key| standard_card_id(&prefix_owned, tab_id, item_key),
                        move |idx, _| {
                            click_msgs
                                .get(idx)
                                .cloned()
                                .unwrap_or_else(|| noop_for_click.clone())
                        },
                        move |idx, _| mid_msgs.get(idx).cloned().flatten(),
                        move |vp| {
                            let y = vp.absolute_offset().y;
                            let w = vp.bounds.width;
                            let h = vp.bounds.height;
                            let ch = vp.content.height;
                            if let Some(ref cat_cb) = on_cat_scroll {
                                cat_cb(tab_id, y, cols, w, h, ch)
                            } else if (y - prev_scroll).abs() > 2.0
                                || (w - prev_vp_w).abs() > 1.0
                                || (h - prev_vp_h).abs() > 1.0
                                || (ch - prev_content_h).abs() > 16.0
                            {
                                on_scroll(tab_id, w, h, y, ch)
                            } else {
                                noop_for_scroll.clone()
                            }
                        },
                    )
                }
            }
            StreamPageBody::Stream {
                roots,
                max_visual_depth,
                load_more,
                empty_message,
            } => {
                if page.is_loading && roots.is_empty() && !has_top_chrome {
                    centered_empty_state(
                        page.loading_message,
                        None,
                        font_scale,
                        ctx.ui_font_size,
                        &p,
                    )
                } else if roots.is_empty() && !has_top_chrome {
                    centered_empty_state(
                        empty_message,
                        empty_action,
                        font_scale,
                        ctx.ui_font_size,
                        &p,
                    )
                } else {
                    let mut list_col: iced::widget::Column<Element<'a, M>> =
                        column![].spacing(8).padding([8, 16]).width(Length::Fill);

                    if let Some(a) = auth_banner {
                        list_col = list_col.push(a);
                    } else if let Some(e) = error_banner {
                        list_col = list_col.push(e);
                    }

                    if page.is_loading && roots.is_empty() {
                        list_col = list_col.push(
                            text(page.loading_message)
                                .size(scaled_font_pt(13.0, font_scale))
                                .color(p.text_muted)
                                .boxed(),
                        );
                    } else if roots.is_empty() {
                        list_col = list_col.push(
                            text(empty_message)
                                .size(scaled_font_pt(13.0, font_scale))
                                .color(p.text_muted)
                                .boxed(),
                        );
                        if let Some(act) = empty_action {
                            list_col = list_col.push(crate::toolbar::toolbar_button_scaled(
                                act.label,
                                &p,
                                ctx.ui_font_size,
                                act.on_click,
                            ));
                        }
                    } else if !roots.is_empty() {
                    let stream_avail_w = (vp_w - 32.0).max(220.0);
                    let total_items = roots.len();
                    let focused_vis_idx = page.focus_item_key.and_then(|fk| {
                        roots.iter().position(|n| node_contains_key(n, fk))
                    });

                    let mut vcol =
                        KeyedVirtualColumn::new(Arc::clone(&measured_cache), geometry_key)
                            .spacing(8.0)
                            .padding(0.0)
                            .cache_item_layouts(false);

                    mount_virtual_stream_slice(
                        &mut vcol,
                        VirtualSliceMountSpec {
                            stream,
                            cache: &measured_cache,
                            geometry_key,
                            len: total_items,
                            focused_vis_idx,
                            spacing: 8.0,
                            unvirtualized: total_items <= 20,
                            skip_premeasure_below_threshold: false,
                            viewport_height_override: Some(vp_h),
                        },
                        |idx| roots[idx].item_key,
                        |idx, _exact| {
                            let wt = resolve_iced_nested_widths(
                                &roots[idx],
                                stream_avail_w,
                                max_visual_depth,
                                IcedCardMeasureCtx {
                                    viewport_height: vp_h,
                                    font_scale,
                                    for_screenshot: false,
                                    media_cache: Some(media_cache),
                                },
                            );
                            (
                                wt.outer_width,
                                120.0
                                    + roots[idx]
                                        .spec
                                        .estimate_body_blocks_embed_height(font_scale, false),
                            )
                        },
                        |idx, _| {
                            render_standard_nested_node(
                                &roots[idx],
                                None,
                                prefix,
                                tab_id,
                                0,
                                max_visual_depth,
                                stream_avail_w,
                                vp_h,
                                font_scale,
                                false,
                                &p,
                                ctx.hint_mode,
                                Some((media_cache, &ctx)),
                                hover_channel.as_ref(),
                            )
                        },
                    );
                    list_col = list_col.push(vcol.into_element());

                    if let Some(ref lm) = load_more {
                        list_col = list_col.push(render_load_more_button(lm, font_scale, &p));
                    }
                }

                let on_scroll = Arc::clone(&on_scroll_cb);
                crate::scroll_ops::autoscroll_scrollable_keyed(
                    tab_id,
                    iced::widget::scrollable(list_col)
                        .id(scroller_id)
                        .smooth_scroll(self.scroll_prefs.smooth_wheel)
                        .height(Length::Fill)
                        .width(Length::Fill)
                        .on_scroll(move |ev| {
                            let y = ev.viewport.absolute_offset().y;
                            let w = ev.viewport.bounds.width;
                            let h = ev.viewport.bounds.height;
                            let ch = ev.viewport.content.height;
                            if (y - prev_scroll).abs() > 2.0
                                || (w - prev_vp_w).abs() > 1.0
                                || (h - prev_vp_h).abs() > 1.0
                                || (ch - prev_content_h).abs() > 16.0
                            {
                                Some(on_scroll(tab_id, w, h, y, ch))
                            } else {
                                None
                            }
                        }),
                )
                }
            }
        };

        let body_el = if let Some(h) = page_header {
            column![h, main_body_el]
                .spacing(6)
                .width(Length::Fill)
                .height(Length::Fill)
                .boxed()
        } else {
            main_body_el
        };
        let page_el = PageLayout::view(toolbar_el, body_el, &p);
        let overlay_enabled = ctx.quote_hover_preview
            && ctx.hint_mode.is_none()
            && !hover_previews.is_empty();
        // Always keep `QuoteHoverPreviewOverlay` mounted at the root so toggling modals,
        // `HintMode`, or `quote_hover_preview` never flips the root widget tag in `Tree::diff`.
        crate::quote_hover_preview::QuoteHoverPreviewOverlay::new(
            page_el,
            self.hover_channel.clone(),
            tab_id,
            overlay_enabled,
            p,
            font_scale,
            Some(media_cache),
            move |key| hover_previews.get(key).cloned(),
        )
        .boxed()
    }
}

fn node_contains_key<M>(node: &NestedCardNode<StreamCardSpec<M>>, key: u64) -> bool {
    if node.item_key == key {
        return true;
    }
    node.children.iter().any(|c| node_contains_key(c, key))
}

fn centered_empty_state<'a, M: Clone + 'a>(
    msg: String,
    action: Option<scry_core::StreamEmptyActionSpec<M>>,
    font_scale: f32,
    ui_font_size: u16,
    p: &AppPalette,
) -> Element<'a, M> {
    let mut col: iced::widget::Column<Element<'a, M>> = column![
        text(msg)
            .size(scaled_font_pt(13.5, font_scale))
            .color(p.text_muted)
            .boxed(),
    ]
    .spacing(10)
    .align_x(Alignment::Center);
    if let Some(act) = action {
        col = col.push(crate::toolbar::toolbar_button_scaled(
            act.label,
            p,
            ui_font_size,
            act.on_click,
        ));
    }
    container(col)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .padding(24)
        .boxed()
}

fn build_header_banners<'a, M: 'a>(
    auth_banner: Option<Element<'a, M>>,
    error_banner: Option<Element<'a, M>>,
) -> Option<Element<'a, M>> {
    match (auth_banner, error_banner) {
        (None, None) => None,
        (Some(a), None) => Some(container(a).padding([8, 12]).width(Length::Fill).boxed()),
        (None, Some(e)) => Some(container(e).padding([8, 12]).width(Length::Fill).boxed()),
        (Some(a), Some(e)) => Some(
            container(column![a, e].spacing(8).width(Length::Fill))
                .padding([8, 12])
                .width(Length::Fill)
                .boxed(),
        ),
    }
}

fn render_load_more_button<'a, M: Clone + 'a>(
    lm: &StreamLoadMoreSpec<M>,
    font_scale: f32,
    p: &AppPalette,
) -> Element<'a, M> {
    let palette = *p;
    let is_focused = lm.is_focused;
    let label = if lm.is_loading {
        "Loading...".to_string()
    } else {
        lm.label.clone()
    };
    let mut btn = button(text(label).size(scaled_font_pt(12.5, font_scale)).color(p.text_primary))
        .padding([8, 16])
        .style(move |_, status| {
            let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
            button::Style {
                background: Some(iced::Background::Color(if hovered {
                    palette.bg_card_hover
                } else {
                    palette.bg_card
                })),
                text_color: palette.text_primary,
                border: iced::Border {
                    color: if is_focused {
                        palette.accent
                    } else {
                        palette.border_subtle
                    },
                    width: if is_focused { 2.0 } else { 1.0 },
                    radius: 6.0.into(),
                },
                ..Default::default()
            }
        });
    if !lm.is_loading {
        btn = btn.on_press(lm.on_click.clone());
    }
    container(btn).padding([6, 0]).boxed()
}

fn inject_inline_span_hint_badges<M: Clone>(
    spans: &[scry_core::RichTextSpan<M>],
    hint_mode: Option<&HintModeState>,
    for_screenshot: bool,
    hint_id_for_link: impl Fn(usize) -> String,
) -> Option<Vec<scry_core::RichTextSpan<M>>> {
    if for_screenshot {
        return None;
    }
    hint_mode.filter(|hm| hm.active).map(|hm| {
        let mut out = Vec::with_capacity(spans.len() + 4);
        let mut link_idx = 0usize;
        for span in spans {
            if span.link.is_some() {
                let hid = hint_id_for_link(link_idx);
                if let Some(badge) = hm.badge_for(&hid) {
                    out.push(scry_core::RichTextSpan {
                        text: format!("[{}] ", badge.label),
                        style: if badge.is_dimmed {
                            scry_core::RichTextStyle::Muted
                        } else {
                            scry_core::RichTextStyle::Callout
                        },
                        bold: !badge.is_dimmed,
                        underline: false,
                        highlight: false,
                        is_parent_ref: false,
                        link: None,
                        hover_preview_key: None,
                    });
                }
                link_idx += 1;
            }
            out.push(span.clone());
        }
        out
    })
}

/// Media rendering parameters for [`render_standard_standalone_card`] and
/// `build_standard_universal_card`, decoupling media rendering from `&PluginViewContext`.
#[derive(Clone, Copy)]
pub struct StandardIcedMediaCtx<'m> {
    pub media_cache: &'m MediaCache,
    pub image_scaling_mode: scry_core::ImageScalingMode,
    pub scale_factor: f32,
    pub smooth_wheel: bool,
    pub modifiers: iced::keyboard::Modifiers,
    pub for_screenshot: bool,
}

impl<'m> StandardIcedMediaCtx<'m> {
    pub fn from_plugin_ctx(
        media_cache: &'m MediaCache,
        view_ctx: &PluginViewContext<'_>,
    ) -> Self {
        Self {
            media_cache,
            image_scaling_mode: view_ctx.image_scaling_mode,
            scale_factor: view_ctx.scale_factor,
            smooth_wheel: view_ctx.smooth_wheel_scrolling,
            modifiers: view_ctx.modifiers,
            for_screenshot: false,
        }
    }
}

/// Optional widget-ID and media-tab overrides for callers (such as `UnifiedFeed` or `XPlugin`)
/// that render a standalone [`StreamCardSpec`] through [`render_standard_standalone_card`] while
/// preserving existing integration-test widget IDs.
#[derive(Default)]
pub struct StandardIcedCardOverrides {
    pub card_id: Option<Id>,
    pub first_header_chip_id: Option<Id>,
    pub first_right_header_pill_id: Option<Id>,
    /// When `Some(opt_tid)`, overrides the `tab_id` passed to `CardMedia` / `CardMediaGrid`.
    pub media_tab_id: Option<Option<TabId>>,
    /// Optional explicit outer width override (for callers that already computed `outer_w`).
    pub outer_width_override: Option<f32>,
}

#[allow(clippy::too_many_arguments)]
fn build_standard_universal_card<'a, M: Clone + 'static>(
    spec: &StreamCardSpec<M>,
    card_idx: usize,
    prefix: &str,
    tab_id: TabId,
    outer_w: f32,
    viewport_height: f32,
    padding: CardPadding,
    bg_override: Option<iced::Color>,
    semantic_border: Option<(iced::Color, f32)>,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&HintModeState>,
    media_ctx: Option<StandardIcedMediaCtx<'_>>,
    hover_channel: Option<&crate::quote_hover_preview::QuoteHoverChannel>,
    overrides: &StandardIcedCardOverrides,
) -> UniversalCard<'a, M> {
    let palette = *p;
    let pill_bg = if bg_override.is_none() && card_idx % 2 == 1 {
        palette.bg_card
    } else {
        palette.bg_card_alt
    };
    let card_width = if spec.width_mode == CardWidthMode::Expand {
        Length::Fill
    } else {
        Length::Fixed(outer_w)
    };
    let resolved_border = semantic_border.or_else(|| {
        spec.border_tone
            .map(|(tone, width)| (tone_color(tone, &palette), width))
    });
    let mut card = UniversalCard::new(card_idx, &palette)
        .width(card_width)
        .padding(card_padding_to_iced(padding))
        .font_scale(font_scale)
        .focused(spec.is_focused && !for_screenshot)
        .matched(spec.is_matched && !for_screenshot)
        .pointer_cursor(!for_screenshot && spec.on_click.is_some())
        .for_screenshot(for_screenshot)
        .background_override(bg_override)
        .semantic_border(resolved_border);
    if !for_screenshot {
        if let Some(mctx) = media_ctx {
            card = card.modifiers(mctx.modifiers);
        }
        let cid = overrides.card_id.clone().unwrap_or_else(|| {
            if !spec.nested_path.is_empty() {
                standard_nested_card_id(prefix, tab_id, &spec.nested_path)
            } else {
                standard_card_id(prefix, tab_id, spec.item_key)
            }
        });
        let bid = if !spec.nested_path.is_empty() {
            standard_nested_body_id(prefix, tab_id, &spec.nested_path)
        } else {
            standard_body_id(prefix, tab_id, spec.item_key)
        };
        card = card.id(cid).body_id(bid);
    }

    if spec.is_filtered_stub && spec.filtered_stub_reason.is_some() {
        let stub_spec = CollapsedCardStubSpec::new(
            spec.filtered_stub_label
                .as_deref()
                .unwrap_or("Filtered item"),
            spec.filtered_stub_reason
                .as_deref()
                .map(std::borrow::Cow::Borrowed),
        );
        if !for_screenshot && let Some(ref msg) = spec.on_reveal_stub {
            return card.semantic_border(None).collapsed_stub(stub_spec, msg.clone());
        }
        let icon_px = scaled_font_pt(12.0, font_scale);
        let mut compact_pad = padding;
        compact_pad.top = 6.0;
        compact_pad.bottom = 6.0;
        return card
            .semantic_border(None)
            .compact(true)
            .padding(card_padding_to_iced(compact_pad))
            .body(
            row![
                crate::icons::icon(scry_core::IconId::VolumeXmark, icon_px, palette.text_muted),
                text(stub_spec.format_label())
                    .size(icon_px)
                    .color(palette.text_muted)
                    .boxed(),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .boxed(),
        );
    }

    if !for_screenshot {
        if let Some(ref msg) = spec.on_toggle_select {
            card = card.selectable(spec.is_selected, msg.clone());
        }
        if let Some(ref msg) = spec.on_collapse_stub {
            card = card.expanded_filter_stub(msg.clone());
        }
    }

    for (chip_idx, chip) in spec.header_chips.iter().enumerate() {
        let chip_el: Element<'a, M> = if chip.is_pill {
            if let Some(ptone) = chip.pill_tone {
                let tc = tone_color(ptone, &palette);
                let sz = scaled_font_pt(11.0, font_scale);
                let mut inner: Vec<Element<'a, M>> = Vec::with_capacity(2);
                if let Some(ic) = chip.icon {
                    inner.push(crate::icons::icon(ic, sz, tc));
                }
                if !chip.text.is_empty() {
                    inner.push(
                        text(chip.text.clone())
                            .size(sz)
                            .wrapping(iced::widget::text::Wrapping::None)
                            .color(tc)
                            .boxed(),
                    );
                }
                let content = row(inner).spacing(4).align_y(Alignment::Center).boxed();
                if !for_screenshot && let Some(ref msg) = chip.on_click {
                    button(content)
                        .padding([2, 6])
                        .style(move |_, status| {
                            let hovered = matches!(status, button::Status::Hovered);
                            button::Style {
                                background: Some(
                                    if hovered {
                                        palette.bg_card_hover
                                    } else {
                                        palette.bg_card_alt
                                    }
                                    .into(),
                                ),
                                text_color: tc,
                                border: iced::Border {
                                    color: tc,
                                    width: 1.0,
                                    radius: 4.0.into(),
                                },
                                ..Default::default()
                            }
                        })
                        .on_press(msg.clone())
                        .boxed()
                } else {
                    container(content)
                        .padding([2, 6])
                        .style(move |_| container::Style {
                            background: Some(palette.bg_card_alt.into()),
                            border: iced::Border {
                                color: tc,
                                width: 1.0,
                                radius: 4.0.into(),
                            },
                            ..Default::default()
                        })
                        .boxed()
                }
            } else if !for_screenshot && let Some(ref msg) = chip.on_click {
                universal_card_clickable_pill_scaled(
                    chip.text.clone(),
                    font_scale,
                    msg.clone(),
                    &palette,
                )
            } else {
                universal_card_pill_scaled(chip.text.clone(), font_scale, &palette)
            }
        } else {
            let col = tone_color(chip.tone, &palette);
            let sz = scaled_font_pt(12.0, font_scale);
            if !for_screenshot && !chip.highlight_ranges.is_empty() && chip.on_click.is_none() {
                let mut base = scry_core::RichTextSpan::<iced::Never>::plain(chip.text.clone());
                base.bold = chip.bold;
                let spans = scry_core::split_spans_with_match_ranges(
                    vec![base],
                    &chip.highlight_ranges,
                );
                let built =
                    crate::rich_text::build_iced_rich_text_spans(&spans, col, &palette, false);
                iced::widget::rich_text(built)
                    .on_link_click(iced::never)
                    .size(sz)
                    .color(col)
                    .selectable(true)
                    .boxed()
            } else {
                let mut parts: Vec<Element<'a, M>> = Vec::with_capacity(2);
                if let Some(ic) = chip.icon {
                    parts.push(crate::icons::icon(ic, sz, col));
                }
                if !chip.text.is_empty() {
                    let mut lbl = text(chip.text.clone()).size(sz).color(col);
                    if chip.bold {
                        lbl = lbl.font(iced::Font {
                            weight: iced::font::Weight::Bold,
                            ..iced::Font::DEFAULT
                        });
                    }
                    parts.push(lbl.boxed());
                }
                let content: Element<'a, M> = if parts.len() == 1 {
                    parts.pop().unwrap_or_else(|| text("").boxed())
                } else {
                    row(parts).spacing(4).align_y(Alignment::Center).boxed()
                };
                if !for_screenshot && let Some(ref msg) = chip.on_click {
                    button(content)
                        .padding([1, 4])
                        .style(move |_, status| {
                            let hovered = matches!(status, button::Status::Hovered);
                            button::Style {
                                background: hovered
                                    .then_some(iced::Background::Color(palette.bg_card_hover)),
                                text_color: col,
                                border: iced::Border {
                                    radius: 3.0.into(),
                                    ..Default::default()
                                },
                                ..Default::default()
                            }
                        })
                        .on_press(msg.clone())
                        .boxed()
                } else {
                    content
                }
            }
        };
        let chip_el = if !for_screenshot
            && chip_idx == 0
            && let Some(ref cid) = overrides.first_header_chip_id
        {
            container(chip_el).id(cid.clone()).boxed()
        } else {
            chip_el
        };
        card = card.push_header_item(chip_el);
    }

    if !for_screenshot {
        for (pill_idx, pill) in spec.right_header_pills.iter().enumerate() {
            if let Some(ref hid) = pill.hint_id
                && let Some(badge) = hint_mode.and_then(|hm| hm.badge_for(hid))
            {
                card = card.push_right_header_item(crate::hint_mode::view_hint_badge(
                    badge, &palette,
                ));
            }
            let btn = if pill.ghost || pill.icon.is_some() {
                render_iced_stream_pill(
                    pill,
                    pill_bg,
                    font_scale,
                    false,
                    &palette,
                    hover_channel,
                )
            } else {
                let b = universal_card_action_button_scaled(
                    pill.label.clone(),
                    font_scale,
                    pill.on_click.clone(),
                    &palette,
                );
                if let Some(ref mid) = pill.on_middle_click {
                    mouse_area(b).on_middle_press(mid.clone()).boxed()
                } else {
                    b
                }
            };
            let btn = if pill_idx == 0
                && let Some(ref bid) = overrides.first_right_header_pill_id
            {
                container(btn).id(bid.clone()).boxed()
            } else {
                btn
            };
            card = card.push_right_header_item(btn);
        }
    }

    for sub_line in &spec.sub_headers {
        let col = if sub_line.is_active {
            palette.accent
        } else {
            tone_color(sub_line.tone, &palette)
        };
        let sz = scaled_font_pt(11.5, font_scale);
        let mut parts: Vec<Element<'a, M>> = Vec::with_capacity(2);
        if let Some(ic) = sub_line.icon {
            parts.push(crate::icons::icon(ic, sz, col));
        }
        parts.push(text(sub_line.text.clone()).size(sz).color(col).boxed());
        let content = row(parts).spacing(4).align_y(Alignment::Center).boxed();
        let el = if !for_screenshot && let Some(ref msg) = sub_line.on_click {
            let active = sub_line.is_active;
            button(content)
                .padding([2, 6])
                .style(move |_, status| {
                    let hovered = matches!(status, button::Status::Hovered);
                    button::Style {
                        background: Some(
                            if hovered {
                                palette.bg_card_hover
                            } else if active {
                                palette.bg_card_alt
                            } else {
                                iced::Color::TRANSPARENT
                            }
                            .into(),
                        ),
                        text_color: col,
                        border: iced::Border {
                            color: if active || hovered {
                                palette.accent
                            } else {
                                iced::Color::TRANSPARENT
                            },
                            width: if active || hovered { 1.0 } else { 0.0 },
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    }
                })
                .on_press(msg.clone())
                .boxed()
        } else {
            content
        };
        card = card.push_sub_header(el);
    }

    if !spec.pills_row.is_empty() {
        let mut prow: Vec<Element<'a, M>> = Vec::with_capacity(spec.pills_row.len() + 1);
        if let Some(ref lbl) = spec.pills_row_label
            && !lbl.is_empty()
        {
            prow.push(
                text(lbl.clone())
                    .size(scaled_font_pt(11.0, font_scale))
                    .color(palette.text_muted)
                    .boxed(),
            );
        }
        for pill in &spec.pills_row {
            if !for_screenshot
                && let Some(ref hid) = pill.hint_id
                && let Some(badge) = hint_mode.and_then(|hm| hm.badge_for(hid))
            {
                prow.push(crate::hint_mode::view_hint_badge(badge, &palette));
            }
            prow.push(render_iced_stream_pill(
                pill,
                pill_bg,
                font_scale,
                for_screenshot,
                &palette,
                hover_channel,
            ));
        }
        card = card.pills_row(
            row(prow)
                .spacing(6)
                .align_y(Alignment::Center)
                .wrap()
                .boxed(),
        );
    }

    if spec.is_filtered_stub {
        let stub_text = spec
            .filtered_stub_label
            .clone()
            .unwrap_or_else(|| "Click to reveal filtered item".to_string());
        let lbl = text(stub_text)
            .size(scaled_font_pt(12.0, font_scale))
            .color(palette.text_muted);
        let el: Element<'a, M> = if !for_screenshot && let Some(ref msg) = spec.on_reveal_stub {
            button(lbl)
                .padding([4, 8])
                .style(move |_, _| button::Style {
                    background: Some(iced::Background::Color(palette.bg_surface)),
                    text_color: palette.text_muted,
                    border: iced::Border {
                        color: palette.border_subtle,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                })
                .on_press(msg.clone())
                .boxed()
        } else {
            lbl.boxed()
        };
        card = card.body(el);
    } else {
        let card_hint_badge = (!for_screenshot)
            .then(|| {
                let hid = stream_card_hint_id(prefix, spec.item_key);
                hint_mode.and_then(|hm| hm.badge_for(&hid))
            })
            .flatten();
        if card_hint_badge.is_some()
            || spec.title.is_some()
            || !spec.body_spans.is_empty()
            || !spec.body_blocks.is_empty()
            || spec.callout.is_some()
            || spec.poll.is_some()
            || spec.quoted_card.is_some()
            || !spec.media_pills.is_empty()
            || !spec.embeds.is_empty()
            || (!for_screenshot && spec.inline_banner.is_some())
        {
            let text_color = if spec.dimmed {
                palette.text_muted
            } else {
                palette.text_primary
            };
            let mut body_col: iced::widget::Column<Element<'a, M>> =
                column![].spacing(6).width(Length::Fill);
        if let Some((ref title, ref on_title_click)) = spec.title
            && !title.is_empty()
        {
            let title_font = iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            };
            let lbl: Element<'a, M> = iced::widget::rich_text([iced::widget::span(title.clone())
                .color(text_color)
                .font(title_font)])
            .on_link_click(iced::never)
            .size(scaled_font_pt(13.5, font_scale))
            .selectable(!for_screenshot)
            .boxed();
            let title_el: Element<'a, M> = if !for_screenshot && let Some(msg) = on_title_click {
                crate::rich_text::link_yielding_click_area(lbl, Some(msg.clone()))
            } else {
                lbl
            };
            if let Some(badge) = card_hint_badge {
                body_col = body_col.push(
                    row![crate::hint_mode::view_hint_badge(badge, &palette), title_el]
                        .spacing(6)
                        .align_y(Alignment::Center)
                        .boxed(),
                );
            } else {
                body_col = body_col.push(title_el);
            }
        } else if let Some(badge) = card_hint_badge {
            body_col = body_col.push(crate::hint_mode::view_hint_badge(badge, &palette));
        }
        if !spec.body_blocks.is_empty() {
            let embed_opts = crate::link_embed::LinkEmbedRenderOptions::new(&palette, font_scale)
                .for_screenshot(for_screenshot)
                .with_hint_mode(hint_mode)
                .with_media_cache(media_ctx.map(|m| m.media_cache));
            let mut link_idx_offset = 0usize;
            for block in &spec.body_blocks {
                match block {
                    scry_core::BodyBlock::Text(spans) => {
                        if !spans.is_empty() {
                            let base_offset = link_idx_offset;
                            let link_count = spans.iter().filter(|s| s.link.is_some()).count();
                            let hinted_spans = inject_inline_span_hint_badges(
                                spans,
                                hint_mode,
                                for_screenshot,
                                |idx| stream_span_hint_id(prefix, spec.item_key, base_offset + idx),
                            );
                            link_idx_offset += link_count;
                            let spans_ref = hinted_spans.as_deref().unwrap_or(spans);
                            let rt = crate::rich_text::render_rich_text_spans_with_hover(
                                spans_ref,
                                scaled_font_pt(13.0, font_scale),
                                text_color,
                                &palette,
                                !for_screenshot,
                                for_screenshot,
                                hover_channel.cloned(),
                                |m: M| m,
                            );
                            body_col = body_col.push(rt);
                        }
                    }
                    scry_core::BodyBlock::LinkEmbed(embed_spec) => {
                        if let Some(el) =
                            crate::link_embed::view_link_embed(embed_spec, &embed_opts)
                        {
                            body_col = body_col.push(el);
                        }
                    }
                }
            }
        } else if !spec.body_spans.is_empty() {
            let hinted_spans = inject_inline_span_hint_badges(
                &spec.body_spans,
                hint_mode,
                for_screenshot,
                |link_idx| stream_span_hint_id(prefix, spec.item_key, link_idx),
            );
            let spans_ref = hinted_spans.as_deref().unwrap_or(&spec.body_spans);
            let rt = crate::rich_text::render_rich_text_spans_with_hover(
                spans_ref,
                scaled_font_pt(13.0, font_scale),
                text_color,
                &palette,
                !for_screenshot,
                for_screenshot,
                hover_channel.cloned(),
                |m: M| m,
            );
            body_col = body_col.push(rt);
        }
        if let Some(ref callout) = spec.callout {
            let hdr_sz = scaled_font_pt(11.5, font_scale);
            let mut chdr: iced::widget::Row<Element<'a, M>> =
                row![].spacing(6).align_y(Alignment::Center);
            if let Some(icon_id) = callout.icon {
                chdr = chdr.push(crate::icons::icon(icon_id, hdr_sz, palette.accent));
            }
            chdr = chdr.push(
                text(callout.title.clone())
                    .size(hdr_sz)
                    .font(iced::Font {
                        weight: iced::font::Weight::Bold,
                        ..iced::Font::DEFAULT
                    })
                    .color(palette.text_secondary)
                    .boxed(),
            );
            let mut ccol: iced::widget::Column<Element<'a, M>> =
                column![chdr.boxed()].spacing(4).width(Length::Fill);
            if !callout.body_spans.is_empty() {
                let mapped: Vec<scry_core::RichTextSpan<M>> = callout
                    .body_spans
                    .iter()
                    .map(|s| scry_core::RichTextSpan {
                        text: s.text.clone(),
                        style: s.style,
                        bold: s.bold,
                        underline: s.underline,
                        highlight: s.highlight,
                        is_parent_ref: s.is_parent_ref,
                        link: None,
                        hover_preview_key: None,
                    })
                    .collect();
                ccol = ccol.push(crate::rich_text::render_rich_text_spans_with_hover(
                    &mapped,
                    scaled_font_pt(12.0, font_scale),
                    text_color,
                    &palette,
                    false,
                    for_screenshot,
                    None,
                    |m: M| m,
                ));
            }
            let cbox = container(ccol)
                .width(Length::Fill)
                .padding([7, 10])
                .style(move |_| container::Style {
                    background: Some(palette.bg_input.into()),
                    text_color: Some(palette.text_primary),
                    border: iced::Border {
                        color: palette.border_color,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                })
                .boxed();
            body_col = body_col.push(cbox);
        }
        if let Some(ref poll) = spec.poll
            && !poll.options.is_empty()
        {
            let mut pcol: iced::widget::Column<Element<'a, M>> =
                column![].spacing(4).width(Length::Fill);
            for opt in &poll.options {
                pcol = pcol.push(
                    container(
                        text(opt.clone())
                            .size(scaled_font_pt(12.0, font_scale))
                            .color(palette.text_primary),
                    )
                    .width(Length::Fill)
                    .padding([4, 8])
                    .style(move |_| container::Style {
                        background: Some(palette.bg_surface.into()),
                        border: iced::Border {
                            color: palette.border_subtle,
                            width: 1.0,
                            radius: 4.0.into(),
                        },
                        ..Default::default()
                    })
                    .boxed(),
                );
            }
            if !poll.summary.is_empty() {
                pcol = pcol.push(
                    row![
                        crate::icons::icon(
                            scry_core::IconId::ChartColumn,
                            scaled_font_pt(11.0, font_scale),
                            palette.text_muted,
                        ),
                        text(poll.summary.clone())
                            .size(scaled_font_pt(11.0, font_scale))
                            .color(palette.text_muted)
                            .boxed(),
                    ]
                    .spacing(4)
                    .align_y(Alignment::Center)
                    .boxed(),
                );
            }
            body_col = body_col.push(pcol.boxed());
        }
        if let Some(ref q) = spec.quoted_card {
            let mut qcol: iced::widget::Column<Element<'a, M>> =
                column![].spacing(4).width(Length::Fill);
            let mut qhdr: iced::widget::Row<Element<'a, M>> =
                row![].spacing(6).align_y(Alignment::Center);
            if !for_screenshot
                && q.on_click.is_some()
                && let Some(badge) =
                    hint_mode.and_then(|hm| hm.badge_for(&stream_quoted_card_hint_id(prefix, spec.item_key)))
            {
                qhdr = qhdr.push(crate::hint_mode::view_hint_badge(badge, &palette));
            }
            qhdr = qhdr.push(
                text(q.author_label.clone())
                    .size(scaled_font_pt(11.5, font_scale))
                    .color(palette.text_secondary)
                    .font(iced::Font {
                        weight: iced::font::Weight::Bold,
                        ..iced::Font::DEFAULT
                    })
                    .boxed(),
            );
            if !q.timestamp_label.is_empty() {
                qhdr = qhdr.push(
                    text(q.timestamp_label.clone())
                        .size(scaled_font_pt(11.0, font_scale))
                        .color(palette.text_muted)
                        .boxed(),
                );
            }
            qcol = qcol.push(qhdr.boxed());
            if !q.body_spans.is_empty() {
                let hinted_q_spans = inject_inline_span_hint_badges(
                    &q.body_spans,
                    hint_mode,
                    for_screenshot,
                    |q_link_idx| stream_quoted_span_hint_id(prefix, spec.item_key, q_link_idx),
                );
                let q_spans_ref = hinted_q_spans.as_deref().unwrap_or(&q.body_spans);
                qcol = qcol.push(crate::rich_text::render_rich_text_spans_with_hover(
                    q_spans_ref,
                    scaled_font_pt(12.0, font_scale),
                    text_color,
                    &palette,
                    !for_screenshot,
                    for_screenshot,
                    hover_channel.cloned(),
                    |m: M| m,
                ));
            }
            if !q.media_tiles.is_empty() {
                let count = q.media_tiles.len().min(4);
                let tile_w = match count {
                    1 => 180.0_f32,
                    2 => 136.0_f32,
                    _ => 100.0_f32,
                };
                let tile_h = 110.0_f32;
                let mut mrow: Vec<Element<'a, M>> = Vec::with_capacity(count);
                for mt in q.media_tiles.iter().take(4) {
                    let placeholder = |content: Element<'a, M>| {
                        container(content)
                            .width(Length::Fixed(tile_w))
                            .height(Length::Fixed(tile_h))
                            .align_x(Alignment::Center)
                            .align_y(Alignment::Center)
                            .style(move |_| container::Style {
                                background: Some(palette.bg_input.into()),
                                border: iced::Border {
                                    color: palette.border_subtle,
                                    width: 1.0,
                                    radius: 4.0.into(),
                                },
                                ..Default::default()
                            })
                            .boxed()
                    };
                    let tile_el: Element<'a, M> = if mt.sensitive_blurred {
                        placeholder(
                            row![
                                crate::icons::icon(
                                    scry_core::IconId::EyeSlash,
                                    13.0,
                                    palette.text_muted
                                ),
                                text("Sensitive")
                                    .size(scaled_font_pt(11.0, font_scale))
                                    .color(palette.text_muted),
                            ]
                            .spacing(4)
                            .align_y(Alignment::Center)
                            .boxed(),
                        )
                    } else if let (Some(tk), Some(mc)) =
                        (mt.thumbnail.as_ref(), media_ctx.as_ref())
                    {
                        let handle = if for_screenshot {
                            mc.media_cache.resolve_handle_ref(tk)
                        } else {
                            mc.media_cache.resolve_handle_ref_nonblocking(tk)
                        };
                        let img_el: Element<'a, M> = iced::widget::image(handle)
                            .width(Length::Fixed(tile_w))
                            .height(Length::Fixed(tile_h))
                            .content_fit(iced::ContentFit::Cover)
                            .boxed();
                        if mt.is_video {
                            iced::widget::stack![
                                img_el,
                                container(
                                    container(crate::icons::icon(
                                        scry_core::IconId::Play,
                                        12.0,
                                        iced::Color::WHITE,
                                    ))
                                    .padding([4, 6])
                                    .style(|_| container::Style {
                                        background: Some(
                                            iced::Color::from_rgba(0.0, 0.0, 0.0, 0.65).into()
                                        ),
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
                        let icon_id = if mt.is_video {
                            scry_core::IconId::Play
                        } else {
                            scry_core::IconId::Image
                        };
                        placeholder(crate::icons::icon(icon_id, 14.0, palette.text_muted))
                    };
                    mrow.push(tile_el);
                }
                qcol = qcol.push(
                    row(mrow)
                        .spacing(6)
                        .align_y(Alignment::Center)
                        .wrap()
                        .boxed(),
                );
            }
            if let Some(ref meta) = q.meta_label
                && !meta.is_empty()
            {
                qcol = qcol.push(
                    text(meta.clone())
                        .size(scaled_font_pt(11.0, font_scale))
                        .color(palette.text_muted)
                        .boxed(),
                );
            }
            let qbox = container(qcol)
                .width(Length::Fill)
                .padding([6, 8])
                .style(move |_| container::Style {
                    background: Some(crate::universal_card::nested_card_surface(&palette, false).into()),
                    border: iced::Border {
                        color: palette.border_subtle,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                })
                .boxed();
            let qel = if !for_screenshot && let Some(ref msg) = q.on_click {
                crate::rich_text::link_yielding_click_area(qbox, Some(msg.clone()))
            } else {
                qbox
            };
            body_col = body_col.push(qel);
        }
        if !spec.media_pills.is_empty() {
            let mut mrow: iced::widget::Row<Element<'a, M>> =
                row![].spacing(6).align_y(Alignment::Center);
            for mp in &spec.media_pills {
                let col = if mp.is_expanded {
                    palette.accent
                } else {
                    palette.text_secondary
                };
                let lbl = text(mp.label.clone())
                    .size(scaled_font_pt(11.5, font_scale))
                    .color(col);
                if !for_screenshot && let Some(ref msg) = mp.on_click {
                    mrow = mrow.push(
                        button(lbl)
                            .padding([3, 7])
                            .style(move |_, status| {
                                let hovered = matches!(status, button::Status::Hovered);
                                button::Style {
                                    background: Some(iced::Background::Color(if hovered {
                                        palette.bg_card_hover
                                    } else {
                                        pill_bg
                                    })),
                                    text_color: col,
                                    border: iced::Border {
                                        color: if hovered {
                                            palette.accent
                                        } else {
                                            palette.border_subtle
                                        },
                                        width: 1.0,
                                        radius: 4.0.into(),
                                    },
                                    ..Default::default()
                                }
                            })
                            .on_press(msg.clone())
                            .boxed(),
                    );
                } else {
                    mrow = mrow.push(lbl.boxed());
                }
            }
            body_col = body_col.push(mrow.boxed());
        }
        if !spec.embeds.is_empty() {
            let mut erow: iced::widget::Row<Element<'a, M>> =
                row![].spacing(6).align_y(Alignment::Center);
            for (embed_idx, emb) in spec.embeds.iter().enumerate() {
                let lbl = text(emb.label.clone())
                    .size(scaled_font_pt(11.5, font_scale))
                    .color(palette.accent);
                if !for_screenshot && let Some(ref msg) = emb.on_click {
                    erow = erow.push(
                        button(lbl)
                            .padding([3, 7])
                            .style(move |_, status| {
                                let hovered = matches!(status, button::Status::Hovered);
                                button::Style {
                                    background: Some(iced::Background::Color(if hovered {
                                        palette.bg_card_hover
                                    } else {
                                        pill_bg
                                    })),
                                    text_color: palette.accent,
                                    border: iced::Border {
                                        color: if hovered {
                                            palette.accent
                                        } else {
                                            palette.border_subtle
                                        },
                                        width: 1.0,
                                        radius: 4.0.into(),
                                    },
                                    ..Default::default()
                                }
                            })
                            .on_press(msg.clone())
                            .boxed(),
                    );
                    if let Some(badge) = hint_mode
                        .and_then(|hm| hm.badge_for(&stream_embed_hint_id(prefix, spec.item_key, embed_idx)))
                    {
                        erow = erow.push(crate::hint_mode::view_hint_badge(badge, &palette));
                    }
                } else {
                    erow = erow.push(lbl.boxed());
                }
            }
            body_col = body_col.push(erow.boxed());
        }
        if !for_screenshot && let Some(ref banner) = spec.inline_banner {
            let bcol = tone_color(banner.tone, &palette);
            let mut brow: Vec<Element<'a, M>> = Vec::with_capacity(banner.actions.len() + 1);
            brow.push(
                text(banner.prompt.clone())
                    .size(scaled_font_pt(11.5, font_scale))
                    .color(bcol)
                    .boxed(),
            );
            for act in &banner.actions {
                brow.push(render_iced_stream_pill(
                    act,
                    pill_bg,
                    font_scale,
                    false,
                    &palette,
                    hover_channel,
                ));
            }
            body_col = body_col.push(
                container(
                    row(brow)
                        .spacing(6)
                        .align_y(Alignment::Center)
                        .wrap(),
                )
                .width(Length::Fill)
                .padding([6, 8])
                .style(move |_| container::Style {
                    background: Some(palette.bg_surface.into()),
                    border: iced::Border {
                        color: bcol,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                })
                .boxed(),
            );
        }
        card = card.body(body_col.boxed());
        }
    }

    if let Some(ref grid) = spec.media_grid
        && !grid.tiles.is_empty()
        && let Some(mctx) = media_ctx
    {
        let inner_w = (outer_w - padding.left - padding.right - 4.0).max(200.0);
        let max_exp_h = spec.effective_max_expanded_height(viewport_height, for_screenshot);
        let media_tid = overrides.media_tab_id.unwrap_or(Some(tab_id));
        match grid.layout {
            StreamMediaLayout::PostBodyGrid => {
                let mut card_grid = CardMediaGrid::for_item(spec.item_key)
                    .tab_id(media_tid)
                    .layout_bounds(inner_w, max_exp_h)
                    .after_body(true)
                    .image_scaling_mode(mctx.image_scaling_mode)
                    .scale_factor(mctx.scale_factor)
                    .smooth_wheel_scrolling(mctx.smooth_wheel)
                    .modifiers(mctx.modifiers)
                    .for_screenshot(for_screenshot || mctx.for_screenshot);
                for tile in grid
                    .tiles
                    .iter()
                    .take(scry_core::MAX_CARD_MEDIA_GRID_TILES)
                {
                    let mut t = CardMediaGridTile::for_item_tile(spec.item_key, tile.attachment_idx)
                        .thumbnail_maybe(tile.thumbnail.clone())
                        .full_media_maybe(tile.full_media.clone())
                        .thumbnail_dims(tile.thumbnail_dims.or(tile.natural_dims))
                        .natural_dims(tile.natural_dims)
                        .kind(tile.kind)
                        .expansion_mode(grid.tile_expansion_mode(tile))
                        .sub_focused(tile.is_sub_focused && !for_screenshot)
                        .sensitive_blurred(grid.tile_sensitive_blurred(tile));
                    if !for_screenshot {
                        if let Some(ref msg) = tile.on_press {
                            t = t.on_press(msg.clone());
                        }
                        if let Some(ref msg) = tile.on_toggle_zoom {
                            t = t.on_toggle_zoom(msg.clone());
                        }
                        if let Some(ref msg) = tile.on_reveal_sensitive {
                            t = t.on_reveal_sensitive(msg.clone());
                        }
                    }
                    if let Some(ref badge) = tile.badge_label {
                        t = t.badge_label(badge.clone());
                    }
                    card_grid = card_grid.push_tile(t);
                }
                let raw_media_el = card_grid.build(mctx.media_cache, &palette).element;
                let media_el = if for_screenshot {
                    raw_media_el
                } else {
                    container(raw_media_el)
                        .id(standard_media_id(prefix, tab_id, spec.item_key))
                        .boxed()
                };
                card = card.media_after_body(media_el);
            }
            StreamMediaLayout::SideBySideThumbs { max_thumbnail_box } => {
                for tile in &grid.tiles {
                    let kind = match tile.kind {
                        CardMediaTileKind::Image => CardMediaKind::StaticImage,
                        CardMediaTileKind::Gif => CardMediaKind::AnimatedGif,
                        CardMediaTileKind::Video => CardMediaKind::Video {
                            badge_label: tile
                                .badge_label
                                .clone()
                                .unwrap_or_else(|| "VIDEO".to_string()),
                        },
                    };
                    let mut cm = CardMedia::for_item_attachment(spec.item_key, tile.attachment_idx)
                        .thumbnail_maybe(tile.thumbnail.clone())
                        .full_media_maybe(tile.full_media.clone())
                        .thumbnail_dims(tile.thumbnail_dims)
                        .natural_dims(tile.natural_dims)
                        .kind(kind)
                        .max_thumbnail_box(max_thumbnail_box)
                        .expansion_mode(grid.tile_expansion_mode(tile))
                        .layout_bounds(inner_w, max_exp_h)
                        .image_scaling_mode(mctx.image_scaling_mode)
                        .scale_factor(mctx.scale_factor)
                        .for_screenshot(for_screenshot || mctx.for_screenshot);
                    if !for_screenshot {
                        cm = cm
                            .smooth_wheel_scrolling(mctx.smooth_wheel)
                            .modifiers(mctx.modifiers)
                            .on_toggle_maybe(tile.on_press.clone())
                            .on_toggle_zoom_maybe(tile.on_toggle_zoom.clone());
                    }
                    let built = cm.build(mctx.media_cache, &palette);
                    card = card.push_card_media(
                        built,
                        tile.is_sub_focused && !for_screenshot,
                        (!for_screenshot).then(|| tile.on_select.clone()).flatten(),
                    );
                }
            }
        }
    }

    let visible_footer_pills: Vec<&scry_core::StreamFooterPillSpec<M>> = spec
        .footer_pills
        .iter()
        .filter(|pill| !for_screenshot || pill.on_click.is_none() || pill.show_in_screenshot)
        .collect();
    if !visible_footer_pills.is_empty() {
        let mut frow: Vec<Element<'a, M>> = Vec::with_capacity(visible_footer_pills.len());
        for pill in visible_footer_pills {
            if !for_screenshot
                && let Some(ref hid) = pill.hint_id
                && let Some(badge) = hint_mode.and_then(|hm| hm.badge_for(hid))
            {
                frow.push(crate::hint_mode::view_hint_badge(badge, &palette));
            }
            frow.push(render_iced_stream_pill(
                pill,
                pill_bg,
                font_scale,
                for_screenshot,
                &palette,
                hover_channel,
            ));
        }
        card = card.footer(
            row(frow)
                .spacing(6)
                .align_y(Alignment::Center)
                .wrap()
                .boxed(),
        );
    }

    card
}

fn render_iced_stream_pill<'a, M: Clone + 'static>(
    pill: &scry_core::StreamFooterPillSpec<M>,
    pill_bg: iced::Color,
    font_scale: f32,
    for_screenshot: bool,
    palette: &AppPalette,
    hover_channel: Option<&crate::quote_hover_preview::QuoteHoverChannel>,
) -> Element<'a, M> {
    let p = *palette;
    let col = pill
        .active_tone
        .map_or_else(|| tone_color(pill.tone, &p), |at| tone_color(at, &p));
    let sz = scaled_font_pt(11.5, font_scale);
    let mut parts: Vec<Element<'a, M>> = Vec::with_capacity(2);
    if let Some(ic) = pill.icon {
        parts.push(crate::icons::icon(ic, sz, col));
    }
    if !pill.label.is_empty() {
        let mut lbl = text(pill.label.clone())
            .size(sz)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(col);
        if pill.is_parent_ref {
            lbl = lbl.font(iced::Font {
                weight: iced::font::Weight::Bold,
                ..iced::Font::DEFAULT
            });
        }
        parts.push(lbl.boxed());
    }
    let content: Element<'a, M> = if parts.len() == 1 {
        parts.pop().unwrap_or_else(|| text("").boxed())
    } else {
        row(parts).spacing(4).align_y(Alignment::Center).boxed()
    };

    let base_el: Element<'a, M> = if !for_screenshot && let Some(ref msg) = pill.on_click {
        let is_ghost = pill.ghost;
        let active_border = pill.active_tone.map(|at| tone_color(at, &p));
        let btn = button(content)
            .padding(if is_ghost { [2, 5] } else { [2, 7] })
            .style(move |_, status| {
                let hovered = matches!(status, button::Status::Hovered);
                button::Style {
                    background: if is_ghost && !hovered {
                        None
                    } else {
                        Some(iced::Background::Color(if hovered {
                            p.bg_card_hover
                        } else {
                            pill_bg
                        }))
                    },
                    text_color: col,
                    border: iced::Border {
                        color: if hovered {
                            p.accent
                        } else if let Some(ac) = active_border {
                            ac
                        } else if is_ghost {
                            iced::Color::TRANSPARENT
                        } else {
                            p.border_subtle
                        },
                        width: if is_ghost && !hovered && active_border.is_none() {
                            0.0
                        } else {
                            1.0
                        },
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }
            })
            .on_press(msg.clone())
            .boxed();
        if let Some(ref mid) = pill.on_middle_click {
            mouse_area(btn).on_middle_press(mid.clone()).boxed()
        } else {
            btn
        }
    } else if pill.icon.is_none() && !pill.ghost && !pill.is_parent_ref {
        universal_card_pill_scaled(pill.label.clone(), font_scale, &p)
    } else if pill.is_parent_ref && !pill.ghost {
        container(content)
            .padding([2, 7])
            .style(move |_| container::Style {
                background: Some(p.bg_card_alt.into()),
                border: iced::Border {
                    color: p.border_subtle,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            })
            .boxed()
    } else {
        container(content).padding([2, 5]).boxed()
    };

    let base_el = if !for_screenshot && let Some(ref tip) = pill.tooltip {
        iced::widget::tooltip(
            base_el,
            container(text(tip.clone()).size(11.0).color(p.text_primary))
                .padding([4, 8])
                .style(move |_| container::Style {
                    background: Some(p.bg_card_alt.into()),
                    border: iced::Border {
                        color: p.border_subtle,
                        width: 1.0,
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                }),
        )
        .boxed()
    } else {
        base_el
    };

    if !for_screenshot
        && let Some(ref hkey) = pill.hover_preview_key
        && let Some(ch) = hover_channel
    {
        crate::quote_hover_preview::quote_hover_trigger(base_el, hkey.clone(), ch.clone())
    } else {
        base_el
    }
}

/// Renders a single standalone [`StreamCardSpec<M>`] via the canonical `StandardPluginView`
/// card pipeline, supporting optional widget-ID overrides for built-in surfaces like `UnifiedFeed`.
#[allow(clippy::too_many_arguments)]
pub fn render_standard_standalone_card<'a, M: Clone + 'static>(
    spec: &StreamCardSpec<M>,
    card_idx: usize,
    prefix: &str,
    tab_id: TabId,
    avail_width: f32,
    viewport_height: f32,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&HintModeState>,
    media_ctx: Option<StandardIcedMediaCtx<'_>>,
    hover_channel: Option<&crate::quote_hover_preview::QuoteHoverChannel>,
    overrides: &StandardIcedCardOverrides,
) -> Element<'a, M> {
    let mctx = IcedCardMeasureCtx {
        viewport_height,
        font_scale,
        for_screenshot,
        media_cache: media_ctx.map(|m| m.media_cache),
    };
    let padding = spec.padding_override.unwrap_or(STANDARD_ROOT_CARD_PADDING);
    let outer_w = overrides
        .outer_width_override
        .unwrap_or_else(|| iced_card_outer_width(spec, padding, avail_width, mctx));
    let bg_override = spec.is_category_header.then_some(p.bg_surface);
    let semantic_border = spec
        .border_tone
        .map(|(tone, width)| (tone_color(tone, p), width))
        .or_else(|| spec.is_sticky.then_some((p.accent_orange, 1.0)))
        .or_else(|| (spec.is_selected && !for_screenshot).then_some((p.accent, 1.5)));

    let mut card = build_standard_universal_card(
        spec,
        card_idx,
        prefix,
        tab_id,
        outer_w,
        viewport_height,
        padding,
        bg_override,
        semantic_border,
        font_scale,
        for_screenshot,
        p,
        hint_mode,
        media_ctx,
        hover_channel,
        overrides,
    );
    if !for_screenshot && !spec.is_filtered_stub {
        if let Some(ref msg) = spec.on_click {
            card = card.on_press(msg.clone());
        }
        if let Some(ref msg) = spec.on_middle_click {
            card = card.on_middle_press(msg.clone());
        }
    }
    card.into_element()
}

#[allow(clippy::too_many_arguments)]
fn render_standard_nested_node<'a, M: Clone + 'static>(
    node: &NestedCardNode<StreamCardSpec<M>>,
    width_tree: Option<&NestedCardWidthTree>,
    prefix: &str,
    tab_id: TabId,
    visual_depth: u16,
    max_visual_depth: u16,
    avail_width: f32,
    viewport_height: f32,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&HintModeState>,
    media_ctx: Option<(&'a MediaCache, &PluginViewContext<'a>)>,
    hover_channel: Option<&crate::quote_hover_preview::QuoteHoverChannel>,
) -> Element<'a, M> {
    let mctx = IcedCardMeasureCtx {
        viewport_height,
        font_scale,
        for_screenshot,
        media_cache: media_ctx.map(|(mc, _)| mc),
    };
    let computed_tree = if width_tree.is_none() {
        Some(resolve_iced_nested_widths(
            node,
            avail_width,
            max_visual_depth.saturating_sub(visual_depth),
            mctx,
        ))
    } else {
        None
    };
    let active_tree = width_tree.or(computed_tree.as_ref());

    let is_nested = visual_depth > 0;
    let padding = node.spec.padding_override.unwrap_or(if is_nested {
        STANDARD_NESTED_CARD_PADDING
    } else {
        STANDARD_ROOT_CARD_PADDING
    });
    let outer_w = active_tree.map_or_else(
        || iced_card_outer_width(&node.spec, padding, avail_width, mctx),
        |t| t.outer_width,
    );
    let bg_override = if !is_nested {
        node.spec.is_category_header.then_some(p.bg_surface)
    } else {
        Some(crate::universal_card::nested_card_surface(
            p,
            visual_depth.is_multiple_of(2),
        ))
    };
    let depth_border_col = match node.raw_depth % 4 {
        1 => p.accent,
        2 => p.accent_orange,
        3 => p.accent_green,
        _ => p.border_subtle,
    };
    let semantic_border = if is_nested {
        Some((depth_border_col, 1.0))
    } else if let Some((tone, width)) = node.spec.border_tone {
        Some((tone_color(tone, p), width))
    } else if node.spec.is_sticky {
        Some((p.accent_orange, 1.0))
    } else if node.spec.is_selected && !for_screenshot {
        Some((p.accent, 1.5))
    } else {
        None
    };

    let rail_overhead = nested_card_rail_overhead(padding, NESTED_CARD_RAIL_INDENT_PX);
    let can_indent_children = visual_depth < max_visual_depth;

    let overrides = StandardIcedCardOverrides::default();
    let std_media_ctx =
        media_ctx.map(|(mc, vctx)| StandardIcedMediaCtx::from_plugin_ctx(mc, vctx));
    let mut card = build_standard_universal_card(
        &node.spec,
        node.card_idx,
        prefix,
        tab_id,
        outer_w,
        viewport_height,
        padding,
        bg_override,
        semantic_border,
        font_scale,
        for_screenshot,
        p,
        hint_mode,
        std_media_ctx,
        hover_channel,
        &overrides,
    );

    let mut overflow_children: Vec<Element<'a, M>> = Vec::new();
    if !node.children.is_empty() {
        let child_avail = if can_indent_children {
            child_nested_avail_width(avail_width, rail_overhead)
        } else {
            avail_width
        };
        for (idx, child) in node.children.iter().enumerate() {
            let child_is_focused = !for_screenshot && child.spec.is_focused;
            let child_wt = if can_indent_children {
                active_tree.and_then(|t| t.children.get(idx))
            } else {
                None
            };
            let child_el = render_standard_nested_node(
                child,
                child_wt,
                prefix,
                tab_id,
                if can_indent_children {
                    visual_depth.saturating_add(1)
                } else {
                    visual_depth
                },
                max_visual_depth,
                child_avail,
                viewport_height,
                font_scale,
                for_screenshot,
                p,
                hint_mode,
                media_ctx,
                hover_channel,
            );
            if can_indent_children {
                card = card.push_nested_child(child_el, Length::Fill, child_is_focused);
            } else {
                overflow_children.push(child_el);
            }
        }
    }

    if !for_screenshot && !node.spec.is_filtered_stub {
        if let Some(ref msg) = node.spec.on_click {
            card = card.on_press(msg.clone());
        }
        if let Some(ref msg) = node.spec.on_middle_click {
            card = card.on_middle_press(msg.clone());
        }
    }
    let mut el = card.into_element();
    if !for_screenshot
        && let Some(ch) = hover_channel
        && let Some(ref hkey) = node.spec.hover_target_key
    {
        el = crate::quote_hover_preview::quote_hover_target(el, hkey.clone(), ch.clone(), p);
    }

    if overflow_children.is_empty() {
        el
    } else {
        let mut col = column![el].spacing(6).width(Length::Shrink);
        for child_el in overflow_children {
            col = col.push(child_el);
        }
        col.boxed()
    }
}

/// Renders a slice of [`StreamCardSpec<M>`] (folding nested `raw_depth` trees) into an offscreen
/// [`RenderedScreenshot`] using `scry-iced`'s canonical offscreen screenshot pipeline.
#[allow(clippy::too_many_arguments)]
pub fn render_standard_cards_to_screenshot<M: Clone + 'static>(
    prefix: &str,
    cards: &[StreamCardSpec<M>],
    max_visual_depth: u16,
    width_mode: CardWidthMode,
    max_card_width: f32,
    render_width: f32,
    crop_to_content_width: bool,
    palette: AppPalette,
    font_scale: f32,
) -> Result<RenderedScreenshot, String> {
    let empty_private = crate::SharedPrivateBytes::default();
    render_standard_cards_to_screenshot_with_media(
        prefix,
        cards,
        max_visual_depth,
        width_mode,
        max_card_width,
        render_width,
        crop_to_content_width,
        palette,
        font_scale,
        &empty_private,
    )
}

/// Renders a slice of [`StreamCardSpec<M>`] (including any `media_grid` tiles backed by disk or
/// private ephemeral bytes) into an offscreen [`RenderedScreenshot`].
#[allow(clippy::too_many_arguments)]
pub fn render_standard_cards_to_screenshot_with_media<M: Clone + 'static>(
    prefix: &str,
    cards: &[StreamCardSpec<M>],
    max_visual_depth: u16,
    width_mode: CardWidthMode,
    max_card_width: f32,
    render_width: f32,
    crop_to_content_width: bool,
    palette: AppPalette,
    font_scale: f32,
    private_bytes: &crate::SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    let avail_w = (render_width - 24.0).max(216.0);
    let roots = scry_core::build_nested_card_tree(cards.iter().enumerate().map(|(i, spec)| {
        (i, spec.item_key, spec.raw_depth, spec.clone())
    }));
    let has_media = cards.iter().any(StreamCardSpec::has_any_media);
    let media_cache = has_media.then(|| {
        MediaCache::with_shared_private_bytes(private_bytes.clone()).without_progressive_async()
    });
    let shot_ctx = PluginViewContext {
        is_private: false,
        search: None,
        hint_mode: None,
        palette,
        window_size: iced::Size::new(render_width.max(240.0), 900.0),
        sidebar_width: 0.0,
        scale_factor: 1.0,
        ui_font_size: scry_core::DEFAULT_UI_FONT_SIZE_PT,
        post_font_size: scry_core::normalize_post_font_size(
            (f32::from(scry_core::DEFAULT_POST_FONT_SIZE_PT) * font_scale.clamp(0.5, 3.0)).round()
                as u16,
        ),
        image_scaling_mode: scry_core::ImageScalingMode::default(),
        timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
        scroll: scry_core::ScrollPrefs::default(),
        smooth_wheel_scrolling: false,
        smooth_keyboard_scrolling: false,
        quote_hover_preview: false,
        modifiers: iced::keyboard::Modifiers::empty(),
    };
    fn max_overflow_subtree_width<M>(
        node: &NestedCardNode<StreamCardSpec<M>>,
        tree: Option<&NestedCardWidthTree>,
        visual_depth: u16,
        max_visual_depth: u16,
        avail_w: f32,
        mctx: IcedCardMeasureCtx<'_>,
    ) -> f32 {
        let mut best = tree.map_or(0.0_f32, |t| t.outer_width);
        let can_indent = visual_depth < max_visual_depth;
        if can_indent {
            for (idx, child) in node.children.iter().enumerate() {
                let child_tree = tree.and_then(|t| t.children.get(idx));
                best = best.max(max_overflow_subtree_width(
                    child,
                    child_tree,
                    visual_depth + 1,
                    max_visual_depth,
                    avail_w,
                    mctx,
                ));
            }
        } else {
            for child in &node.children {
                let child_tree = resolve_iced_nested_widths(child, avail_w, 0, mctx);
                best = best.max(child_tree.outer_width);
                best = best.max(max_overflow_subtree_width(
                    child,
                    Some(&child_tree),
                    max_visual_depth,
                    max_visual_depth,
                    avail_w,
                    mctx,
                ));
            }
        }
        best
    }
    let mctx = IcedCardMeasureCtx {
        viewport_height: 0.0,
        font_scale,
        for_screenshot: true,
        media_cache: media_cache.as_ref(),
    };
    let mut rendered: Vec<Element<'_, M>> = Vec::with_capacity(roots.len());
    let mut max_rendered_outer_w = 0.0_f32;
    for node in &roots {
        let width_tree = resolve_iced_nested_widths(node, avail_w, max_visual_depth, mctx);
        let subtree_w = max_overflow_subtree_width(
            node,
            Some(&width_tree),
            0,
            max_visual_depth,
            avail_w,
            mctx,
        );
        max_rendered_outer_w = max_rendered_outer_w.max(subtree_w);
        rendered.push(render_standard_nested_node(
            node,
            Some(&width_tree),
            prefix,
            0,
            0,
            max_visual_depth,
            avail_w,
            0.0,
            font_scale,
            true,
            &palette,
            None,
            media_cache.as_ref().map(|mc| (mc, &shot_ctx)),
            None,
        ));
    }
    let effective_outer_w = if crop_to_content_width && max_rendered_outer_w > 0.0 {
        max_rendered_outer_w
    } else if width_mode == CardWidthMode::Tight {
        0.0
    } else {
        max_card_width
    };
    let mut root = wrap_screenshot_card_column(
        rendered,
        width_mode,
        effective_outer_w,
        render_width,
        &palette,
    );
    if !crop_to_content_width && width_mode == CardWidthMode::Fixed {
        let bg = palette.bg_base;
        root = container(root)
            .width(Length::Fixed(render_width))
            .align_x(Alignment::Center)
            .style(move |_| container::Style {
                background: Some(bg.into()),
                ..Default::default()
            })
            .boxed();
    }
    render_element_to_rendered_screenshot(root, render_width, crop_to_content_width, &palette)
}

/// Renders a typed [`scry_core::StandardScreenshotJob`] offscreen via `scry-iced`.
pub fn render_standard_screenshot_job(
    job: &scry_core::StandardScreenshotJob,
    private_bytes: &crate::SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    use crate::CustomColorsExt;
    if job.cards.is_empty() {
        return Err("No stream cards available to capture".to_string());
    }
    let palette = job.effective_theme.to_palette();
    render_standard_cards_to_screenshot_with_media(
        job.plugin_prefix,
        &job.cards,
        job.max_visual_depth,
        job.width_mode,
        job.max_card_width,
        job.render_width.max(240.0),
        job.crop_to_content_width,
        palette,
        job.font_scale.clamp(0.5, 3.0),
        private_bytes,
    )
}

/// Canonical [`crate::OffscreenScreenshotRenderer`] for any standard plugin emitting a
/// [`scry_core::StandardScreenshotJob`].
pub fn standard_screenshot_renderer() -> crate::OffscreenScreenshotRenderer {
    Arc::new(|payload, private_bytes, _fallback_palette| {
        let job = payload
            .downcast_ref::<scry_core::StandardScreenshotJob>()
            .ok_or_else(|| "Invalid StandardScreenshotJob payload".to_string())?;
        render_standard_screenshot_job(job, private_bytes)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iced_standard_screenshot_renders_loaded_link_embed_and_suppresses_unloaded_stubs() {
        let yt_key = scry_core::LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt");
        let x_key = scry_core::LinkEmbedKey::parse("https://x.com/jack/status/20").expect("x");

        let loaded_card = StreamCardSpec::<()> {
            key: "c1".into(),
            item_key: 1,
            header_chips: vec![scry_core::StreamChipSpec {
                text: "alice".into(),
                tone: StreamTone::Accent,
                bold: true,
                ..Default::default()
            }],
            body_blocks: vec![
                scry_core::BodyBlock::Text(vec![scry_core::RichTextSpan::plain(
                    "Watch https://youtu.be/dQw4w9WgXcQ",
                )]),
                scry_core::BodyBlock::LinkEmbed(scry_core::LinkEmbedSpec {
                    key: yt_key.clone(),
                    raw_url: "https://youtu.be/dQw4w9WgXcQ".into(),
                    state: scry_core::LinkEmbedState::loaded(scry_core::LinkEmbedData {
                        provider: scry_core::LinkEmbedProvider::YouTube,
                        canonical_url: yt_key.canonical_url.clone(),
                        display_url: yt_key.canonical_url.clone(),
                        title: "Never Gonna Give You Up".into(),
                        author_name: "Rick Astley".into(),
                        author_handle: None,
                        body_text: None,
                        timestamp_label: None,
                        thumbnail_url: None,
                        thumbnail_media_key: None,
                    }),
                    on_load: None,
                    on_primary: None,
                    on_open_browser: None,
                    hint_id: None,
                }),
                scry_core::BodyBlock::Text(vec![scry_core::RichTextSpan::plain(
                    "And https://x.com/jack/status/20",
                )]),
                scry_core::BodyBlock::LinkEmbed(scry_core::LinkEmbedSpec {
                    key: x_key,
                    raw_url: "https://x.com/jack/status/20".into(),
                    state: scry_core::LinkEmbedState::Unloaded,
                    on_load: None,
                    on_primary: None,
                    on_open_browser: None,
                    hint_id: None,
                }),
            ],
            width_mode: CardWidthMode::Fixed,
            max_width_px: 640,
            ..Default::default()
        };

        let unloaded_only_card = StreamCardSpec::<()> {
            key: "c2".into(),
            item_key: 2,
            header_chips: loaded_card.header_chips.clone(),
            body_blocks: vec![
                scry_core::BodyBlock::Text(vec![scry_core::RichTextSpan::plain(
                    "Watch https://youtu.be/dQw4w9WgXcQ",
                )]),
                scry_core::BodyBlock::LinkEmbed(scry_core::LinkEmbedSpec {
                    key: yt_key,
                    raw_url: "https://youtu.be/dQw4w9WgXcQ".into(),
                    state: scry_core::LinkEmbedState::Unloaded,
                    on_load: None,
                    on_primary: None,
                    on_open_browser: None,
                    hint_id: None,
                }),
            ],
            width_mode: CardWidthMode::Fixed,
            max_width_px: 640,
            ..Default::default()
        };

        let loaded_shot = render_standard_cards_to_screenshot(
            "demo",
            &[loaded_card],
            4,
            CardWidthMode::Fixed,
            640.0,
            680.0,
            false,
            AppPalette::default(),
            1.0,
        )
        .expect("iced screenshot with loaded LinkEmbed must succeed");
        let unloaded_shot = render_standard_cards_to_screenshot(
            "demo",
            &[unloaded_only_card],
            4,
            CardWidthMode::Fixed,
            640.0,
            680.0,
            false,
            AppPalette::default(),
            1.0,
        )
        .expect("iced screenshot with unloaded stub must succeed");

        assert!(
            loaded_shot.height > unloaded_shot.height + 50,
            "loaded LinkEmbed card ({}) must add vertical height compared to suppressed unloaded stub ({})",
            loaded_shot.height,
            unloaded_shot.height
        );
    }
}
