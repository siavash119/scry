//! `iced` `0.15-dev` [`PluginView<RedditCore>`] implementation (`RedditIcedView`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use iced::widget::{Id, Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length, Task, Widget};
use scry_core::{CardMediaTileKind, CardWidthMode, TabId, TimestampDisplayMode};
use scry_iced::{
    AppPalette, CardMediaGrid, CardMediaGridTile, CoreUpdateContext, IntoRegisteredPlugin,
    KeyedVirtualColumn, MeasuredLayoutCache, MediaCache, PageLayout, PluginSnapshot,
    PluginStateRef, PluginView, PluginViewContext, RegisteredPluginBundle, StreamScrollFilter,
    Toolbar, ViewEvent, VirtualSliceMountSpec, compute_stream_geometry_key,
    mount_virtual_stream_slice, render_rich_text_spans, should_emit_stream_scroll, toolbar_button,
    toolbar_button_style, toolbar_toggle_button,
};
use scry_runtime::ScrollIntent;

use crate::core::card_spec::{
    RedditCardSpec, RedditCardTone, RedditHeaderItem, RedditMediaGrid, RedditNestedCardNode,
};
use crate::core::{RedditCore, RedditMessage, RedditTabSession};
use crate::model::route::{
    RedditCommentSort, RedditListingSort, RedditRoute, RedditSearchSort, RedditTimeRange,
    RedditUserTab,
};

#[derive(Debug, Clone)]
pub enum RedditIcedViewMsg {
    Noop,
}

#[derive(Default)]
pub struct RedditIcedView {
    smooth_keyboard_scrolling: bool,
    smooth_wheel_scrolling: bool,
    layout_caches: RwLock<HashMap<TabId, Arc<RwLock<MeasuredLayoutCache>>>>,
    private_tabs: RwLock<HashSet<TabId>>,
}

impl RedditIcedView {
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the per-tab [`MeasuredLayoutCache`] if this tab has been viewed.
    pub fn layout_cache(&self, tab_id: TabId) -> Option<Arc<RwLock<MeasuredLayoutCache>>> {
        self.layout_caches
            .read()
            .ok()
            .and_then(|guard| guard.get(&tab_id).cloned())
    }

    fn layout_cache_for_tab(&self, tab_id: TabId) -> Arc<RwLock<MeasuredLayoutCache>> {
        if let Ok(guard) = self.layout_caches.read()
            && let Some(cache) = guard.get(&tab_id)
        {
            return Arc::clone(cache);
        }
        let fresh = Arc::new(RwLock::new(MeasuredLayoutCache::default()));
        if let Ok(mut guard) = self.layout_caches.write() {
            return Arc::clone(
                guard
                    .entry(tab_id)
                    .or_insert_with(|| Arc::clone(&fresh)),
            );
        }
        fresh
    }

    fn compute_state_hash(
        core: &RedditCore,
        route: &RedditRoute,
        sess: &RedditTabSession,
        timestamp_mode: TimestampDisplayMode,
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

fn resolve_card_outer_width(spec: &RedditCardSpec, stream_avail_w: f32, font_scale: f32) -> f32 {
    let indent_px = f32::from(spec.nesting_depth) * 16.0;
    match spec.width_mode {
        CardWidthMode::Expand => stream_avail_w,
        CardWidthMode::Fixed => {
            if spec.max_width_px > 0.0 {
                (spec.max_width_px - indent_px)
                    .max(260.0)
                    .min(stream_avail_w)
            } else {
                stream_avail_w
            }
        }
        CardWidthMode::Tight => {
            spec.tight_width_px((stream_avail_w - indent_px).max(260.0), font_scale)
        }
    }
}

fn resolve_nested_root_outer_width(
    node: &RedditNestedCardNode,
    stream_avail_w: f32,
    max_visual_depth: u16,
    font_scale: f32,
) -> f32 {
    match node.spec.width_mode {
        CardWidthMode::Expand => stream_avail_w,
        CardWidthMode::Fixed => {
            if node.spec.max_width_px > 0.0 {
                node.spec.max_width_px.max(260.0).min(stream_avail_w)
            } else {
                stream_avail_w
            }
        }
        CardWidthMode::Tight => node.tight_width_px(stream_avail_w, max_visual_depth, font_scale),
    }
}

pub fn reddit_scroller_id(tab_id: TabId) -> Id {
    Id::from(format!("reddit_stream_scroll_{tab_id}"))
}

pub fn reddit_card_id(tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!("reddit_card_{tab_id}_{item_key}"))
}

impl IntoRegisteredPlugin for RedditCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, RedditIcedView::new())
    }
}

fn scaled_pt(base: f32, font_scale: f32) -> f32 {
    (base * font_scale).round().max(8.0)
}

fn scaled_card_pill<'a, Message: 'a>(
    label: impl Into<String>,
    font_size: f32,
    p: &AppPalette,
) -> Element<'a, Message> {
    let pal = *p;
    container(
        text(label.into())
            .size(font_size)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(pal.text_secondary),
    )
    .padding([4, 8])
    .style(move |_theme| container::Style {
        background: Some(pal.bg_input.into()),
        border: iced::Border {
            color: pal.border_color,
            width: 1.0,
            radius: 4.0.into(),
        },
        ..Default::default()
    })
    .boxed()
}

fn scaled_card_button<'a, Message: 'a + Clone>(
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

fn tone_color(tone: RedditCardTone, p: &AppPalette) -> iced::Color {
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
fn render_iced_reddit_media_grid<'a>(
    tab_id: TabId,
    item_key: u64,
    grid: RedditMediaGrid,
    sess: &RedditTabSession,
    media_cache: &MediaCache,
    inner_w: f32,
    ctx: &PluginViewContext<'a>,
    p: &AppPalette,
) -> Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>> {
    let mut card_grid = CardMediaGrid::for_item(item_key)
        .layout_bounds(inner_w.max(220.0), 520.0)
        .after_body(true)
        .view_context(ctx);
    let sub_id = grid.submission_id;
    let exp_mode = grid.expansion_mode;
    let blurred = grid.sensitive_blurred;
    for (tile_idx, tile) in grid.tiles.into_iter().take(4).enumerate() {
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
        let full_url = tile.full_key.unwrap_or_else(|| tile.thumb_key.clone());
        let mut t = CardMediaGridTile::for_item_tile(item_key, tile_idx)
            .thumbnail_maybe(tk)
            .full_media_maybe(fk)
            .natural_dims(dims)
            .kind(kind)
            .expansion_mode(exp_mode)
            .sensitive_blurred(blurred)
            .on_press(ViewEvent::Core(RedditMessage::ActivateMediaTile {
                tab_id,
                item_key,
                full_url: full_url.clone(),
                is_video: tile.is_video,
            }))
            .on_toggle_zoom(ViewEvent::Core(RedditMessage::ToggleMediaZoom {
                tab_id,
                item_key,
                full_url,
            }))
            .on_reveal_sensitive(ViewEvent::Core(RedditMessage::RevealSensitive {
                tab_id,
                submission_id: sub_id.clone(),
            }));
        if let Some(badge) = tile.badge {
            t = t.badge_label(badge);
        }
        card_grid = card_grid.push_tile(t);
    }
    card_grid.build(media_cache, p).element
}

#[allow(clippy::too_many_arguments)]
fn render_reddit_card<'a>(
    tab_id: TabId,
    item_key: u64,
    spec: RedditCardSpec,
    sess: &RedditTabSession,
    media_cache: &MediaCache,
    stream_avail_w: f32,
    ctx: &PluginViewContext<'a>,
    p: &AppPalette,
) -> Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>> {
    let pal = *p;
    let font_scale = scry_core::post_font_scale(ctx.post_font_size);
    let badge_pt = scaled_pt(11.0, font_scale);
    let header_pt = scaled_pt(12.0, font_scale);
    let body_pt = scaled_pt(13.0, font_scale);
    let quote_meta_pt = scaled_pt(11.0, font_scale);
    let quote_body_pt = scaled_pt(12.0, font_scale);
    let indent_px = f32::from(spec.nesting_depth) * 16.0;
    let tight_w = spec.tight_width_px((stream_avail_w - indent_px).max(260.0), font_scale);

    let mut card_col = column![].spacing(6).width(Length::Fill);

    if !spec.header_items.is_empty() {
        let mut hdr = row![].spacing(6).align_y(Alignment::Center);
        for item in spec.header_items {
            match item {
                RedditHeaderItem::Badge { label, .. } => {
                    hdr = hdr.push(scaled_card_pill(label, badge_pt, &pal));
                }
                RedditHeaderItem::Text { text: txt, tone, .. } => {
                    hdr = hdr.push(
                        text(txt)
                            .size(header_pt)
                            .color(tone_color(tone, &pal))
                            .boxed(),
                    );
                }
            }
        }
        card_col = card_col.push(hdr.wrap().boxed());
    }

    if !spec.body_spans.is_empty() {
        let rich = render_rich_text_spans(
            &spec.body_spans,
            body_pt,
            pal.text_primary,
            &pal,
            true,
            false,
            move |target| ViewEvent::Core(RedditMessage::OpenLink { tab_id, target }),
        );
        card_col = card_col.push(rich);
    }

    if let Some(grid) = spec.media_grid {
        let media_w = (stream_avail_w - indent_px - 28.0).max(220.0);
        card_col = card_col.push(render_iced_reddit_media_grid(
            tab_id,
            item_key,
            grid,
            sess,
            media_cache,
            media_w,
            ctx,
            &pal,
        ));
    }

    if let Some(quote) = spec.embedded_quote {
        let mut q_col = column![
            row![
                text(quote.author_label).size(quote_meta_pt).color(pal.accent),
                text(quote.timestamp_label)
                    .size(quote_meta_pt)
                    .color(pal.text_muted),
            ]
            .spacing(8)
            .boxed(),
            render_rich_text_spans(
                &quote.body_spans,
                quote_body_pt,
                pal.text_secondary,
                &pal,
                true,
                false,
                move |target| ViewEvent::Core(RedditMessage::OpenLink { tab_id, target }),
            ),
        ]
        .spacing(4);
        if let Some(meta) = quote.meta_label {
            q_col = q_col.push(text(meta).size(quote_meta_pt).color(pal.text_muted).boxed());
        }
        let q_box = container(q_col)
            .padding([8, 10])
            .width(Length::Fill)
            .style(move |_| container::Style {
                background: Some(pal.bg_surface.into()),
                border: iced::Border {
                    color: pal.border_subtle,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            });
        card_col = card_col.push(q_box.boxed());
    }

    if !spec.footer_pills.is_empty() {
        let mut ftr = row![].spacing(6).align_y(Alignment::Center);
        for pill in spec.footer_pills {
            if let Some(target) = pill.action {
                ftr = ftr.push(scaled_card_button(
                    pill.label,
                    badge_pt,
                    &pal,
                    ViewEvent::Core(RedditMessage::OpenLink { tab_id, target }),
                ));
            } else {
                ftr = ftr.push(scaled_card_pill(pill.label, badge_pt, &pal));
            }
        }
        card_col = card_col.push(ftr.wrap().boxed());
    }

    let border_col = if spec.is_focused {
        pal.accent
    } else if spec.is_selected {
        pal.accent_green
    } else {
        pal.border_subtle
    };

    let card_width = match spec.width_mode {
        scry_core::CardWidthMode::Expand => Length::Fill,
        scry_core::CardWidthMode::Fixed => {
            if spec.max_width_px > 0.0 {
                Length::Fixed((spec.max_width_px - indent_px).max(260.0).min(stream_avail_w))
            } else {
                Length::Fill
            }
        }
        scry_core::CardWidthMode::Tight => Length::Fixed(tight_w),
    };

    let card: Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>> = container(card_col)
        .id(reddit_card_id(tab_id, item_key))
        .padding([10, 12])
        .width(card_width)
        .style(move |_| container::Style {
            background: Some(pal.bg_card.into()),
            border: iced::Border {
                color: border_col,
                width: if spec.is_focused { 1.5 } else { 1.0 },
                radius: 6.0.into(),
            },
            ..Default::default()
        })
        .boxed();

    if indent_px > 0.0 {
        let rail_color = match spec.nesting_depth % 4 {
            1 => pal.accent,
            2 => pal.accent_orange,
            3 => pal.accent_green,
            _ => pal.border_subtle,
        };
        let rail = container(Space::new().width(Length::Fixed(2.0)).height(Length::Fill))
            .style(move |_| container::Style {
                background: Some(rail_color.into()),
                ..Default::default()
            });
        row![
            Space::new().width(Length::Fixed((indent_px - 6.0).max(0.0))),
            rail,
            Space::new().width(Length::Fixed(4.0)),
            card,
        ]
        .width(Length::Fill)
        .boxed()
    } else {
        card.boxed()
    }
}

const MIN_NESTED_CARD_WIDTH: f32 = 280.0;
const NESTED_INDENT_STEP: f32 = 14.0;

#[allow(clippy::too_many_arguments)]
fn render_reddit_nested_node<'a>(
    tab_id: TabId,
    node: RedditNestedCardNode,
    sess: &RedditTabSession,
    media_cache: &MediaCache,
    visual_depth: u16,
    max_visual_depth: u16,
    avail_width: f32,
    ctx: &PluginViewContext<'a>,
    p: &AppPalette,
) -> Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>> {
    let pal = *p;
    let font_scale = scry_core::post_font_scale(ctx.post_font_size);
    let badge_pt = scaled_pt(11.0, font_scale);
    let header_pt = scaled_pt(12.0, font_scale);
    let body_pt = scaled_pt(13.0, font_scale);
    let is_nested = visual_depth > 0;
    let tight_w = if is_nested {
        0.0
    } else {
        node.tight_width_px(avail_width, max_visual_depth, font_scale)
    };
    let bg_color = if !is_nested {
        pal.bg_card
    } else if visual_depth.is_multiple_of(2) {
        pal.bg_input_alt
    } else {
        pal.bg_input
    };
    let border_col = if node.spec.is_focused {
        pal.accent
    } else if node.spec.is_selected {
        pal.accent_green
    } else {
        pal.border_subtle
    };

    let mut card_col: iced::widget::Column<Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>>> =
        column![].spacing(6).width(Length::Fill);

    if !node.spec.header_items.is_empty() {
        let mut hdr = row![].spacing(6).align_y(Alignment::Center);
        for item in node.spec.header_items {
            match item {
                RedditHeaderItem::Badge { label, .. } => {
                    hdr = hdr.push(scaled_card_pill(label, badge_pt, &pal));
                }
                RedditHeaderItem::Text { text: txt, tone, .. } => {
                    hdr = hdr.push(
                        text(txt)
                            .size(header_pt)
                            .color(tone_color(tone, &pal))
                            .boxed(),
                    );
                }
            }
        }
        card_col = card_col.push(hdr.wrap().boxed());
    }

    if !node.spec.body_spans.is_empty() {
        let rich = render_rich_text_spans(
            &node.spec.body_spans,
            body_pt,
            pal.text_primary,
            &pal,
            true,
            false,
            move |target| ViewEvent::Core(RedditMessage::OpenLink { tab_id, target }),
        );
        card_col = card_col.push(rich);
    }

    if let Some(grid) = node.spec.media_grid {
        let media_w = (avail_width - 28.0).max(200.0);
        card_col = card_col.push(render_iced_reddit_media_grid(
            tab_id,
            node.item_key,
            grid,
            sess,
            media_cache,
            media_w,
            ctx,
            &pal,
        ));
    }

    if !node.spec.footer_pills.is_empty() {
        let mut ftr = row![].spacing(6).align_y(Alignment::Center);
        for pill in node.spec.footer_pills {
            if let Some(target) = pill.action {
                ftr = ftr.push(scaled_card_button(
                    pill.label,
                    badge_pt,
                    &pal,
                    ViewEvent::Core(RedditMessage::OpenLink { tab_id, target }),
                ));
            } else {
                ftr = ftr.push(scaled_card_pill(pill.label, badge_pt, &pal));
            }
        }
        card_col = card_col.push(ftr.wrap().boxed());
    }

    let can_indent_children = visual_depth < max_visual_depth
        && (avail_width - NESTED_INDENT_STEP) >= MIN_NESTED_CARD_WIDTH;
    let mut flattened_siblings: Vec<RedditNestedCardNode> = Vec::new();
    if !node.children.is_empty() {
        if can_indent_children {
            let mut nested_col: iced::widget::Column<
                Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>>,
            > = column![].spacing(6).width(Length::Fill);
            let child_avail = (avail_width - NESTED_INDENT_STEP).max(MIN_NESTED_CARD_WIDTH);
            for child in node.children {
                nested_col = nested_col.push(render_reddit_nested_node(
                    tab_id,
                    child,
                    sess,
                    media_cache,
                    visual_depth.saturating_add(1),
                    max_visual_depth,
                    child_avail,
                    ctx,
                    &pal,
                ));
            }
            card_col = card_col.push(nested_col.boxed());
        } else {
            flattened_siblings = node.children;
        }
    }

    let card_width = if is_nested {
        Length::Fill
    } else {
        match node.spec.width_mode {
            scry_core::CardWidthMode::Expand => Length::Fill,
            scry_core::CardWidthMode::Fixed => {
                if node.spec.max_width_px > 0.0 {
                    Length::Fixed(node.spec.max_width_px.max(260.0).min(avail_width))
                } else {
                    Length::Fill
                }
            }
            scry_core::CardWidthMode::Tight => Length::Fixed(tight_w),
        }
    };

    let rail_color = if node.spec.is_focused {
        pal.accent
    } else {
        match node.raw_depth % 4 {
            1 => pal.accent,
            2 => pal.accent_orange,
            3 => pal.accent_green,
            _ => pal.border_subtle,
        }
    };

    let card_inner = container(card_col)
        .id(reddit_card_id(tab_id, node.item_key))
        .padding(if is_nested { [8, 10] } else { [10, 12] })
        .width(card_width)
        .style(move |_| container::Style {
            background: Some(bg_color.into()),
            border: iced::Border {
                color: if is_nested && !node.spec.is_focused {
                    rail_color
                } else {
                    border_col
                },
                width: if node.spec.is_focused { 1.5 } else { 1.0 },
                radius: 6.0.into(),
            },
            ..Default::default()
        });

    let self_el: Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>> = if is_nested {
        container(card_inner)
            .padding(iced::Padding {
                top: 0.0,
                right: 0.0,
                bottom: 0.0,
                left: 10.0,
            })
            .width(Length::Fill)
            .boxed()
    } else {
        card_inner.boxed()
    };

    if flattened_siblings.is_empty() {
        self_el
    } else {
        let mut flat_col: iced::widget::Column<
            Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>>,
        > = column![self_el].spacing(6).width(Length::Fill);
        for child in flattened_siblings {
            flat_col = flat_col.push(render_reddit_nested_node(
                tab_id,
                child,
                sess,
                media_cache,
                visual_depth,
                max_visual_depth,
                avail_width,
                ctx,
                &pal,
            ));
        }
        flat_col.boxed()
    }
}

impl PluginView<RedditCore> for RedditIcedView {
    type ViewMessage = RedditIcedViewMsg;

    fn view<'a>(
        &'a self,
        core: &'a RedditCore,
        tab_id: TabId,
        route: &RedditRoute,
        snap: PluginSnapshot<'a, RedditRoute, RedditTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<RedditMessage, Self::ViewMessage>> {
        let p = ctx.palette;
        let sess = snap.tab(tab_id).unwrap_or(&core.default_session);
        let is_priv = snap.is_tab_private(tab_id);

        let mut tb = Toolbar::new(&p).title(format!("Reddit · {}", route.default_title()));
        if let Some(tree) = &sess.thread {
            tb = tb.push_pill(format!("{} comments", tree.submission.num_comments));
        } else if let Some(page) = &sess.listing {
            tb = tb.push_pill(format!("{} posts", page.submissions.len()));
        }
        if let Some(refreshed) = sess.formatted_refreshed_pill(ctx.timestamp_display_mode) {
            tb = tb.push_pill(refreshed);
        }

        match route {
            RedditRoute::Subreddit { sort, time, .. } => {
                for s in RedditListingSort::ALL {
                    tb = tb.push_left(toolbar_toggle_button(
                        s.label(),
                        *sort == s,
                        &p,
                        ViewEvent::Core(RedditMessage::SelectListingSort { tab_id, sort: s }),
                    ));
                }
                if *sort == RedditListingSort::Top {
                    let cur_t = time.unwrap_or_default();
                    for t in RedditTimeRange::ALL {
                        tb = tb.push_left(toolbar_toggle_button(
                            t.label(),
                            cur_t == t,
                            &p,
                            ViewEvent::Core(RedditMessage::SelectTimeRange { tab_id, time: t }),
                        ));
                    }
                }
            }
            RedditRoute::Thread { sort, .. } => {
                let cur_s = sort.unwrap_or(core.settings.default_comment_sort);
                for s in [RedditCommentSort::Best, RedditCommentSort::Top, RedditCommentSort::New] {
                    tb = tb.push_left(toolbar_toggle_button(
                        s.label(),
                        cur_s == s,
                        &p,
                        ViewEvent::Core(RedditMessage::SelectCommentSort { tab_id, sort: s }),
                    ));
                }
                let thread_mode = sess.effective_thread_view_mode(&core.settings);
                let is_flat = thread_mode == crate::model::RedditThreadViewMode::Flat;
                tb = tb.push_right(toolbar_toggle_button(
                    if is_flat { "≡ Flat" } else { "↳ Threaded" },
                    is_flat,
                    &p,
                    ViewEvent::Core(RedditMessage::ToggleThreadViewMode(tab_id)),
                ));
                if !is_priv {
                    let arch_lbl = if sess.is_archived {
                        "💾 Archived"
                    } else {
                        "💾 Archive"
                    };
                    tb = tb.push_right(toolbar_toggle_button(
                        arch_lbl,
                        sess.is_archived,
                        &p,
                        ViewEvent::Core(RedditMessage::ToggleArchiveThread(tab_id)),
                    ));
                }
            }
            RedditRoute::User {
                tab, sort, time, ..
            } => {
                for t in RedditUserTab::ALL {
                    tb = tb.push_left(toolbar_toggle_button(
                        t.label(),
                        *tab == t,
                        &p,
                        ViewEvent::Core(RedditMessage::SelectUserTab { tab_id, tab: t }),
                    ));
                }
                if *sort == RedditListingSort::Top {
                    let cur_t = time.unwrap_or_default();
                    for tr in RedditTimeRange::ALL {
                        tb = tb.push_left(toolbar_toggle_button(
                            tr.label(),
                            cur_t == tr,
                            &p,
                            ViewEvent::Core(RedditMessage::SelectTimeRange { tab_id, time: tr }),
                        ));
                    }
                }
            }
            RedditRoute::Search { sort, time, .. } => {
                for s in [
                    RedditSearchSort::Relevance,
                    RedditSearchSort::Top,
                    RedditSearchSort::New,
                ] {
                    tb = tb.push_left(toolbar_toggle_button(
                        s.label(),
                        *sort == s,
                        &p,
                        ViewEvent::Core(RedditMessage::SelectSearchSort { tab_id, sort: s }),
                    ));
                }
                let cur_t = time.unwrap_or_default();
                for tr in RedditTimeRange::ALL {
                    tb = tb.push_left(toolbar_toggle_button(
                        tr.label(),
                        cur_t == tr,
                        &p,
                        ViewEvent::Core(RedditMessage::SelectTimeRange { tab_id, time: tr }),
                    ));
                }
            }
        }

        let toolbar = tb
            .search_for_tab(tab_id, "Filter", &sess.filter_query, move |q| {
                ViewEvent::Core(RedditMessage::SetFilterQuery { tab_id, query: q })
            })
            .refresh(
                sess.loading,
                ViewEvent::Core(RedditMessage::RefreshTab(tab_id)),
            )
            .view();

        let mut list_col: iced::widget::Column<Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>>> =
            column![].spacing(10).padding(16).width(Length::Fill);

        if let Some(ref rec) = sess.auth_recovery {
            let mut banner_col: iced::widget::Column<
                Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>>,
            > = column![
                text(crate::client::auth_recovery_title(rec.kind).to_string())
                    .size(13)
                    .color(p.accent_orange)
                    .boxed(),
                text(rec.detail.clone().unwrap_or_default())
                    .size(12)
                    .color(p.text_secondary)
                    .boxed(),
                row![
                    toolbar_button(
                        "Import Cookies",
                        &p,
                        ViewEvent::Core(RedditMessage::AuthRecoveryAction {
                            tab_id,
                            action: scry_core::AuthRecoveryAction::ImportFromBrowser,
                        }),
                    ),
                    toolbar_button(
                        "Open in Browser",
                        &p,
                        ViewEvent::Core(RedditMessage::AuthRecoveryAction {
                            tab_id,
                            action: scry_core::AuthRecoveryAction::OpenBrowser,
                        }),
                    ),
                    toolbar_button(
                        "Retry",
                        &p,
                        ViewEvent::Core(RedditMessage::AuthRecoveryAction {
                            tab_id,
                            action: scry_core::AuthRecoveryAction::Retry,
                        }),
                    ),
                ]
                .spacing(6)
                .boxed(),
            ]
            .spacing(6);
            if let Some(ref fb) = rec.status_feedback {
                banner_col = banner_col.push(text(fb.clone()).size(11).color(p.text_muted).boxed());
            }
            let banner = container(banner_col)
                .padding([10, 12])
                .width(Length::Fill)
                .style(move |_| container::Style {
                    background: Some(p.bg_card.into()),
                    border: iced::Border {
                        color: p.accent_orange,
                        width: 1.0,
                        radius: 6.0.into(),
                    },
                    ..Default::default()
                });
            list_col = list_col.push(banner.boxed());
        }

        if let Some(ref err) = sess.error_message {
            list_col = list_col.push(text(err.clone()).size(12).color(p.danger).boxed());
        }

        let media_cache = snap.media;
        let stream_avail_w = (ctx.window_size.width - ctx.sidebar_width - 48.0).max(320.0);
        let vp_h = (ctx.window_size.height - 80.0).max(240.0);
        let font_scale = scry_core::post_font_scale(ctx.post_font_size);
        let state_hash =
            Self::compute_state_hash(core, route, sess, ctx.timestamp_display_mode);
        let geometry_key = compute_stream_geometry_key(
            stream_avail_w,
            vp_h,
            font_scale,
            core.settings.card_width_mode,
            core.settings.max_card_width_px as f32,
            state_hash,
            false,
        );
        let measured_cache = self.layout_cache_for_tab(tab_id);
        if snap.is_tab_private(tab_id)
            && let Ok(mut priv_guard) = self.private_tabs.write()
        {
            priv_guard.insert(tab_id);
        }

        if let Some((op_card, comment_roots)) =
            sess.project_thread_tree(&core.settings, ctx.timestamp_display_mode)
        {
            let max_visual_depth = core.settings.max_comment_indent_depth.clamp(1, 5);
            let total_items = 1 + comment_roots.len();
            let focused_vis_idx = if sess.stream.focused_idx == 0 || comment_roots.is_empty() {
                Some(0)
            } else {
                let target_key = sess.stream.focused_idx as u64;
                let root_idx = comment_roots
                    .partition_point(|n| n.item_key <= target_key)
                    .saturating_sub(1);
                Some(1 + root_idx)
            };
            let mut item_keys = Vec::with_capacity(total_items);
            item_keys.push(0u64);
            for root in &comment_roots {
                item_keys.push(root.item_key);
            }
            let thread_slots = RefCell::new((
                Some(op_card),
                comment_roots.into_iter().map(Some).collect::<Vec<_>>(),
            ));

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
                |idx| item_keys.get(idx).copied().unwrap_or(idx as u64),
                |idx, _exact| {
                    if let Ok(slots) = thread_slots.try_borrow() {
                        if idx == 0 {
                            if let Some(ref op) = slots.0 {
                                return (
                                    resolve_card_outer_width(op, stream_avail_w, font_scale),
                                    op.estimate_height_px(stream_avail_w, font_scale),
                                );
                            }
                        } else if let Some(Some(root)) = slots.1.get(idx - 1) {
                            return (
                                resolve_nested_root_outer_width(
                                    root,
                                    stream_avail_w,
                                    max_visual_depth,
                                    font_scale,
                                ),
                                root.estimate_subtree_height_px(
                                    stream_avail_w,
                                    max_visual_depth,
                                    font_scale,
                                ),
                            );
                        }
                    }
                    (stream_avail_w, 80.0)
                },
                |idx, _| {
                    if let Ok(mut slots) = thread_slots.try_borrow_mut() {
                        if idx == 0 {
                            if let Some(op) = slots.0.take() {
                                return render_reddit_card(
                                    tab_id,
                                    0,
                                    op,
                                    sess,
                                    media_cache,
                                    stream_avail_w,
                                    &ctx,
                                    &p,
                                );
                            }
                        } else if let Some(slot) = slots.1.get_mut(idx - 1)
                            && let Some(root_node) = slot.take()
                        {
                            return render_reddit_nested_node(
                                tab_id,
                                root_node,
                                sess,
                                media_cache,
                                0,
                                max_visual_depth,
                                stream_avail_w,
                                &ctx,
                                &p,
                            );
                        }
                    }
                    Space::new().width(Length::Fill).height(Length::Fixed(1.0)).boxed()
                },
            );
            list_col = list_col.push(vcol.into_element());
        } else {
            let cards = sess.project_cards(&core.settings, ctx.timestamp_display_mode);
            if cards.is_empty() && !sess.loading {
                list_col = list_col.push(
                    text("No Reddit items loaded yet. Click Refresh to fetch.")
                        .size(13)
                        .color(p.text_muted)
                        .boxed(),
                );
            } else if !cards.is_empty() {
                let total_items = cards.len();
                let focused_vis_idx = Some(sess.stream.focused_idx.min(total_items - 1));
                let card_slots: RefCell<Vec<Option<RedditCardSpec>>> = RefCell::new(
                    cards
                        .into_iter()
                        .map(|(_, spec)| Some(spec))
                        .collect(),
                );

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
                    |idx| idx as u64,
                    |idx, _exact| {
                        if let Ok(slots) = card_slots.try_borrow()
                            && let Some(Some(spec)) = slots.get(idx)
                        {
                            return (
                                resolve_card_outer_width(spec, stream_avail_w, font_scale),
                                spec.estimate_height_px(stream_avail_w, font_scale),
                            );
                        }
                        (stream_avail_w, 80.0)
                    },
                    |idx, _| {
                        if let Ok(mut slots) = card_slots.try_borrow_mut()
                            && let Some(slot) = slots.get_mut(idx)
                            && let Some(spec) = slot.take()
                        {
                            return render_reddit_card(
                                tab_id,
                                idx as u64,
                                spec,
                                sess,
                                media_cache,
                                stream_avail_w,
                                &ctx,
                                &p,
                            );
                        }
                        Space::new().width(Length::Fill).height(Length::Fixed(1.0)).boxed()
                    },
                );
                list_col = list_col.push(vcol.into_element());
            }
        }

        if let Some(ref page) = sess.listing
            && page.after.is_some()
        {
            let lbl = if sess.loading_more {
                "Loading more…"
            } else {
                "Load more"
            };
            list_col = list_col.push(
                button(text(lbl).size(12).color(p.text_primary))
                    .padding([8, 16])
                    .on_press(ViewEvent::Core(RedditMessage::LoadMoreListing(tab_id)))
                    .boxed(),
            );
        }

        let scroll_filter = StreamScrollFilter::from_stream(&sess.stream);
        let body = scry_iced::scroll_ops::autoscroll_scrollable(
            scrollable(list_col)
                .id(reddit_scroller_id(tab_id))
                .smooth_scroll(self.smooth_wheel_scrolling)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |vp| {
                    should_emit_stream_scroll(scroll_filter, vp).then_some(ViewEvent::Core(
                        RedditMessage::SyncViewport {
                            tab_id,
                            scroll_y: vp.viewport.absolute_offset().y,
                            viewport_height: vp.viewport.bounds.height,
                        },
                    ))
                }),
        );

        PageLayout::view(toolbar, body, &p)
    }

    fn on_shell_settings_changed(&mut self, settings: &scry_core::ShellSettings) {
        self.smooth_keyboard_scrolling = settings.smooth_keyboard_scrolling;
        self.smooth_wheel_scrolling = settings.smooth_wheel_scrolling;
    }

    fn on_tab_closed(&mut self, tab_id: TabId) {
        if let Ok(mut guard) = self.layout_caches.write() {
            guard.remove(&tab_id);
        }
        if let Ok(mut priv_guard) = self.private_tabs.write() {
            priv_guard.remove(&tab_id);
        }
    }

    fn on_tab_reset(&mut self, tab_id: TabId) {
        if let Ok(mut guard) = self.layout_caches.write() {
            guard.remove(&tab_id);
        }
    }

    fn on_prune_closed(&mut self, retained_live_or_closed_ids: &HashSet<TabId>) {
        if let Ok(mut guard) = self.layout_caches.write() {
            guard.retain(|tid, _| retained_live_or_closed_ids.contains(tid));
        }
        if let Ok(mut priv_guard) = self.private_tabs.write() {
            priv_guard.retain(|tid| retained_live_or_closed_ids.contains(tid));
        }
    }

    fn on_all_private_closed(&mut self) {
        let to_remove: Vec<TabId> = self
            .private_tabs
            .write()
            .ok()
            .map(|mut g| g.drain().collect())
            .unwrap_or_default();
        if !to_remove.is_empty()
            && let Ok(mut guard) = self.layout_caches.write()
        {
            for tid in to_remove {
                guard.remove(&tid);
            }
        }
    }

    fn on_core_outcome(
        &mut self,
        _core: &RedditCore,
        _ctx: CoreUpdateContext,
        _state: PluginStateRef<'_, RedditRoute, RedditTabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<RedditMessage, Self::ViewMessage>> {
        if scroll_intents.is_empty() {
            return Task::none();
        }
        scry_iced::scroll_ops::execute_scroll_intents_with_animation(
            scroll_intents,
            self.smooth_keyboard_scrolling,
            |tid, _| reddit_scroller_id(tid),
            |tid, item_key, _, _| reddit_card_id(tid, item_key),
        )
    }
}
