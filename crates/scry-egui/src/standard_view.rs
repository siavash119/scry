//! Generic `StandardEguiView` adapter for `scry-egui`.
//!
//! Renders any toolkit-free [`scry_core::StreamPageSpec<M>`] with full parity across:
//! - declarative [`scry_core::ToolbarSpec<M>`] header (`ui_toolbar_spec`),
//! - inline [`AuthRecoveryBanner`] in both Catalog and Stream modes,
//! - virtualized `CatalogGrid` (`ui_catalog_grid`) with exclusive `Load More` tile,
//! - virtualized `EguiVirtualStreamState` stream of flat and recursively nested
//!   [`scry_core::NestedCardNode<StreamCardSpec<M>>`] cards with bottom-up `Tight`/`Fixed`/`Expand`
//!   font-measured widths,
//! - per-tab `TabViewCache` scroll/layout state with strict private-tab eviction, and
//! - offscreen `StreamScreenshot` rendering.

use std::cell::RefCell;
use std::collections::HashSet;

use egui::{CornerRadius, Frame, Margin, RichText, Stroke};
use scry_core::{
    AuthRecoveryAction, CardLayoutSettings, CardMediaTileKind, CardPadding, CardWidthMode,
    CollapsedCardStubSpec, CookieImportSource, CookieImportSourceOption, HintModeState,
    MIN_NESTED_CARD_WIDTH_PX, NESTED_CARD_RAIL_INDENT_PX, NestedCardNode, NestedCardWidthTree,
    STANDARD_NESTED_CARD_PADDING, STANDARD_ROOT_CARD_PADDING, StreamCardSpec,
    StreamEmptyActionSpec, StreamLoadMoreSpec, StreamMediaLayout, StreamPageBody, StreamPageSpec,
    StreamTone, TabId, TabViewCache, VIRTUAL_STREAM_SENTINEL_START, child_nested_avail_width,
    compute_catalog_card_metrics, compute_nested_card_outer_width, nested_card_rail_overhead,
    post_font_scale, resolve_nested_card_tree_widths, stream_card_hint_id, stream_embed_hint_id,
    stream_quoted_card_hint_id, stream_quoted_span_hint_id, stream_span_hint_id,
};
use scry_runtime::ScrollIntent;

use crate::catalog::{CatalogLoadMoreTile, CatalogTileClickKind, ui_catalog_grid};
use crate::media::{CardMedia, CardMediaKind};
use crate::toolbar::{ui_toolbar_button, ui_toolbar_spec};
use crate::universal_card::{
    universal_card_action_button_scaled, universal_card_clickable_pill_scaled,
    universal_card_pill_scaled,
};
use crate::{
    AppPalette, AuthRecoveryBanner, CardMediaGrid, CardMediaGridTile, CardSlotRects,
    EguiScrollSurface, EguiViewContext, EguiVirtualStreamState, OffscreenRenderOptions,
    RenderedScreenshot, UniversalCard, compute_egui_card_width, compute_egui_stream_geometry_key,
    render_egui_offscreen_with_options, show_nested_card_rail,
};

const LOAD_MORE_ITEM_KEY: u64 = VIRTUAL_STREAM_SENTINEL_START - 1;

fn egui_std_hover_preview_slot_id(prefix: &str, tab_id: TabId) -> egui::Id {
    egui::Id::unique(("scry_std_hover_preview", prefix, tab_id))
}

fn egui_std_last_hover_key_slot_id(prefix: &str, tab_id: TabId) -> egui::Id {
    egui::Id::unique(("scry_std_last_hover_key", prefix, tab_id))
}

fn card_hover_origin_key<M>(spec: &StreamCardSpec<M>) -> Option<&str> {
    spec.hover_target_key
        .as_deref()
        .or_else(|| (!spec.key.is_empty()).then_some(spec.key.as_str()))
}

#[allow(clippy::too_many_arguments)]
fn show_hoverable_link_label<M: Clone>(
    ui: &mut egui::Ui,
    rt: RichText,
    target: &M,
    hover_preview_key: Option<&str>,
    origin_key: Option<&str>,
    prefix: &str,
    tab_id: TabId,
    for_screenshot: bool,
    emit: &mut dyn FnMut(M),
) {
    if for_screenshot {
        ui.label(rt);
    } else {
        let lbl_resp = ui.add(egui::Label::new(rt).sense(egui::Sense::click()));
        if lbl_resp.hovered()
            && let Some(hkey) = hover_preview_key
            && let Some(pos) = ui.input(|i| i.pointer.hover_pos())
        {
            let slot_id = egui_std_hover_preview_slot_id(prefix, tab_id);
            ui.ctx().data_mut(|d| {
                d.insert_temp(
                    slot_id,
                    crate::quote_hover_preview::EguiQuoteHoverHit {
                        target_key: hkey.to_string(),
                        origin_keys: origin_key.map(|k| vec![k.to_string()]).unwrap_or_default(),
                        pointer_pos: pos,
                    },
                );
            });
        }
        if lbl_resp.clicked() {
            emit(target.clone());
        }
    }
}

use scry_core::scaled_font_pt;

fn tone_color(tone: StreamTone, p: &AppPalette) -> egui::Color32 {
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
struct EguiCardMeasureCtx<'a> {
    viewport_height: f32,
    font_scale: f32,
    for_screenshot: bool,
    media: Option<&'a scry_runtime::MediaStore>,
}

fn egui_card_tight_width<M>(
    ctx: &egui::Context,
    spec: &StreamCardSpec<M>,
    padding: CardPadding,
    avail_w: f32,
    mctx: EguiCardMeasureCtx<'_>,
) -> f32 {
    let u_spec = spec.to_universal_card_spec_with_media(
        mctx.font_scale,
        padding,
        mctx.for_screenshot,
        mctx.viewport_height,
        |tile| {
            mctx.media
                .and_then(|s| s.resolve_stream_media_tile_dims(tile))
                .or_else(|| tile.natural_dims.filter(|&(w, h)| w > 0 && h > 0))
        },
    );
    compute_egui_card_width(
        ctx,
        &u_spec,
        avail_w.max(160.0),
        spec.effective_max_width_px(mctx.for_screenshot),
    )
}

fn egui_card_outer_width<M>(
    ctx: &egui::Context,
    spec: &StreamCardSpec<M>,
    padding: CardPadding,
    avail_w: f32,
    mctx: EguiCardMeasureCtx<'_>,
) -> f32 {
    let own_tight_w = if spec.width_mode == CardWidthMode::Tight {
        egui_card_tight_width(ctx, spec, padding, avail_w, mctx)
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

fn resolve_egui_nested_widths<M>(
    ctx: &egui::Context,
    root: &NestedCardNode<StreamCardSpec<M>>,
    stream_avail_w: f32,
    max_visual_depth: u16,
    mctx: EguiCardMeasureCtx<'_>,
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
            egui_card_tight_width(
                ctx,
                spec,
                spec.padding_override.unwrap_or(padding),
                avail_w,
                mctx,
            )
        },
    )
}

#[derive(Default)]
struct StandardEguiTabCache {
    stream: EguiVirtualStreamState<String>,
    catalog_scroll: EguiScrollSurface,
    last_viewport: Option<(f32, f32, f32, f32)>,
}

/// Callback invoked when a catalog grid viewport scrolls
/// `(tab_id, scroll_y, cols, vp_w, vp_h, content_h)`.
pub type StandardCatalogScrollCallback<M> = Box<dyn Fn(TabId, f32, usize, f32, f32, f32) -> M>;

/// Event callbacks supplied by a plugin when delegating a tab's rendering to [`StandardEguiView`].
pub struct StandardEguiCallbacks<M> {
    pub on_scroll: Box<dyn Fn(TabId, f32, f32, f32, f32) -> M>,
    pub on_catalog_scroll: Option<StandardCatalogScrollCallback<M>>,
    pub on_auth_action: Box<dyn Fn(TabId, AuthRecoveryAction) -> M>,
    pub cookie_source: Option<(CookieImportSource, Vec<CookieImportSourceOption>)>,
}

/// Reusable egui view-state holder for any standard site plugin (`Forum`, `HN`, ...).
#[derive(Default)]
pub struct StandardEguiView {
    tabs: TabViewCache<StandardEguiTabCache>,
}

impl StandardEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn stream_state(&self, tab_id: TabId) -> Option<&EguiVirtualStreamState<String>> {
        self.tabs.get(tab_id).map(|t| &t.stream)
    }

    fn ensure_tab_mut(&mut self, tab_id: TabId, is_private: bool) -> &mut StandardEguiTabCache {
        self.tabs
            .get_or_insert_with(tab_id, is_private, StandardEguiTabCache::default)
    }

    pub fn on_tab_stashed(&mut self, tab_id: TabId, is_private: bool) {
        if let Some(tab) = self.tabs.get_mut(tab_id) {
            tab.stream.autoscroll.cancel();
            tab.catalog_scroll.cancel_autoscroll();
        }
        self.tabs.stash(tab_id, is_private);
    }

    pub fn on_tab_closed(&mut self, tab_id: TabId) {
        self.tabs.remove(tab_id);
    }

    pub fn on_tab_reset(&mut self, tab_id: TabId) {
        self.tabs.reset(tab_id);
    }

    pub fn on_prune_closed(&mut self, retained_live_or_closed_ids: &HashSet<TabId>) {
        self.tabs.prune_closed(retained_live_or_closed_ids);
    }

    pub fn on_all_private_closed(&mut self) {
        self.tabs.purge_all_private();
    }

    pub fn on_scroll_intent(&mut self, intent: &ScrollIntent) {
        let is_priv = self.tabs.is_private(intent.tab_id);
        let tab = self.ensure_tab_mut(intent.tab_id, is_priv);
        if matches!(intent.scroller, scry_runtime::StreamScrollerKind::Catalog) {
            tab.catalog_scroll.push_op(intent.op.clone());
        } else {
            tab.stream.queue_scroll_intent(intent);
        }
    }

    /// Renders a complete [`StreamPageSpec<M>`] (toolbar + auth recovery + error + Catalog or
    /// virtualized Stream) into `ui`, returning all emitted plugin messages.
    #[allow(clippy::too_many_arguments)]
    pub fn show_page<M: Clone + 'static>(
        &mut self,
        ui: &mut egui::Ui,
        tab_id: TabId,
        is_private: bool,
        layout_settings: CardLayoutSettings,
        page: StreamPageSpec<M>,
        media: Option<&scry_runtime::MediaStore>,
        ctx: &EguiViewContext<'_>,
        callbacks: StandardEguiCallbacks<M>,
    ) -> Vec<M> {
        self.show_page_with_header(
            ui,
            tab_id,
            is_private,
            layout_settings,
            page,
            media,
            ctx,
            callbacks,
            |_ui, _emitted| {},
        )
    }

    /// Like [`Self::show_page`], with a custom top-of-body header callback (e.g. X
    /// `UserProfile` banner or `TrendLocationPicker`) rendered above the stream/catalog.
    #[allow(clippy::too_many_arguments)]
    pub fn show_page_with_header<M: Clone + 'static>(
        &mut self,
        ui: &mut egui::Ui,
        tab_id: TabId,
        is_private: bool,
        layout_settings: CardLayoutSettings,
        page: StreamPageSpec<M>,
        media: Option<&scry_runtime::MediaStore>,
        ctx: &EguiViewContext<'_>,
        callbacks: StandardEguiCallbacks<M>,
        show_header: impl FnOnce(&mut egui::Ui, &mut Vec<M>),
    ) -> Vec<M> {
        let mut emitted: Vec<M> = Vec::new();
        let p = ctx.palette;
        let font_scale = post_font_scale(ctx.post_font_size);
        let prefix = page.plugin_prefix;
        let hover_slot_id = egui_std_hover_preview_slot_id(prefix, tab_id);
        ui.ctx().data_mut(|d| {
            d.remove_temp::<crate::quote_hover_preview::EguiQuoteHoverHit<String>>(hover_slot_id)
        });
        let hover_previews = page.hover_previews;

        // 1. Declarative Toolbar
        let tb_msgs = ui_toolbar_spec(ui, (prefix, "toolbar", tab_id), &page.toolbar, &p);
        emitted.extend(tb_msgs);
        show_header(ui, &mut emitted);

        let mut empty_action = page.empty_action;
        if let Some(ref ar) = page.auth_recovery {
            let mut banner = AuthRecoveryBanner::new(ar, &p)
                .id_salt((prefix, "auth_recovery", tab_id))
                .font_scale(font_scale);
            if let Some((ref active_src, ref src_opts)) = callbacks.cookie_source {
                banner = banner.import_source(active_src, src_opts);
            }
            let resp = banner.show(ui);
            if let Some(act) = resp.action {
                emitted.push((callbacks.on_auth_action)(tab_id, act));
            }
        } else if let Some(ref err) = page.error {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!("Error: {err}"))
                        .size(scaled_font_pt(12.5, font_scale))
                        .color(p.danger),
                );
                if let Some(act) = empty_action.take()
                    && crate::toolbar::ui_toolbar_button(ui, &act.label, &p).clicked()
                {
                    emitted.push(act.on_click);
                }
            });
        }

        let vp_rect = ui.available_rect_before_wrap();
        let vp_w = vp_rect.width().max(320.0);
        let vp_h = vp_rect.height().max(240.0);
        let stream_avail_w = (vp_w - 32.0).max(240.0);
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
            page.state_hash,
            true,
        );

        let tab_cache = self.ensure_tab_mut(tab_id, is_private);
        let (last_y, last_vp_w, last_vp_h, last_ch) =
            tab_cache.last_viewport.unwrap_or((0.0, 0.0, 0.0, 0.0));

        match page.body {
            StreamPageBody::Catalog {
                tiles,
                load_more,
                empty_message,
            } => {
                if page.is_loading && tiles.is_empty() {
                    if page.auth_recovery.is_none() && page.error.is_none() {
                        show_egui_empty_state(
                            ui,
                            &page.loading_message,
                            None,
                            font_scale,
                            &p,
                            &mut emitted,
                        );
                    } else {
                        ui.add_space(16.0);
                        ui.label(RichText::new(&page.loading_message).color(p.text_muted));
                    }
                    return emitted;
                }
                if tiles.is_empty() && page.auth_recovery.is_none() && page.error.is_none() {
                    show_egui_empty_state(ui, &empty_message, empty_action, font_scale, &p, &mut emitted);
                    return emitted;
                }

                let tile_specs: Vec<scry_core::CatalogTileSpec> = tiles
                    .iter()
                    .map(|t| {
                        let mut spec = t.spec.clone();
                        if spec.thumbnail_dims.is_none()
                            && let Some(ref key) = spec.thumbnail
                            && let Some(store) = media
                        {
                            spec.thumbnail_dims = store.resolve_full_dimensions(key.clone());
                        }
                        spec
                    })
                    .collect();
                let metrics = compute_catalog_card_metrics(font_scale);
                let layout_mode = layout_settings.gallery_layout_mode;
                let pad_i8 = scry_core::GRID_VIEWPORT_PADDING.round() as i8;
                let mut cols_seen = 1usize;
                let mut events = Vec::new();
                let lm_tile = load_more.as_ref().map(|lm| CatalogLoadMoreTile {
                    label: if lm.is_loading {
                        "Loading more...".to_string()
                    } else {
                        lm.label.clone()
                    },
                    is_focused: lm.is_focused,
                    loading: lm.is_loading,
                });

                let surf = tab_cache.catalog_scroll.show_viewport(
                    ui,
                    (prefix, "catalog_scroll", tab_id),
                    ctx.scroll.smooth_keyboard,
                    ctx.scroll.focus_alignment,
                    &p,
                    |ui, rel_vp, scroll_plan| {
                        Frame::NONE
                            .inner_margin(Margin::same(pad_i8))
                            .show(ui, |ui| {
                                let avail_w = ui.available_width().max(metrics.outer_width);
                                let load_more_h = metrics.thumb_box.min(120.0);
                                let total_grid_items =
                                    tile_specs.len() + usize::from(lm_tile.is_some());
                                let grid_layout = scry_core::UniformGridLayout::from_item_heights(
                                    total_grid_items,
                                    avail_w,
                                    metrics.outer_width,
                                    scry_core::GRID_CARD_GAP,
                                    scry_core::GRID_CARD_GAP,
                                    |idx| {
                                        if let Some(tile) = tile_specs.get(idx) {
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
                                events = ui_catalog_grid(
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
                                    &tile_specs,
                                    lm_tile.as_ref(),
                                    |_ui| {},
                                );
                            });
                    },
                );

                for ev in events {
                    if ev.item_key == scry_core::CATALOG_LOAD_MORE_ITEM_KEY {
                        if let Some(ref lm) = load_more {
                            emitted.push(lm.on_click.clone());
                        }
                    } else if let Some(t) = tiles.get(ev.index) {
                        if ev.kind == CatalogTileClickKind::Background
                            && let Some(ref m) = t.on_middle_click
                        {
                            emitted.push(m.clone());
                        } else {
                            emitted.push(t.on_click.clone());
                        }
                    }
                }

                let new_y = surf.scroll_y;
                let new_ch = surf.content_height;
                if (new_y - last_y).abs() > 1.0
                    || (vp_w - last_vp_w).abs() > 1.0
                    || (vp_h - last_vp_h).abs() > 1.0
                    || (new_ch - last_ch).abs() > 16.0
                {
                    tab_cache.last_viewport = Some((new_y, vp_w, vp_h, new_ch));
                    if let Some(ref cat_cb) = callbacks.on_catalog_scroll {
                        emitted.push(cat_cb(tab_id, new_y, cols_seen, vp_w, vp_h, new_ch));
                    } else {
                        emitted.push((callbacks.on_scroll)(tab_id, vp_w, vp_h, new_y, new_ch));
                    }
                }
            }
            StreamPageBody::Stream {
                roots,
                max_visual_depth,
                load_more,
                empty_message,
            } => {
                if page.is_loading && roots.is_empty() {
                    if page.auth_recovery.is_none() && page.error.is_none() {
                        show_egui_empty_state(
                            ui,
                            &page.loading_message,
                            None,
                            font_scale,
                            &p,
                            &mut emitted,
                        );
                    } else {
                        ui.add_space(16.0);
                        ui.label(RichText::new(&page.loading_message).color(p.text_muted));
                    }
                    return emitted;
                }
                if roots.is_empty() && page.auth_recovery.is_none() && page.error.is_none() {
                    show_egui_empty_state(ui, &empty_message, empty_action, font_scale, &p, &mut emitted);
                    return emitted;
                }

                let vstate = &mut tab_cache.stream;
                vstate.set_scroll_prefs(ctx.scroll);
                vstate.ensure_geometry_keys(width_key, filter_key);

                let total_items = roots.len() + usize::from(load_more.is_some());
                if let Some(fk) = page.focus_item_key
                    && let Some(pos) = roots.iter().position(|n| node_contains_key(n, fk))
                {
                    vstate.stream.focused_idx = pos;
                }

                let mut card_msgs: Vec<M> = Vec::new();
                let mut push_msg = |m: M| card_msgs.push(m);
                vstate.show_virtual_cards_estimated(
                    ui,
                    (prefix, "stream", tab_id),
                    filter_key,
                    page.state_hash,
                    total_items,
                    |idx| roots.get(idx).map_or(LOAD_MORE_ITEM_KEY, |n| n.item_key),
                    |idx, _| {
                        roots.get(idx).map_or(72.0, |n| {
                            let mut h = 96.0f32;
                            if let Some(ref grid) = n.spec.media_grid
                                && !grid.tiles.is_empty()
                            {
                                h += if n.spec.has_expanded_media() {
                                    n.spec
                                        .effective_max_expanded_height(ctx.window_size.y, false)
                                } else {
                                    150.0
                                };
                            }
                            if n.spec.quoted_card.is_some() {
                                h += 64.0;
                            }
                            h += n.spec.estimate_body_blocks_embed_height(font_scale, false);
                            h + (n.children.len().min(6) as f32) * 80.0
                        })
                    },
                    16.0,
                    16.0,
                    8.0,
                    &p,
                    |ui, idx| {
                        if let Some(node) = roots.get(idx) {
                            let rects = render_egui_standard_nested_node(
                                ui,
                                node,
                                None,
                                prefix,
                                tab_id,
                                0,
                                max_visual_depth,
                                stream_avail_w,
                                ctx.window_size.y,
                                font_scale,
                                false,
                                &p,
                                ctx.hint_mode,
                                media,
                                ctx.image_scaling_mode,
                                &mut push_msg,
                            );
                            (node.item_key, rects)
                        } else if let Some(ref lm) = load_more {
                            let resp =
                                show_egui_load_more_button(ui, lm, font_scale, &p, &mut push_msg);
                            (
                                LOAD_MORE_ITEM_KEY,
                                CardSlotRects {
                                    card_rect: resp.rect,
                                    body_rect: resp.rect,
                                    media_rect: None,
                                },
                            )
                        } else {
                            let r = ui.max_rect();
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
                emitted.extend(card_msgs);
                let new_y = vstate.stream.scroll_y;
                let new_ch = vstate.stream.content_height;
                if (new_y - last_y).abs() > 1.0
                    || (vp_w - last_vp_w).abs() > 1.0
                    || (vp_h - last_vp_h).abs() > 1.0
                    || (new_ch - last_ch).abs() > 16.0
                {
                    tab_cache.last_viewport = Some((new_y, vp_w, vp_h, new_ch));
                    emitted.push((callbacks.on_scroll)(tab_id, vp_w, vp_h, new_y, new_ch));
                }
            }
        }

        let last_hover_key_id = egui_std_last_hover_key_slot_id(prefix, tab_id);
        let active_hover = if ctx.quote_hover_preview
            && ctx.hint_mode.is_none()
            && !hover_previews.is_empty()
            && !crate::quote_hover_preview::should_dismiss_quote_hover_this_frame(ui.ctx())
        {
            ui.ctx().data(|d| {
                d.get_temp::<crate::quote_hover_preview::EguiQuoteHoverHit<String>>(hover_slot_id)
            })
        } else {
            None
        };
        let next_key = active_hover.as_ref().map(|h| h.target_key.clone());
        crate::quote_hover_preview::sync_quote_hover_target_key(
            ui.ctx(),
            last_hover_key_id,
            next_key,
        );
        if let Some(hit) = active_hover
            && let Some(raw_card) = hover_previews.get(&hit.target_key)
        {
            let card = raw_card.with_parent_origin_keys(&hit.origin_keys);
            crate::quote_hover_preview::show_quote_hover_preview(
                ui.ctx(),
                hit.pointer_pos,
                &card,
                &p,
                font_scale,
                media,
            );
        }

        emitted
    }
}

fn node_contains_key<M>(node: &NestedCardNode<StreamCardSpec<M>>, key: u64) -> bool {
    if node.item_key == key {
        return true;
    }
    node.children.iter().any(|c| node_contains_key(c, key))
}

fn show_egui_load_more_button<M: Clone>(
    ui: &mut egui::Ui,
    lm: &StreamLoadMoreSpec<M>,
    font_scale: f32,
    p: &AppPalette,
    emit: &mut dyn FnMut(M),
) -> egui::Response {
    let label = if lm.is_loading {
        "Loading..."
    } else {
        lm.label.as_str()
    };
    let btn = egui::Button::new(
        RichText::new(label)
            .size(scaled_font_pt(12.5, font_scale))
            .color(p.text_primary),
    )
    .fill(p.bg_card)
    .stroke(Stroke::new(
        if lm.is_focused { 2.0 } else { 1.0 },
        if lm.is_focused {
            p.accent
        } else {
            p.border_subtle
        },
    ))
    .corner_radius(CornerRadius::same(6));
    let resp = ui.add_enabled(!lm.is_loading, btn);
    if resp.clicked() {
        emit(lm.on_click.clone());
    }
    resp
}

fn show_egui_standard_header<M: Clone>(
    ui: &mut egui::Ui,
    spec: &StreamCardSpec<M>,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    emit: &mut dyn FnMut(M),
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for chip in &spec.header_chips {
            if chip.is_pill {
                if let Some(ptone) = chip.pill_tone {
                    let tc = tone_color(ptone, p);
                    let pt = scaled_font_pt(11.0, font_scale);
                    let resp = Frame::NONE
                        .fill(p.bg_card_alt)
                        .stroke(Stroke::new(1.0, tc))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if let Some(ic) = chip.icon {
                                    crate::icons::egui_icon(ui, ic, pt, tc);
                                }
                                if !chip.text.is_empty() {
                                    ui.label(RichText::new(&chip.text).size(pt).color(tc));
                                }
                            });
                        })
                        .response;
                    if !for_screenshot && let Some(ref msg) = chip.on_click {
                        let click_resp = resp
                            .interact(egui::Sense::click())
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        crate::universal_card::note_inner_response_consumption(
                            ui.ctx(),
                            &click_resp,
                        );
                        if click_resp.clicked() {
                            emit(msg.clone());
                        }
                    }
                } else if !for_screenshot && let Some(ref msg) = chip.on_click {
                    if universal_card_clickable_pill_scaled(ui, &chip.text, font_scale, p)
                        .clicked()
                    {
                        emit(msg.clone());
                    }
                } else {
                    universal_card_pill_scaled(ui, &chip.text, font_scale, p);
                }
                continue;
            }
            let col = tone_color(chip.tone, p);
            let pt = scaled_font_pt(12.0, font_scale);
            if !for_screenshot && !chip.highlight_ranges.is_empty() && chip.on_click.is_none() {
                let spans = scry_core::split_spans_with_match_ranges(
                    vec![scry_core::RichTextSpan::<()>::plain(chip.text.clone())],
                    &chip.highlight_ranges,
                );
                let mut job = egui::text::LayoutJob::default();
                let font_id = egui::FontId::proportional(pt);
                let base_fmt = egui::TextFormat {
                    font_id: font_id.clone(),
                    color: col,
                    ..Default::default()
                };
                let hl_fmt = egui::TextFormat {
                    font_id,
                    color: crate::theme::contrast_text_on_highlight(p),
                    background: p.match_highlight,
                    ..Default::default()
                };
                for sp in &spans {
                    job.append(
                        &sp.text,
                        0.0,
                        if sp.highlight {
                            hl_fmt.clone()
                        } else {
                            base_fmt.clone()
                        },
                    );
                }
                ui.label(job);
            } else if !for_screenshot && let Some(ref msg) = chip.on_click {
                if let Some(ic) = chip.icon {
                    let resp = Frame::NONE
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(Margin::symmetric(4, 1))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                crate::icons::egui_icon(ui, ic, pt, col);
                                if !chip.text.is_empty() {
                                    let mut rt = RichText::new(&chip.text).size(pt).color(col);
                                    if chip.bold {
                                        rt = rt.strong();
                                    }
                                    ui.label(rt);
                                }
                            });
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    crate::universal_card::note_inner_response_consumption(ui.ctx(), &resp);
                    if resp.clicked() {
                        emit(msg.clone());
                    }
                } else if !chip.text.is_empty() {
                    let mut rt = RichText::new(&chip.text).size(pt).color(col);
                    if chip.bold {
                        rt = rt.strong();
                    }
                    if ui.add(egui::Button::new(rt).frame(false)).clicked() {
                        emit(msg.clone());
                    }
                }
            } else {
                if let Some(ic) = chip.icon {
                    crate::icons::egui_icon(ui, ic, pt, col);
                }
                if !chip.text.is_empty() {
                    let mut rt = RichText::new(&chip.text).size(pt).color(col);
                    if chip.bold {
                        rt = rt.strong();
                    }
                    ui.label(rt);
                }
            }
        }
    });
}

fn standard_rich_text_color(
    style: scry_core::RichTextStyle,
    dimmed: bool,
    p: &AppPalette,
) -> egui::Color32 {
    match style {
        scry_core::RichTextStyle::Plain => {
            if dimmed {
                p.text_muted
            } else {
                p.text_primary
            }
        }
        scry_core::RichTextStyle::Muted | scry_core::RichTextStyle::Spoiler { .. } => p.text_muted,
        scry_core::RichTextStyle::Accent | scry_core::RichTextStyle::Callout => p.accent,
        scry_core::RichTextStyle::QuoteLink => crate::rich_text::rich_quote_link_color(p),
        scry_core::RichTextStyle::AccentOrange => p.accent_orange,
        scry_core::RichTextStyle::Quote => p.accent_green,
        scry_core::RichTextStyle::PinkQuote | scry_core::RichTextStyle::Danger => p.danger,
        scry_core::RichTextStyle::InlineCode | scry_core::RichTextStyle::BlockCode => {
            p.text_secondary
        }
        scry_core::RichTextStyle::MathInline | scry_core::RichTextStyle::MathBlock { .. } => {
            p.text_primary
        }
    }
}

fn show_egui_empty_state<M>(
    ui: &mut egui::Ui,
    empty_message: &str,
    empty_action: Option<StreamEmptyActionSpec<M>>,
    font_scale: f32,
    p: &AppPalette,
    emitted: &mut Vec<M>,
) {
    let estimated_content_h = if empty_action.is_some() {
        scaled_font_pt(58.0, font_scale)
    } else {
        scaled_font_pt(22.0, font_scale)
    };
    let top_pad = ((ui.available_height() - estimated_content_h) * 0.5).max(24.0);
    ui.add_space(top_pad);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(empty_message)
                .size(scaled_font_pt(13.5, font_scale))
                .color(p.text_muted),
        );
        if let Some(action) = empty_action {
            ui.add_space(10.0);
            if ui_toolbar_button(ui, &action.label, p).clicked() {
                emitted.push(action.on_click);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn show_egui_rich_text_spans<M: Clone>(
    ui: &mut egui::Ui,
    spans: &[scry_core::RichTextSpan<M>],
    font_size_pt: f32,
    dimmed: bool,
    p: &AppPalette,
    prefix: &str,
    tab_id: TabId,
    origin_key: Option<&str>,
    for_screenshot: bool,
    hint_mode: Option<&HintModeState>,
    hint_id_for_link: impl Fn(usize) -> String,
    emit: &mut dyn FnMut(M),
) {
    let mut link_idx = 0usize;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for span in spans {
            let is_hidden_spoiler = matches!(
                span.style,
                scry_core::RichTextStyle::Spoiler { revealed: false }
            );
            let color = standard_rich_text_color(span.style, dimmed, p);
            let display_text = if is_hidden_spoiler {
                "[spoiler]"
            } else {
                span.text.as_str()
            };
            let mut rt = RichText::new(display_text).size(font_size_pt).color(color);
            if span.bold || span.is_parent_ref {
                rt = rt.strong();
            }
            if matches!(span.style, scry_core::RichTextStyle::MathInline) {
                rt = rt.italics();
            }
            if span.underline {
                rt = rt.underline();
            }
            if is_hidden_spoiler {
                rt = rt.background_color(p.bg_surface);
            } else if span.highlight {
                rt = rt
                    .color(crate::theme::contrast_text_on_highlight(p))
                    .background_color(p.match_highlight);
            } else if let scry_core::RichTextStyle::MathBlock { boxed } = span.style {
                rt = rt.background_color(if boxed { p.bg_card_hover } else { p.bg_input });
            }
            if matches!(
                span.style,
                scry_core::RichTextStyle::InlineCode | scry_core::RichTextStyle::BlockCode
            ) {
                rt = rt.monospace();
            }
            if let Some(ref target) = span.link {
                if !for_screenshot
                    && let Some(hm) = hint_mode
                    && let Some(badge) = hm.badge_for(&hint_id_for_link(link_idx))
                {
                    crate::hint_mode::ui_inline_hint_badge(ui, badge, p);
                }
                link_idx += 1;
                show_hoverable_link_label(
                    ui,
                    rt,
                    target,
                    span.hover_preview_key.as_deref(),
                    origin_key,
                    prefix,
                    tab_id,
                    for_screenshot,
                    emit,
                );
            } else {
                ui.label(rt);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn show_egui_standard_body<M: Clone>(
    ui: &mut egui::Ui,
    spec: &StreamCardSpec<M>,
    prefix: &str,
    tab_id: TabId,
    pill_bg: egui::Color32,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&HintModeState>,
    emit: &mut dyn FnMut(M),
) {
    if spec.is_filtered_stub {
        let label = spec
            .filtered_stub_label
            .as_deref()
            .unwrap_or("Click to reveal filtered item");
        let rt = RichText::new(label)
            .size(scaled_font_pt(12.0, font_scale))
            .color(p.text_muted);
        if !for_screenshot && let Some(ref msg) = spec.on_reveal_stub {
            if ui.button(rt).clicked() {
                emit(msg.clone());
            }
        } else {
            ui.label(rt);
        }
        return;
    }

    let card_hint_badge = (!for_screenshot)
        .then(|| {
            let hid = stream_card_hint_id(prefix, spec.item_key);
            hint_mode.and_then(|hm| hm.badge_for(&hid))
        })
        .flatten();
    if let Some((ref title, ref on_title_click)) = spec.title
        && !title.is_empty()
    {
        let rt = RichText::new(title)
            .size(scaled_font_pt(13.5, font_scale))
            .strong()
            .color(if spec.dimmed {
                p.text_muted
            } else {
                p.text_primary
            });
        ui.horizontal_wrapped(|ui| {
            if let Some(badge) = card_hint_badge {
                crate::hint_mode::ui_inline_hint_badge(ui, badge, p);
            }
            if !for_screenshot && let Some(msg) = on_title_click {
                if ui
                    .add(egui::Label::new(rt).sense(egui::Sense::click()))
                    .clicked()
                {
                    emit(msg.clone());
                }
            } else {
                ui.label(rt);
            }
        });
    } else if let Some(badge) = card_hint_badge {
        crate::hint_mode::ui_inline_hint_badge(ui, badge, p);
    }

    if !spec.body_blocks.is_empty() {
        let mut link_idx_offset = 0usize;
        let mut rendered_any = false;
        for (block_idx, block) in spec.body_blocks.iter().enumerate() {
            match block {
                scry_core::BodyBlock::Text(spans) => {
                    if !spans.is_empty() {
                        if rendered_any {
                            ui.add_space(scry_core::LINK_EMBED_VERTICAL_GAP_PX);
                        }
                        let base_offset = link_idx_offset;
                        let link_count = spans.iter().filter(|s| s.link.is_some()).count();
                        show_egui_rich_text_spans(
                            ui,
                            spans,
                            scaled_font_pt(13.0, font_scale),
                            spec.dimmed,
                            p,
                            prefix,
                            tab_id,
                            card_hover_origin_key(spec),
                            for_screenshot,
                            hint_mode,
                            |idx| stream_span_hint_id(prefix, spec.item_key, base_offset + idx),
                            emit,
                        );
                        link_idx_offset += link_count;
                        rendered_any = true;
                    }
                }
                scry_core::BodyBlock::LinkEmbed(embed_spec) => {
                    if for_screenshot && !embed_spec.state.is_loaded() {
                        continue;
                    }
                    if rendered_any {
                        ui.add_space(scry_core::LINK_EMBED_VERTICAL_GAP_PX);
                    }
                    let embed_opts = crate::link_embed::EguiLinkEmbedOptions::new(
                        p,
                        font_scale,
                        ui.available_width(),
                    )
                    .for_screenshot(for_screenshot)
                    .with_hint_mode(hint_mode);
                    if let Some(msg) = crate::link_embed::show_link_embed(
                        ui,
                        (prefix, "link_embed", tab_id, spec.item_key, block_idx),
                        embed_spec,
                        &embed_opts,
                    ) {
                        emit(msg);
                    }
                    rendered_any = true;
                }
            }
        }
    } else if !spec.body_spans.is_empty() {
        show_egui_rich_text_spans(
            ui,
            &spec.body_spans,
            scaled_font_pt(13.0, font_scale),
            spec.dimmed,
            p,
            prefix,
            tab_id,
            card_hover_origin_key(spec),
            for_screenshot,
            hint_mode,
            |link_idx| stream_span_hint_id(prefix, spec.item_key, link_idx),
            emit,
        );
    }

    if let Some(ref poll) = spec.poll
        && !poll.options.is_empty()
    {
        ui.add_space(4.0);
        for opt in &poll.options {
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(8, 4))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.label(
                        RichText::new(opt)
                            .size(scaled_font_pt(12.0, font_scale))
                            .color(p.text_primary),
                    );
                });
            ui.add_space(2.0);
        }
        if !poll.summary.is_empty() {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                crate::icons::egui_icon(
                    ui,
                    scry_core::IconId::ChartColumn,
                    scaled_font_pt(11.0, font_scale),
                    p.text_muted,
                );
                ui.label(
                    RichText::new(&poll.summary)
                        .size(scaled_font_pt(11.0, font_scale))
                        .color(p.text_muted),
                );
            });
        }
    }

    if let Some(ref callout) = spec.callout {
        ui.add_space(4.0);
        egui::Frame::NONE
            .fill(p.bg_input)
            .stroke(Stroke::new(1.0, p.border_color))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(10, 7))
            .show(ui, |ui| {
                ui.set_min_width((ui.available_width() - 2.0).max(100.0));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let hdr_sz = scaled_font_pt(11.5, font_scale);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if let Some(icon_id) = callout.icon {
                            crate::icons::egui_icon(ui, icon_id, hdr_sz, p.accent);
                        }
                        ui.label(
                            RichText::new(&callout.title)
                                .size(hdr_sz)
                                .strong()
                                .color(p.text_secondary),
                        );
                    });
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
                        show_egui_rich_text_spans(
                            ui,
                            &mapped,
                            scaled_font_pt(12.0, font_scale),
                            spec.dimmed,
                            p,
                            prefix,
                            tab_id,
                            card_hover_origin_key(spec),
                            for_screenshot,
                            None,
                            |_| String::new(),
                            emit,
                        );
                    }
                });
            });
    }

    if let Some(ref q) = spec.quoted_card {
        ui.add_space(4.0);
        let qresp = Frame::new()
            .fill(crate::universal_card::nested_card_surface(p, false))
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if !for_screenshot
                        && q.on_click.is_some()
                        && let Some(badge) = hint_mode.and_then(|hm| {
                            hm.badge_for(&stream_quoted_card_hint_id(prefix, spec.item_key))
                        })
                    {
                        crate::hint_mode::ui_inline_hint_badge(ui, badge, p);
                    }
                    ui.label(
                        RichText::new(&q.author_label)
                            .size(scaled_font_pt(11.5, font_scale))
                            .strong()
                            .color(p.text_secondary),
                    );
                    if !q.timestamp_label.is_empty() {
                        ui.label(
                            RichText::new(&q.timestamp_label)
                                .size(scaled_font_pt(11.0, font_scale))
                                .color(p.text_muted),
                        );
                    }
                });
                if !q.body_spans.is_empty() {
                    show_egui_rich_text_spans(
                        ui,
                        &q.body_spans,
                        scaled_font_pt(12.0, font_scale),
                        spec.dimmed,
                        p,
                        prefix,
                        tab_id,
                        card_hover_origin_key(spec),
                        for_screenshot,
                        hint_mode,
                        |q_link_idx| stream_quoted_span_hint_id(prefix, spec.item_key, q_link_idx),
                        emit,
                    );
                }
                if !q.media_tiles.is_empty() {
                    let count = q.media_tiles.len().min(4);
                    let tile_w = match count {
                        1 => 180.0_f32,
                        2 => 136.0_f32,
                        _ => 100.0_f32,
                    };
                    let tile_sz = egui::Vec2::new(tile_w, 110.0);
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = egui::Vec2::splat(6.0);
                        let paint_ph = |ui: &mut egui::Ui, label: &str| {
                            let (rect, _) = ui.allocate_exact_size(tile_sz, egui::Sense::hover());
                            if !ui.is_sizing_pass() && ui.is_rect_visible(rect) {
                                ui.painter().rect(
                                    rect,
                                    CornerRadius::same(4),
                                    p.bg_input,
                                    Stroke::new(1.0, p.border_subtle),
                                    egui::StrokeKind::Inside,
                                );
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    label,
                                    egui::FontId::proportional(scaled_font_pt(11.0, font_scale)),
                                    p.text_muted,
                                );
                            }
                        };
                        for mt in q.media_tiles.iter().take(4) {
                            if mt.sensitive_blurred {
                                paint_ph(ui, "Sensitive");
                            } else if let Some(ref tk) = mt.thumbnail {
                                let uri = crate::media::media_key_to_uri(tk);
                                let resp = ui.add(
                                    egui::Image::from_uri(uri)
                                        .texture_options(
                                            crate::media::trilinear_mipmap_texture_options(),
                                        )
                                        .fit_to_exact_size(tile_sz)
                                        .corner_radius(CornerRadius::same(4)),
                                );
                                if mt.is_video && !ui.is_sizing_pass() && ui.is_rect_visible(resp.rect) {
                                    let c = resp.rect.center();
                                    ui.painter().circle_filled(
                                        c,
                                        13.0,
                                        egui::Color32::from_rgba_unmultiplied(0, 0, 0, 165),
                                    );
                                    let tri = vec![
                                        egui::pos2(c.x - 4.0, c.y - 5.5),
                                        egui::pos2(c.x - 4.0, c.y + 5.5),
                                        egui::pos2(c.x + 6.0, c.y),
                                    ];
                                    ui.painter().add(egui::Shape::convex_polygon(
                                        tri,
                                        egui::Color32::WHITE,
                                        Stroke::NONE,
                                    ));
                                }
                            } else {
                                paint_ph(ui, if mt.is_video { "Video" } else { "Image" });
                            }
                        }
                    });
                }
                if let Some(ref meta) = q.meta_label
                    && !meta.is_empty()
                {
                    ui.label(
                        RichText::new(meta)
                            .size(scaled_font_pt(11.0, font_scale))
                            .color(p.text_muted),
                    );
                }
            })
            .response;
        if !for_screenshot
            && let Some(ref msg) = q.on_click
            && qresp.interact(egui::Sense::click()).clicked()
        {
            emit(msg.clone());
        }
    }

    if !spec.media_pills.is_empty() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for mp in &spec.media_pills {
                let col = if mp.is_expanded {
                    p.accent
                } else {
                    p.text_secondary
                };
                let rt = RichText::new(&mp.label)
                    .size(scaled_font_pt(11.5, font_scale))
                    .color(col);
                if !for_screenshot && let Some(ref msg) = mp.on_click {
                    if ui
                        .add(
                            egui::Button::new(rt)
                                .fill(pill_bg)
                                .stroke(Stroke::new(1.0, p.border_subtle)),
                        )
                        .clicked()
                    {
                        emit(msg.clone());
                    }
                } else {
                    ui.label(rt);
                }
            }
        });
    }

    if !spec.embeds.is_empty() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (embed_idx, emb) in spec.embeds.iter().enumerate() {
                let rt = RichText::new(&emb.label)
                    .size(scaled_font_pt(11.5, font_scale))
                    .color(p.accent);
                if !for_screenshot && let Some(ref msg) = emb.on_click {
                    if ui
                        .add(
                            egui::Button::new(rt)
                                .fill(pill_bg)
                                .stroke(Stroke::new(1.0, p.border_subtle)),
                        )
                        .clicked()
                    {
                        emit(msg.clone());
                    }
                    if let Some(badge) = hint_mode
                        .and_then(|hm| hm.badge_for(&stream_embed_hint_id(prefix, spec.item_key, embed_idx)))
                    {
                        crate::hint_mode::ui_inline_hint_badge(ui, badge, p);
                    }
                } else {
                    ui.label(rt);
                }
            }
        });
    }

    if !for_screenshot && let Some(ref banner) = spec.inline_banner {
        ui.add_space(4.0);
        let bcol = tone_color(banner.tone, p);
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, bcol))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(8, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.label(
                        RichText::new(&banner.prompt)
                            .size(scaled_font_pt(11.5, font_scale))
                            .color(bcol),
                    );
                    for act in &banner.actions {
                        show_egui_stream_pill(
                            ui,
                            act,
                            pill_bg,
                            font_scale,
                            false,
                            prefix,
                            tab_id,
                            card_hover_origin_key(spec),
                            p,
                            emit,
                        );
                    }
                });
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn show_egui_stream_pill<M: Clone>(
    ui: &mut egui::Ui,
    pill: &scry_core::StreamFooterPillSpec<M>,
    pill_bg: egui::Color32,
    font_scale: f32,
    for_screenshot: bool,
    prefix: &str,
    tab_id: TabId,
    origin_key: Option<&str>,
    p: &AppPalette,
    emit: &mut dyn FnMut(M),
) {
    let col = pill
        .active_tone
        .map_or_else(|| tone_color(pill.tone, p), |at| tone_color(at, p));
    let pt = scaled_font_pt(11.5, font_scale);
    let make_label_rt = |color: egui::Color32| {
        let rt = RichText::new(&pill.label).size(pt).color(color);
        if pill.is_parent_ref { rt.strong() } else { rt }
    };

    let resp = if !for_screenshot && let Some(ref msg) = pill.on_click {
        let stroke = if let Some(at) = pill.active_tone {
            Stroke::new(1.0, tone_color(at, p))
        } else if pill.ghost {
            Stroke::NONE
        } else {
            Stroke::new(1.0, p.border_subtle)
        };
        let fill = if pill.ghost {
            egui::Color32::TRANSPARENT
        } else {
            pill_bg
        };
        let resp = if let Some(ic) = pill.icon {
            let mut prepared = Frame::NONE
                .fill(fill)
                .stroke(stroke)
                .corner_radius(CornerRadius::same(4))
                .inner_margin(Margin::symmetric(if pill.ghost { 5 } else { 7 }, 2))
                .begin(ui);
            prepared.content_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                crate::icons::egui_icon(ui, ic, pt, col);
                if !pill.label.is_empty() {
                    ui.label(make_label_rt(col));
                }
            });
            let r = prepared
                .end(ui)
                .interact(egui::Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            crate::universal_card::note_inner_response_consumption(ui.ctx(), &r);
            r
        } else {
            let rt = make_label_rt(col);
            let r = ui.add(egui::Button::new(rt).fill(fill).stroke(stroke));
            crate::universal_card::note_inner_response_consumption(ui.ctx(), &r);
            r
        };
        if resp.clicked() {
            emit(msg.clone());
        } else if resp.middle_clicked()
            && let Some(ref mid) = pill.on_middle_click
        {
            crate::universal_card::mark_middle_press_consumed(ui.ctx());
            emit(mid.clone());
        }
        Some(resp)
    } else if pill.is_parent_ref && !pill.ghost {
        let r = Frame::NONE
            .fill(p.bg_card_alt)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if let Some(ic) = pill.icon {
                        crate::icons::egui_icon(ui, ic, pt, col);
                    }
                    if !pill.label.is_empty() {
                        ui.label(make_label_rt(col));
                    }
                });
            })
            .response;
        Some(r)
    } else if pill.icon.is_none() && !pill.ghost {
        let r = Frame::NONE
            .fill(p.bg_card_alt)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(4))
            .inner_margin(Margin::symmetric(6, 2))
            .show(ui, |ui| {
                ui.label(make_label_rt(p.text_primary));
            })
            .response;
        Some(r)
    } else {
        let r = ui
            .horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if let Some(ic) = pill.icon {
                    crate::icons::egui_icon(ui, ic, pt, col);
                }
                if !pill.label.is_empty() {
                    ui.label(make_label_rt(col));
                }
            })
            .response;
        Some(r)
    };

    let resp = if !for_screenshot
        && let Some(ref tip) = pill.tooltip
        && let Some(r) = resp
    {
        Some(r.on_hover_text(tip))
    } else {
        resp
    };

    if !for_screenshot
        && let Some(ref hkey) = pill.hover_preview_key
        && let Some(r) = resp
        && r.hovered()
        && let Some(pos) = ui.ctx().pointer_hover_pos()
    {
        let slot = egui_std_hover_preview_slot_id(prefix, tab_id);
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                slot,
                crate::quote_hover_preview::EguiQuoteHoverHit {
                    target_key: hkey.clone(),
                    origin_keys: origin_key.map(|k| vec![k.to_string()]).unwrap_or_default(),
                    pointer_pos: pos,
                },
            );
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn show_egui_standard_footer<M: Clone>(
    ui: &mut egui::Ui,
    spec: &StreamCardSpec<M>,
    pill_bg: egui::Color32,
    font_scale: f32,
    for_screenshot: bool,
    prefix: &str,
    tab_id: TabId,
    p: &AppPalette,
    hint_mode: Option<&HintModeState>,
    emit: &mut dyn FnMut(M),
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for pill in &spec.footer_pills {
            if for_screenshot && pill.on_click.is_some() && !pill.show_in_screenshot {
                continue;
            }
            if !for_screenshot
                && let Some(ref hid) = pill.hint_id
                && let Some(badge) = hint_mode.and_then(|hm| hm.badge_for(hid))
            {
                crate::hint_mode::ui_inline_hint_badge(ui, badge, p);
            }
            show_egui_stream_pill(
                ui,
                pill,
                pill_bg,
                font_scale,
                for_screenshot,
                prefix,
                tab_id,
                card_hover_origin_key(spec),
                p,
                emit,
            );
        }
    });
}

/// Optional widget-ID and media-tab overrides for standalone `egui` [`StreamCardSpec`] renders
/// (such as `UnifiedFeed` or `XPlugin`).
#[derive(Default)]
pub struct StandardEguiCardOverrides {
    pub card_id: Option<egui::Id>,
    pub media_tab_id: Option<Option<TabId>>,
}

/// Geometry metadata returned by [`render_egui_standard_standalone_card`].
pub struct StandardEguiCardOutput {
    pub slot_rects: CardSlotRects,
    pub media_rects: Vec<(usize, egui::Rect)>,
}

/// Renders a single standalone [`StreamCardSpec<M>`] via `scry-egui`'s canonical
/// `StandardPluginView` card renderer.
#[allow(clippy::too_many_arguments)]
pub fn render_egui_standard_standalone_card<M: Clone>(
    ui: &mut egui::Ui,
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
    media: Option<&scry_runtime::MediaStore>,
    image_scaling_mode: scry_core::ImageScalingMode,
    overrides: &StandardEguiCardOverrides,
    emit: &mut dyn FnMut(M),
) -> StandardEguiCardOutput {
    let avail_w = avail_width.max(MIN_NESTED_CARD_WIDTH_PX);
    let mctx = EguiCardMeasureCtx {
        viewport_height,
        font_scale,
        for_screenshot,
        media,
    };
    let padding = spec.padding_override.unwrap_or(STANDARD_ROOT_CARD_PADDING);
    let outer_w = egui_card_outer_width(ui.ctx(), spec, padding, avail_w, mctx);
    let bg_override = spec.is_category_header.then_some(p.bg_surface);
    let semantic_border = spec
        .border_tone
        .map(|(tone, width)| (tone_color(tone, p), width))
        .or_else(|| spec.is_sticky.then_some((p.accent_orange, 1.0)))
        .or_else(|| (spec.is_selected && !for_screenshot).then_some((p.accent, 1.5)));

    render_egui_standard_card_inner(
        ui,
        spec,
        card_idx,
        prefix,
        tab_id,
        outer_w,
        padding,
        bg_override,
        semantic_border,
        viewport_height,
        font_scale,
        for_screenshot,
        p,
        hint_mode,
        media,
        image_scaling_mode,
        overrides,
        None,
        emit,
    )
}

type EguiExtraChildrenFn<'a, M> = &'a dyn Fn(&mut egui::Ui, &RefCell<Vec<M>>);

#[allow(clippy::too_many_arguments)]
fn render_egui_standard_card_inner<M: Clone>(
    ui: &mut egui::Ui,
    spec: &StreamCardSpec<M>,
    card_idx: usize,
    prefix: &str,
    tab_id: TabId,
    outer_w: f32,
    padding: CardPadding,
    bg_override: Option<egui::Color32>,
    semantic_border: Option<(egui::Color32, f32)>,
    viewport_height: f32,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&HintModeState>,
    media: Option<&scry_runtime::MediaStore>,
    image_scaling_mode: scry_core::ImageScalingMode,
    overrides: &StandardEguiCardOverrides,
    extra_children_fn: Option<EguiExtraChildrenFn<'_, M>>,
    emit: &mut dyn FnMut(M),
) -> StandardEguiCardOutput {
    if spec.is_filtered_stub && spec.filtered_stub_reason.is_some() {
        let stub_spec = CollapsedCardStubSpec::new(
            spec.filtered_stub_label
                .as_deref()
                .unwrap_or("Filtered item"),
            spec.filtered_stub_reason
                .as_deref()
                .map(std::borrow::Cow::Borrowed),
        );
        let mut stub_card = UniversalCard::new(card_idx, p)
            .outer_width(Some(outer_w))
            .padding(padding)
            .font_scale(font_scale)
            .for_screenshot(for_screenshot);
        if !for_screenshot {
            if let Some(cid) = overrides.card_id {
                stub_card = stub_card.id(cid);
            }
            stub_card = stub_card
                .focused(spec.is_focused)
                .matched(spec.is_matched);
        }
        let resp = stub_card.collapsed_stub(stub_spec).show(ui);
        if !for_screenshot {
            if resp.stub_toggle_clicked
                && let Some(ref msg) = spec.on_reveal_stub
            {
                emit(msg.clone());
            } else if resp.clicked
                && let Some(ref msg) = spec.on_click
            {
                emit(msg.clone());
            }
        }
        return StandardEguiCardOutput {
            slot_rects: CardSlotRects {
                card_rect: resp.card_rect,
                body_rect: resp.body_rect,
                media_rect: resp.media_rect,
            },
            media_rects: Vec::new(),
        };
    }

    let pending: RefCell<Vec<M>> = RefCell::new(Vec::new());
    let pending_ref = &pending;
    let media_rects_cell: RefCell<Vec<(usize, egui::Rect)>> = RefCell::new(Vec::new());
    let media_rects_ref = &media_rects_cell;

    let mut card = UniversalCard::new(card_idx, p)
        .outer_width(Some(outer_w))
        .padding(padding)
        .font_scale(font_scale)
        .focused(spec.is_focused && !for_screenshot)
        .matched(spec.is_matched && !for_screenshot)
        .pointer_cursor(!for_screenshot && spec.on_click.is_some())
        .for_screenshot(for_screenshot)
        .background_override(bg_override)
        .semantic_border(semantic_border);
    if !for_screenshot {
        if let Some(cid) = overrides.card_id {
            card = card.id(cid);
        } else if !spec.nested_path.is_empty() {
            card = card.id(egui::Id::unique((
                prefix,
                "nested_card",
                tab_id,
                &spec.nested_path,
            )));
        }
        if spec.on_toggle_select.is_some() {
            card = card.selectable(spec.is_selected);
        }
        if spec.on_collapse_stub.is_some() {
            card = card.expanded_filter_stub(true);
        }
        if spec.on_click.is_some() {
            card = card.sense_click(true);
        }
        if spec.on_middle_click.is_some() {
            card = card.sense_middle_click(true);
        }
    }

    if !spec.header_chips.is_empty() {
        card = card.header_left(move |ui| {
            let mut push = |m: M| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            show_egui_standard_header(ui, spec, font_scale, for_screenshot, p, &mut push);
        });
    }

    let pill_bg = if bg_override.is_none() && !card_idx.is_multiple_of(2) {
        p.bg_card
    } else {
        p.bg_card_alt
    };

    if !for_screenshot && !spec.right_header_pills.is_empty() {
        card = card.header_right(move |ui| {
            let mut push = |m: M| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            for pill in &spec.right_header_pills {
                if let Some(ref hid) = pill.hint_id
                    && let Some(badge) = hint_mode.and_then(|hm| hm.badge_for(hid))
                {
                    crate::hint_mode::ui_inline_hint_badge(ui, badge, p);
                }
                if pill.ghost || pill.icon.is_some() {
                    show_egui_stream_pill(
                        ui,
                        pill,
                        pill_bg,
                        font_scale,
                        false,
                        prefix,
                        tab_id,
                        card_hover_origin_key(spec),
                        p,
                        &mut push,
                    );
                } else {
                    let btn_resp = universal_card_action_button_scaled(
                        ui,
                        &pill.label,
                        font_scale,
                        pill.on_click.is_some(),
                        p,
                    );
                    if btn_resp.clicked()
                        && let Some(ref msg) = pill.on_click
                    {
                        push(msg.clone());
                    } else if btn_resp.middle_clicked()
                        && let Some(ref mid) = pill.on_middle_click
                    {
                        crate::universal_card::mark_middle_press_consumed(ui.ctx());
                        push(mid.clone());
                    }
                }
            }
        });
    }

    for sub_line in &spec.sub_headers {
        let sub_icon = sub_line.icon;
        let sub_text = sub_line.text.clone();
        let sub_col = if sub_line.is_active {
            p.accent
        } else {
            tone_color(sub_line.tone, p)
        };
        let sub_active = sub_line.is_active;
        let sub_click = sub_line.on_click.clone();
        card = card.push_sub_header(move |ui| {
            let pt = scaled_font_pt(11.5, font_scale);
            let show_inner = |ui: &mut egui::Ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if let Some(ic) = sub_icon {
                        crate::icons::egui_icon(ui, ic, pt, sub_col);
                    }
                    ui.label(RichText::new(&sub_text).size(pt).color(sub_col));
                });
            };
            if !for_screenshot && let Some(ref msg) = sub_click {
                let resp = Frame::NONE
                    .fill(if sub_active {
                        p.bg_card_alt
                    } else {
                        egui::Color32::TRANSPARENT
                    })
                    .stroke(if sub_active {
                        Stroke::new(1.0, p.accent)
                    } else {
                        Stroke::NONE
                    })
                    .corner_radius(CornerRadius::same(4))
                    .inner_margin(Margin::symmetric(5, 2))
                    .show(ui, show_inner)
                    .response
                    .interact(egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                crate::universal_card::note_inner_response_consumption(ui.ctx(), &resp);
                if resp.clicked()
                    && let Ok(mut q) = pending_ref.try_borrow_mut()
                {
                    q.push(msg.clone());
                }
            } else {
                show_inner(ui);
            }
        });
    }

    if !spec.pills_row.is_empty() {
        card = card.pills_row(move |ui| {
            let mut push = |m: M| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(ref lbl) = spec.pills_row_label
                    && !lbl.is_empty()
                {
                    ui.label(
                        RichText::new(lbl)
                            .size(scaled_font_pt(11.0, font_scale))
                            .color(p.text_muted),
                    );
                }
                for pill in &spec.pills_row {
                    if !for_screenshot
                        && let Some(ref hid) = pill.hint_id
                        && let Some(badge) = hint_mode.and_then(|hm| hm.badge_for(hid))
                    {
                        crate::hint_mode::ui_inline_hint_badge(ui, badge, p);
                    }
                    show_egui_stream_pill(
                        ui,
                        pill,
                        pill_bg,
                        font_scale,
                        for_screenshot,
                        prefix,
                        tab_id,
                        card_hover_origin_key(spec),
                        p,
                        &mut push,
                    );
                }
            });
        });
    }

    let has_card_hint = !for_screenshot
        && hint_mode
            .and_then(|hm| hm.badge_for(&stream_card_hint_id(prefix, spec.item_key)))
            .is_some();
    let has_body = spec.is_filtered_stub
        || has_card_hint
        || spec.title.is_some()
        || !spec.body_spans.is_empty()
        || !spec.body_blocks.is_empty()
        || spec.poll.is_some()
        || spec.quoted_card.is_some()
        || !spec.media_pills.is_empty()
        || !spec.embeds.is_empty()
        || (!for_screenshot && spec.inline_banner.is_some());
    if has_body {
        card = card.body(move |ui| {
            let mut push = |m: M| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            show_egui_standard_body(
                ui,
                spec,
                prefix,
                tab_id,
                pill_bg,
                font_scale,
                for_screenshot,
                p,
                hint_mode,
                &mut push,
            );
        });
    }

    if let Some(ref grid) = spec.media_grid
        && !grid.tiles.is_empty()
        && let Some(store) = media
    {
        let inner_w = (outer_w - padding.left - padding.right - 4.0).max(200.0);
        let max_exp_h = spec.effective_max_expanded_height(viewport_height, for_screenshot);
        let item_key = spec.item_key;
        let media_tid = overrides.media_tab_id.unwrap_or(Some(tab_id));
        match grid.layout {
            StreamMediaLayout::PostBodyGrid => {
                card = card.media_after_body(move |ui| {
                    let mut card_grid = CardMediaGrid::for_item(item_key)
                        .tab_id(media_tid)
                        .layout_bounds(inner_w, max_exp_h)
                        .after_body(true)
                        .for_screenshot(for_screenshot)
                        .image_scaling_mode(image_scaling_mode);
                    for tile in grid.tiles.iter().take(scry_core::MAX_CARD_MEDIA_GRID_TILES) {
                        let mut t = CardMediaGridTile::new()
                            .attachment_idx(tile.attachment_idx)
                            .thumbnail_maybe(tile.thumbnail.clone())
                            .full_media_maybe(tile.full_media.clone())
                            .thumbnail_dims(tile.thumbnail_dims.or(tile.natural_dims))
                            .natural_dims(tile.natural_dims)
                            .kind(tile.kind)
                            .expansion_mode(grid.tile_expansion_mode(tile))
                            .sub_focused(tile.is_sub_focused && !for_screenshot)
                            .sensitive_blurred(grid.tile_sensitive_blurred(tile));
                        if let Some(ref badge) = tile.badge_label {
                            t = t.badge_label(badge.clone());
                        }
                        card_grid = card_grid.push_tile(t);
                    }
                    let g_resp = card_grid.show(ui, store, p);
                    if !for_screenshot {
                        if let Ok(mut tr) = media_rects_ref.try_borrow_mut() {
                            for (idx, tile_resp) in g_resp.tiles.iter().enumerate() {
                                if let Some(tile) = grid.tiles.get(idx) {
                                    tr.push((tile.attachment_idx, tile_resp.rect));
                                }
                            }
                        }
                        for (idx, tile_resp) in g_resp.tiles.iter().enumerate() {
                            if let Some(tile) = grid.tiles.get(idx) {
                                if tile_resp.reveal_sensitive_clicked
                                    && let Some(ref msg) = tile.on_reveal_sensitive
                                    && let Ok(mut q) = pending_ref.try_borrow_mut()
                                {
                                    q.push(msg.clone());
                                } else if tile_resp.toggle_zoom_clicked
                                    && let Some(ref msg) = tile.on_toggle_zoom
                                    && let Ok(mut q) = pending_ref.try_borrow_mut()
                                {
                                    q.push(msg.clone());
                                } else if tile_resp.clicked
                                    && let Some(ref msg) = tile.on_press
                                    && let Ok(mut q) = pending_ref.try_borrow_mut()
                                {
                                    q.push(msg.clone());
                                }
                            }
                        }
                    }
                });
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
                    let cm = CardMedia::for_item_attachment(item_key, tile.attachment_idx)
                        .tab_id(media_tid)
                        .thumbnail_maybe(tile.thumbnail.clone())
                        .full_media_maybe(tile.full_media.clone())
                        .thumbnail_dims(tile.thumbnail_dims.or(tile.natural_dims))
                        .natural_dims(tile.natural_dims)
                        .kind(kind)
                        .max_thumbnail_box(max_thumbnail_box)
                        .expansion_mode(grid.tile_expansion_mode(tile))
                        .layout_bounds(inner_w, max_exp_h)
                        .for_screenshot(for_screenshot)
                        .image_scaling_mode(image_scaling_mode);
                    let push_down = cm.should_push_down(store);
                    let on_press = tile.on_press.clone();
                    let on_zoom = tile.on_toggle_zoom.clone();
                    card = card.push_media_item(
                        push_down,
                        tile.is_sub_focused && !for_screenshot,
                        move |ui| {
                            let m_resp = cm.show(ui, store, p);
                            if !for_screenshot {
                                if m_resp.toggle_zoom_clicked
                                    && let Some(ref msg) = on_zoom
                                    && let Ok(mut q) = pending_ref.try_borrow_mut()
                                {
                                    q.push(msg.clone());
                                } else if m_resp.toggle_expand_clicked
                                    && let Some(ref msg) = on_press
                                    && let Ok(mut q) = pending_ref.try_borrow_mut()
                                {
                                    q.push(msg.clone());
                                }
                            }
                        },
                    );
                }
            }
        }
    }

    let has_visible_footer = spec
        .footer_pills
        .iter()
        .any(|pill| !for_screenshot || pill.on_click.is_none() || pill.show_in_screenshot);
    if has_visible_footer {
        card = card.footer(move |ui| {
            let mut push = |m: M| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            show_egui_standard_footer(
                ui,
                spec,
                pill_bg,
                font_scale,
                for_screenshot,
                prefix,
                tab_id,
                p,
                hint_mode,
                &mut push,
            );
        });
    }

    if let Some(extra_fn) = extra_children_fn {
        card = card.extra_children(move |ui| {
            extra_fn(ui, pending_ref);
        });
    }

    let resp = card.show(ui);
    if let Some(ref hkey) = spec.hover_target_key {
        crate::quote_hover_preview::maybe_paint_quote_hover_target_border(
            ui,
            resp.card_rect,
            p,
            for_screenshot,
            hint_mode.is_some(),
            egui_std_last_hover_key_slot_id(prefix, tab_id),
            std::slice::from_ref(hkey),
        );
    }
    let pending_msgs = pending.into_inner();
    let inner_acted = !pending_msgs.is_empty();
    for m in pending_msgs {
        emit(m);
    }
    if !for_screenshot && !spec.is_filtered_stub {
        if resp.stub_toggle_clicked
            && let Some(ref m) = spec.on_collapse_stub
        {
            emit(m.clone());
        }
        if resp.selection_toggled
            && let Some(ref m) = spec.on_toggle_select
        {
            emit(m.clone());
        }
        let mut attachment_selected = false;
        if let Some(slot_idx) = resp.attachment_clicked
            && let Some(msg) = spec
                .media_grid
                .as_ref()
                .and_then(|g| g.tiles.get(slot_idx))
                .and_then(|t| t.on_select.as_ref())
        {
            emit(msg.clone());
            attachment_selected = true;
        }
        if resp.middle_clicked
            && let Some(ref m) = spec.on_middle_click
        {
            emit(m.clone());
        } else if !inner_acted
            && !attachment_selected
            && !resp.selection_toggled
            && resp.clicked
            && let Some(ref m) = spec.on_click
        {
            emit(m.clone());
        }
    }

    let mut media_rects = media_rects_cell.into_inner();
    if media_rects.is_empty() && !resp.media_slot_rects.is_empty() {
        media_rects = resp.media_slot_rects.into_iter().enumerate().collect();
    }

    StandardEguiCardOutput {
        slot_rects: CardSlotRects {
            card_rect: resp.card_rect,
            body_rect: resp.body_rect,
            media_rect: resp.media_rect,
        },
        media_rects,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_standard_nested_node<M: Clone>(
    ui: &mut egui::Ui,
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
    media: Option<&scry_runtime::MediaStore>,
    image_scaling_mode: scry_core::ImageScalingMode,
    emit: &mut dyn FnMut(M),
) -> CardSlotRects {
    let avail_w = avail_width.max(MIN_NESTED_CARD_WIDTH_PX);
    let mctx = EguiCardMeasureCtx {
        viewport_height,
        font_scale,
        for_screenshot,
        media,
    };
    let computed_tree = if width_tree.is_none() {
        Some(resolve_egui_nested_widths(
            ui.ctx(),
            node,
            avail_w,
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
        || egui_card_outer_width(ui.ctx(), &node.spec, padding, avail_w, mctx),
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
    let overrides = StandardEguiCardOverrides::default();

    let children = &node.children;
    let child_avail = child_nested_avail_width(avail_w, rail_overhead);
    let render_children = |ui: &mut egui::Ui, pending_ref: &RefCell<Vec<M>>| {
        let mut push = |m: M| {
            if let Ok(mut q) = pending_ref.try_borrow_mut() {
                q.push(m);
            }
        };
        for (child_idx, child) in children.iter().enumerate() {
            if child_idx > 0 {
                ui.add_space(6.0);
            }
            let child_is_focused = !for_screenshot && child.spec.is_focused;
            let child_wt = active_tree.and_then(|t| t.children.get(child_idx));
            let _ = show_nested_card_rail(ui, child_is_focused, for_screenshot, p, |ui| {
                render_egui_standard_nested_node(
                    ui,
                    child,
                    child_wt,
                    prefix,
                    tab_id,
                    visual_depth.saturating_add(1),
                    max_visual_depth,
                    child_avail,
                    viewport_height,
                    font_scale,
                    for_screenshot,
                    p,
                    hint_mode,
                    media,
                    image_scaling_mode,
                    &mut push,
                )
            });
        }
    };
    let extra_fn: Option<EguiExtraChildrenFn<'_, M>> =
        (!children.is_empty() && can_indent_children).then_some(&render_children);

    let out = render_egui_standard_card_inner(
        ui,
        &node.spec,
        node.card_idx,
        prefix,
        tab_id,
        outer_w,
        padding,
        bg_override,
        semantic_border,
        viewport_height,
        font_scale,
        for_screenshot,
        p,
        hint_mode,
        media,
        image_scaling_mode,
        &overrides,
        extra_fn,
        emit,
    );

    if !node.children.is_empty() && !can_indent_children {
        for child in &node.children {
            ui.add_space(6.0);
            let _ = render_egui_standard_nested_node(
                ui,
                child,
                None,
                prefix,
                tab_id,
                visual_depth,
                max_visual_depth,
                avail_w,
                viewport_height,
                font_scale,
                for_screenshot,
                p,
                hint_mode,
                media,
                image_scaling_mode,
                emit,
            );
        }
    }

    out.slot_rects
}

/// Renders a slice of [`StreamCardSpec<M>`] (folding nested `raw_depth` trees) into an offscreen
/// [`RenderedScreenshot`] using `scry-egui`'s canonical offscreen screenshot pipeline.
#[allow(clippy::too_many_arguments)]
pub fn render_standard_cards_to_screenshot<M: Clone + 'static>(
    prefix: &str,
    cards: &[StreamCardSpec<M>],
    max_visual_depth: u16,
    width_mode: CardWidthMode,
    max_card_width: f32,
    width_px: u32,
    crop_to_content_width: bool,
    palette: AppPalette,
    font_scale: f32,
    private_bytes: scry_runtime::SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    let nodes = scry_core::build_nested_card_tree(cards.iter().enumerate().map(|(i, spec)| {
        (i, spec.item_key, spec.raw_depth, spec.clone())
    }));
    let avail_w = (width_px as f32 - 24.0).max(216.0);
    let mut opts = OffscreenRenderOptions::new(width_px, palette.bg_base);
    opts.palette = Some(palette);
    opts.crop_to_content_width = crop_to_content_width;
    let has_media = cards.iter().any(StreamCardSpec::has_any_media);
    let media_store = has_media.then(|| {
        scry_runtime::MediaStore::with_shared_private_bytes(private_bytes.clone())
            .without_progressive_async()
    });
    render_egui_offscreen_with_options(&opts, private_bytes, |ui| {
        let mut sink = |_m: M| {};
        let mut render_nodes = |ui: &mut egui::Ui, inner_w: f32| {
            ui.spacing_mut().item_spacing.y = 12.0;
            for node in &nodes {
                let _ = render_egui_standard_nested_node(
                    ui,
                    node,
                    None,
                    prefix,
                    0,
                    0,
                    max_visual_depth,
                    inner_w,
                    0.0,
                    font_scale,
                    true,
                    &palette,
                    None,
                    media_store.as_ref(),
                    scry_core::ImageScalingMode::TiledCpu,
                    &mut sink,
                );
            }
        };
        egui::Frame::NONE
            .fill(palette.bg_base)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                if !crop_to_content_width && width_mode == CardWidthMode::Fixed && max_card_width > 0.0
                {
                    let col_w = max_card_width.min(avail_w);
                    let side_pad = ((avail_w - col_w) * 0.5).max(0.0);
                    ui.set_min_width(avail_w);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if side_pad > 0.0 {
                            ui.add_space(side_pad);
                        }
                        ui.allocate_ui(egui::Vec2::new(col_w, 0.0), |ui| {
                            ui.set_min_width(col_w);
                            ui.set_max_width(col_w);
                            render_nodes(ui, col_w);
                        });
                    });
                } else {
                    if !crop_to_content_width {
                        ui.set_min_width(avail_w);
                    }
                    ui.set_max_width(avail_w);
                    render_nodes(ui, avail_w);
                }
            });
    })
}

/// Renders a typed [`scry_core::StandardScreenshotJob`] offscreen via `scry-egui`.
pub fn render_standard_screenshot_job(
    job: &scry_core::StandardScreenshotJob,
    private_bytes: &scry_runtime::SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    use crate::CustomColorsExt;
    if job.cards.is_empty() {
        return Err("No stream cards available to capture".to_string());
    }
    let palette = job.effective_theme.to_palette();
    render_standard_cards_to_screenshot(
        job.plugin_prefix,
        &job.cards,
        job.max_visual_depth,
        job.width_mode,
        job.max_card_width,
        (job.render_width.round() as u32).clamp(240, 8192),
        job.crop_to_content_width,
        palette,
        job.font_scale.clamp(0.5, 3.0),
        private_bytes.clone(),
    )
}

/// Canonical [`crate::OffscreenScreenshotRenderer`] for any standard plugin emitting a
/// [`scry_core::StandardScreenshotJob`].
pub fn standard_screenshot_renderer() -> crate::OffscreenScreenshotRenderer {
    std::sync::Arc::new(|payload, private_bytes| {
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
    fn egui_empty_state_emits_action_on_button_click_and_suppresses_when_none() {
        let ctx = egui::Context::default();
        let palette = AppPalette::default();
        let make_input = |events: Vec<egui::Event>| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            predicted_dt: 1.0 / 60.0,
            events,
            ..Default::default()
        };
        let run_frame = |events: Vec<egui::Event>, f: &mut dyn FnMut(&mut egui::Ui)| {
            let mut out = ctx.run_ui(make_input(events), f);
            out.textures_delta.clear();
        };

        // First pass: render the empty state and capture the button rect.
        let mut button_center = egui::Pos2::ZERO;
        run_frame(Vec::new(), &mut |ui| {
            let mut emitted: Vec<&'static str> = Vec::new();
            let before = ui.available_rect_before_wrap();
            show_egui_empty_state(
                ui,
                "No items loaded.",
                Some(StreamEmptyActionSpec {
                    label: "Refresh".to_string(),
                    on_click: "refresh",
                }),
                1.0,
                &palette,
                &mut emitted,
            );
            assert!(emitted.is_empty());
            // The button sits centered horizontally near the bottom of the empty-state block.
            let after = ui.min_rect();
            button_center = egui::pos2(before.center().x, after.bottom() - 8.0);
        });

        let click_events = |pressed: bool| {
            vec![
                egui::Event::PointerMoved(button_center),
                egui::Event::PointerButton {
                    pos: button_center,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };

        // Second pass: click at button_center (press then release across two frames).
        run_frame(click_events(true), &mut |ui| {
            let mut emitted: Vec<&'static str> = Vec::new();
            show_egui_empty_state(
                ui,
                "No items loaded.",
                Some(StreamEmptyActionSpec {
                    label: "Refresh".to_string(),
                    on_click: "refresh",
                }),
                1.0,
                &palette,
                &mut emitted,
            );
        });

        let mut clicked_msgs: Vec<&'static str> = Vec::new();
        run_frame(click_events(false), &mut |ui| {
            show_egui_empty_state(
                ui,
                "No items loaded.",
                Some(StreamEmptyActionSpec {
                    label: "Refresh".to_string(),
                    on_click: "refresh",
                }),
                1.0,
                &palette,
                &mut clicked_msgs,
            );
        });
        assert_eq!(clicked_msgs, vec!["refresh"]);

        // Passing None emits nothing even when clicked at the same position.
        let mut suppressed_msgs: Vec<&'static str> = Vec::new();
        run_frame(click_events(true), &mut |ui| {
            show_egui_empty_state(ui, "No items loaded.", None, 1.0, &palette, &mut suppressed_msgs);
        });
        run_frame(click_events(false), &mut |ui| {
            show_egui_empty_state(ui, "No items loaded.", None, 1.0, &palette, &mut suppressed_msgs);
        });
        assert!(suppressed_msgs.is_empty());
    }

    #[test]
    fn egui_standard_body_interleaves_link_embeds_and_suppresses_stubs_in_screenshot() {
        let ctx = egui::Context::default();
        let palette = AppPalette::default();
        let yt_key = scry_core::LinkEmbedKey::parse("https://youtu.be/dQw4w9WgXcQ").expect("yt");

        let make_card = |state: scry_core::LinkEmbedState| StreamCardSpec::<&'static str> {
            key: "c1".into(),
            item_key: 1,
            body_blocks: vec![
                scry_core::BodyBlock::Text(vec![scry_core::RichTextSpan::plain(
                    "Check https://youtu.be/dQw4w9WgXcQ",
                )]),
                scry_core::BodyBlock::LinkEmbed(scry_core::LinkEmbedSpec {
                    key: yt_key.clone(),
                    raw_url: "https://youtu.be/dQw4w9WgXcQ".into(),
                    state,
                    on_load: Some("load"),
                    on_primary: Some("primary"),
                    on_open_browser: Some("browser"),
                    hint_id: Some("demo:link_embed:1:0".into()),
                }),
            ],
            width_mode: CardWidthMode::Fixed,
            max_width_px: 520,
            ..Default::default()
        };

        let measure = |spec: &StreamCardSpec<&'static str>, for_screenshot: bool| -> f32 {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                predicted_dt: 1.0 / 60.0,
                ..Default::default()
            };
            let mut h = 0.0f32;
            let mut out = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let mut sink = |_| {};
                    let card_out = render_egui_standard_standalone_card(
                        ui,
                        spec,
                        0,
                        "demo",
                        1,
                        520.0,
                        600.0,
                        1.0,
                        for_screenshot,
                        &palette,
                        None,
                        None,
                        scry_core::ImageScalingMode::TiledCpu,
                        &StandardEguiCardOverrides::default(),
                        &mut sink,
                    );
                    h = card_out.slot_rects.card_rect.height();
                });
            });
            out.textures_delta.clear();
            h
        };

        let unloaded = make_card(scry_core::LinkEmbedState::Unloaded);
        let loaded = make_card(scry_core::LinkEmbedState::loaded(scry_core::LinkEmbedData {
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
        }));

        let h_unloaded_live = measure(&unloaded, false);
        let h_unloaded_shot = measure(&unloaded, true);
        let h_loaded_shot = measure(&loaded, true);

        assert!(
            h_unloaded_live > h_unloaded_shot + 20.0,
            "unloaded LinkEmbed stub must render in live mode ({h_unloaded_live}) and be suppressed in screenshot mode ({h_unloaded_shot})"
        );
        assert!(
            h_loaded_shot > h_unloaded_shot + 50.0,
            "loaded LinkEmbed card ({h_loaded_shot}) must render in screenshot mode compared to suppressed stub ({h_unloaded_shot})"
        );
    }
}
