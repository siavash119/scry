//! `iced` `0.15-dev` [`PluginView<RedditCore>`] implementation (`RedditIcedView`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use iced::widget::{Id, Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length, Task, Widget};
use scry_core::{
    CardMediaTileKind, CardPadding, CardWidthMode, NESTED_CARD_RAIL_INDENT_PX,
    NestedCardWidthTree, TabId, TimestampDisplayMode, child_nested_avail_width,
    compute_nested_card_outer_width, nested_card_rail_overhead,
};
use scry_iced::{
    AppPalette, AuthRecoveryBanner, CardMediaGrid, CardMediaGridTile, CoreUpdateContext,
    CustomColorsExt, IntoRegisteredPlugin, KeyedVirtualColumn, MeasuredLayoutCache, MediaCache,
    OffscreenScreenshotRenderer, PageLayout, PluginSnapshot, PluginStateRef, PluginView,
    PluginViewContext, RegisteredPluginBundle, RenderedScreenshot, RwLockTabViewCache,
    SharedPrivateBytes, StreamScrollFilter, Toolbar, UniversalCard, ViewEvent,
    VirtualSliceMountSpec, card_padding_to_iced, compute_stream_geometry_key,
    mount_virtual_stream_slice, render_element_to_rendered_screenshot, render_rich_text_spans,
    should_emit_stream_scroll, toolbar_button, toolbar_button_style, toolbar_toggle_button,
    universal_card_nested_rail_with_indent, wrap_screenshot_card_column,
};
use scry_runtime::ScrollIntent;

use crate::core::card_spec::{
    RedditCardSpec, RedditCardTone, RedditHeaderItem, RedditMediaGrid, RedditNestedCardNode,
    min_readable_nested_comment_width_px,
};
use crate::core::{RedditCore, RedditMessage, RedditScreenshotJob, RedditTabSession};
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
    scroll_prefs: scry_core::ScrollPrefs,
    layout_caches: RwLockTabViewCache<Arc<RwLock<MeasuredLayoutCache>>>,
}

impl RedditIcedView {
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
        sess.flat_expanded_replies_hash().hash(&mut h);
        sess.revealed_sensitive.len().hash(&mut h);
        sess.revealed_stubs.len().hash(&mut h);
        sess.stream.layout_geometry_hash().hash(&mut h);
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

const ROOT_CARD_PADDING: CardPadding = CardPadding {
    top: 10.0,
    right: 12.0,
    bottom: 10.0,
    left: 12.0,
};

const NESTED_CARD_PADDING: CardPadding = CardPadding {
    top: 8.0,
    right: 10.0,
    bottom: 8.0,
    left: 10.0,
};

fn reddit_card_outer_width(spec: &RedditCardSpec, stream_avail_w: f32, font_scale: f32) -> f32 {
    let indent_px = (f32::from(spec.nesting_depth) * NESTED_CARD_RAIL_INDENT_PX).min(120.0);
    let avail_w = child_nested_avail_width(stream_avail_w, indent_px);
    let own_tight_w = if spec.width_mode == CardWidthMode::Tight {
        spec.tight_width_px(avail_w, font_scale)
    } else {
        0.0
    };
    compute_nested_card_outer_width(
        spec.width_mode,
        spec.max_width_px,
        avail_w,
        own_tight_w,
        0.0,
        0.0,
    )
}

fn resolve_reddit_nested_widths(
    root: &RedditNestedCardNode,
    stream_avail_w: f32,
    max_visual_depth: u16,
    font_scale: f32,
) -> NestedCardWidthTree {
    let root_rail_overhead =
        nested_card_rail_overhead(ROOT_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    let nested_rail_overhead =
        nested_card_rail_overhead(NESTED_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    crate::core::card_spec::resolve_reddit_nested_tree_widths(
        root,
        stream_avail_w,
        max_visual_depth,
        root_rail_overhead,
        nested_rail_overhead,
        font_scale,
    )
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
    fg: iced::Color,
    p: &AppPalette,
) -> Element<'a, Message> {
    let pal = *p;
    container(
        text(label.into())
            .size(font_size)
            .wrapping(iced::widget::text::Wrapping::None)
            .color(fg),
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
    scaled_card_icon_button(
        text(label.into())
            .size(font_size)
            .wrapping(iced::widget::text::Wrapping::None)
            .boxed(),
        p,
        on_press,
    )
}

fn scaled_card_icon_button<'a, Message: 'a + Clone>(
    content: Element<'a, Message>,
    p: &AppPalette,
    on_press: Message,
) -> Element<'a, Message> {
    let pal = *p;
    button(content)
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
    for_screenshot: bool,
    ctx: &PluginViewContext<'a>,
    p: &AppPalette,
) -> Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>> {
    let mut card_grid = CardMediaGrid::for_item(item_key)
        .tab_id(Some(tab_id))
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
            .sensitive_blurred(blurred);
        if !for_screenshot {
            if tile.is_external_link {
                t = t
                    .on_press(ViewEvent::Core(RedditMessage::OpenLink {
                        tab_id,
                        target: crate::RedditLinkTarget::ExternalUrl(full_url),
                    }))
                    .on_reveal_sensitive(ViewEvent::Core(RedditMessage::RevealSensitive {
                        tab_id,
                        submission_id: sub_id.clone(),
                    }));
            } else {
                t = t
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
            }
        }
        if let Some(badge) = tile.badge {
            t = t.badge_label(badge);
        }
        card_grid = card_grid.push_tile(t);
    }
    card_grid.build(media_cache, p).element
}

#[allow(clippy::too_many_arguments)]
fn build_reddit_universal_card<'a>(
    tab_id: TabId,
    item_key: u64,
    stripe_idx: usize,
    spec: RedditCardSpec,
    sess: &RedditTabSession,
    media_cache: &MediaCache,
    outer_w: f32,
    padding: CardPadding,
    bg_color: Option<iced::Color>,
    semantic_border: Option<(iced::Color, f32)>,
    for_screenshot: bool,
    ctx: &PluginViewContext<'a>,
    p: &AppPalette,
) -> UniversalCard<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>> {
    let pal = *p;
    let font_scale = scry_core::post_font_scale(ctx.post_font_size);
    let badge_pt = scaled_pt(11.0, font_scale);
    let header_pt = scaled_pt(12.0, font_scale);
    let body_pt = scaled_pt(13.0, font_scale);
    let quote_meta_pt = scaled_pt(11.0, font_scale);
    let quote_body_pt = scaled_pt(12.0, font_scale);

    let card_width = match spec.width_mode {
        CardWidthMode::Expand => Length::Fill,
        CardWidthMode::Fixed | CardWidthMode::Tight => Length::Fixed(outer_w),
    };

    let mut card = UniversalCard::new(stripe_idx, &pal)
        .id(reddit_card_id(tab_id, item_key))
        .width(card_width)
        .padding(card_padding_to_iced(padding))
        .font_scale(font_scale)
        .focused(spec.is_focused)
        .for_screenshot(for_screenshot)
        .background_override(bg_color)
        .semantic_border(semantic_border);

    for item in spec.header_items {
        match item {
            RedditHeaderItem::Badge { label, tone } => {
                card = card.push_header_item(scaled_card_pill(
                    label,
                    badge_pt,
                    tone_color(tone, &pal),
                    &pal,
                ));
            }
            RedditHeaderItem::Text {
                text: txt,
                tone,
                bold,
            } => {
                let mut t = text(txt).size(header_pt).color(tone_color(tone, &pal));
                if bold {
                    t = t.font(iced::Font {
                        weight: iced::font::Weight::Bold,
                        ..iced::Font::DEFAULT
                    });
                }
                card = card.push_header_item(t.boxed());
            }
        }
    }

    if !spec.body_spans.is_empty() {
        let mut link_idx = 0usize;
        let hinted_spans = scry_core::inject_hint_badges_in_spans(
            spec.body_spans.clone(),
            (!for_screenshot).then_some(ctx.hint_mode).flatten(),
            |_| {
                let id = format!("reddit:span:{item_key}:{link_idx}");
                link_idx += 1;
                Some(id)
            },
        );
        let rich = render_rich_text_spans(
            &hinted_spans,
            body_pt,
            pal.text_primary,
            &pal,
            true,
            for_screenshot,
            move |target| ViewEvent::Core(RedditMessage::OpenLink { tab_id, target }),
        );
        card = card.body(rich);
    }

    let save_media_action = if !for_screenshot {
        spec.media_grid.as_ref().and_then(|grid| {
            let active_idx = sess.stream.active_root_attachment(item_key, grid.tiles.len());
            let tile = grid.tiles.get(active_idx).or_else(|| grid.tiles.first())?;
            let url = tile
                .full_key
                .clone()
                .unwrap_or_else(|| tile.thumb_key.clone());
            let suggested_name = crate::core::suggested_media_filename(
                &grid.subreddit,
                &grid.submission_id,
                active_idx,
                &url,
            );
            Some((url, suggested_name))
        })
    } else {
        None
    };

    if let Some(grid) = spec.media_grid {
        let media_w = (outer_w - padding.left - padding.right - 4.0).max(200.0);
        card = card.media_after_body(render_iced_reddit_media_grid(
            tab_id,
            item_key,
            grid,
            sess,
            media_cache,
            media_w,
            for_screenshot,
            ctx,
            &pal,
        ));
    }

    let quote_el = spec.embedded_quote.map(|quote| {
        let mut q_col = column![
            row![
                text(quote.author_label)
                    .size(quote_meta_pt)
                    .color(pal.accent),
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
                for_screenshot,
                move |target| ViewEvent::Core(RedditMessage::OpenLink { tab_id, target }),
            ),
        ]
        .spacing(4);
        if let Some(meta) = quote.meta_label {
            q_col = q_col.push(text(meta).size(quote_meta_pt).color(pal.text_muted).boxed());
        }
        container(q_col)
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
            })
            .boxed()
    });

    let footer_pills_el = if !spec.footer_pills.is_empty() || save_media_action.is_some() {
        let mut ftr = row![].spacing(6).align_y(Alignment::Center);
        for pill in spec.footer_pills {
            if let Some(target) = pill.action
                && !for_screenshot
            {
                ftr = ftr.push(scaled_card_button(
                    pill.label,
                    badge_pt,
                    &pal,
                    ViewEvent::Core(RedditMessage::OpenLink { tab_id, target }),
                ));
            } else {
                ftr = ftr.push(scaled_card_pill(
                    pill.label,
                    badge_pt,
                    pal.text_secondary,
                    &pal,
                ));
            }
        }
        if let Some((url, suggested_name)) = save_media_action {
            ftr = ftr.push(scry_iced::icons::ghost_icon_button(
                scry_core::IconId::Download,
                badge_pt,
                &pal,
                None,
                "Save Media As…",
                ViewEvent::Core(RedditMessage::SaveMedia {
                    tab_id,
                    url,
                    suggested_name,
                    save_as: true,
                }),
            ));
        }
        Some(ftr.wrap().boxed())
    } else {
        None
    };

    match (quote_el, footer_pills_el) {
        (Some(q), Some(f)) => {
            card = card.footer(column![q, f].spacing(6).width(Length::Fill).boxed());
        }
        (Some(q), None) => {
            card = card.footer(q);
        }
        (None, Some(f)) => {
            card = card.footer(f);
        }
        (None, None) => {}
    }

    card
}

#[allow(clippy::too_many_arguments)]
fn render_reddit_card<'a>(
    tab_id: TabId,
    item_key: u64,
    spec: RedditCardSpec,
    sess: &RedditTabSession,
    media_cache: &MediaCache,
    stream_avail_w: f32,
    for_screenshot: bool,
    ctx: &PluginViewContext<'a>,
    p: &AppPalette,
) -> Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>> {
    let pal = *p;
    let font_scale = scry_core::post_font_scale(ctx.post_font_size);
    let indent_px = f32::from(spec.nesting_depth) * NESTED_CARD_RAIL_INDENT_PX;
    let outer_w = reddit_card_outer_width(&spec, stream_avail_w, font_scale);
    let is_focused = spec.is_focused;
    let width_mode = spec.width_mode;
    let semantic_border = if spec.is_selected && !for_screenshot {
        Some((pal.accent_green, 1.0))
    } else {
        None
    };

    let card_el = build_reddit_universal_card(
        tab_id,
        item_key,
        item_key as usize,
        spec,
        sess,
        media_cache,
        outer_w,
        ROOT_CARD_PADDING,
        None,
        semantic_border,
        for_screenshot,
        ctx,
        &pal,
    )
    .into_element();

    if indent_px > 0.0 {
        let row_width = match width_mode {
            CardWidthMode::Expand => Length::Fill,
            CardWidthMode::Fixed | CardWidthMode::Tight => {
                Length::Fixed((outer_w + indent_px).min(stream_avail_w))
            }
        };
        universal_card_nested_rail_with_indent(
            card_el,
            indent_px,
            row_width,
            is_focused,
            for_screenshot,
            &pal,
        )
    } else {
        card_el
    }
}

#[allow(clippy::too_many_arguments)]
fn render_reddit_nested_node<'a>(
    tab_id: TabId,
    row_idx: usize,
    node: RedditNestedCardNode,
    width_tree: Option<&NestedCardWidthTree>,
    sess: &RedditTabSession,
    media_cache: &MediaCache,
    visual_depth: u16,
    max_visual_depth: u16,
    avail_width: f32,
    for_screenshot: bool,
    ctx: &PluginViewContext<'a>,
    p: &AppPalette,
) -> Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>> {
    let pal = *p;
    let font_scale = scry_core::post_font_scale(ctx.post_font_size);
    let computed_tree = if width_tree.is_none() {
        Some(resolve_reddit_nested_widths(
            &node,
            avail_width,
            max_visual_depth.saturating_sub(visual_depth),
            font_scale,
        ))
    } else {
        None
    };
    let active_tree = width_tree.or(computed_tree.as_ref());
    let outer_w = active_tree.map_or_else(
        || reddit_card_outer_width(&node.spec, avail_width, font_scale),
        |t| t.outer_width,
    );

    let is_nested = visual_depth > 0;
    let padding = if is_nested {
        NESTED_CARD_PADDING
    } else {
        ROOT_CARD_PADDING
    };
    let bg_override = if !is_nested {
        None
    } else if visual_depth.is_multiple_of(2) {
        Some(pal.bg_input_alt)
    } else {
        Some(pal.bg_input)
    };
    let depth_border_col = match node.raw_depth % 4 {
        1 => pal.accent,
        2 => pal.accent_orange,
        3 => pal.accent_green,
        _ => pal.border_subtle,
    };
    let semantic_border = if node.spec.is_selected && !for_screenshot {
        Some((pal.accent_green, 1.0))
    } else if is_nested {
        Some((depth_border_col, 1.0))
    } else {
        None
    };

    let rail_overhead = nested_card_rail_overhead(padding, NESTED_CARD_RAIL_INDENT_PX);
    let min_readable_w = min_readable_nested_comment_width_px(font_scale);
    let can_indent_children =
        visual_depth < max_visual_depth && (avail_width - rail_overhead) >= min_readable_w;

    let mut card = build_reddit_universal_card(
        tab_id,
        node.item_key,
        row_idx,
        node.spec,
        sess,
        media_cache,
        outer_w,
        padding,
        bg_override,
        semantic_border,
        for_screenshot,
        ctx,
        &pal,
    );

    let mut flattened_siblings: Vec<RedditNestedCardNode> = Vec::new();
    if !node.children.is_empty() {
        if can_indent_children {
            let child_avail = child_nested_avail_width(avail_width, rail_overhead);
            for (child_idx, child) in node.children.into_iter().enumerate() {
                let child_is_focused = child.spec.is_focused;
                let child_wt = active_tree.and_then(|t| t.children.get(child_idx));
                let child_el = render_reddit_nested_node(
                    tab_id,
                    child.item_key as usize,
                    child,
                    child_wt,
                    sess,
                    media_cache,
                    visual_depth.saturating_add(1),
                    max_visual_depth,
                    child_avail,
                    for_screenshot,
                    ctx,
                    &pal,
                );
                card = card.push_nested_child(child_el, Length::Fill, child_is_focused);
            }
        } else {
            flattened_siblings = node.children;
        }
    }

    let self_el = card.into_element();

    if flattened_siblings.is_empty() {
        self_el
    } else {
        let mut flat_col: iced::widget::Column<
            Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>>,
        > = column![self_el].spacing(6).width(Length::Fill);
        for child in flattened_siblings {
            flat_col = flat_col.push(render_reddit_nested_node(
                tab_id,
                child.item_key as usize,
                child,
                None,
                sess,
                media_cache,
                visual_depth,
                max_visual_depth,
                avail_width,
                for_screenshot,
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
        tb = tb.refresh(
            sess.loading,
            ViewEvent::Core(RedditMessage::RefreshTab(tab_id)),
        );
        let selected_count = sess.stream.selected_count();
        if selected_count > 0 || sess.stream.is_selected_only() {
            tb = tb.push_right(toolbar_toggle_button(
                format!("Selected ({selected_count})"),
                sess.stream.is_selected_only(),
                &p,
                ViewEvent::Core(RedditMessage::ToggleSelectedOnly(tab_id)),
            ));
            tb = tb.push_right(toolbar_button(
                "Clear",
                &p,
                ViewEvent::Core(RedditMessage::ClearSelection(tab_id)),
            ));
            tb = tb.push_right(toolbar_button(
                "Screenshot",
                &p,
                ViewEvent::Core(RedditMessage::ScreenshotSelected(tab_id)),
            ));
        }
        if let Some(ref shot_status) = sess.screenshot_status {
            tb = tb.push_pill(shot_status.clone());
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
                tb = tb.push_right(scry_iced::toolbar_toggle_button_fixed(
                    if is_flat { "≡ Flat" } else { "↳ Threaded" },
                    is_flat,
                    92.0,
                    &p,
                    ViewEvent::Core(RedditMessage::ToggleThreadViewMode(tab_id)),
                ));
                if let Some(archive_ctrl) = scry_iced::view_archive_toolbar_controls(
                    sess.archive_state,
                    is_priv,
                    sess.has_missing_archive_media(),
                    p,
                    ViewEvent::Core(RedditMessage::ToggleArchiveThread(tab_id)),
                    ViewEvent::Core(RedditMessage::ArchiveThreadFullMedia(tab_id)),
                ) {
                    tb = tb.push_right(archive_ctrl);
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

        if route.supports_catalog_view() {
            let is_cat = sess.effective_listing_view_mode(&core.settings)
                == scry_core::ListingViewMode::Catalog;
            tb = tb
                .push_right(scry_iced::icons::toolbar_icon_toggle_button(
                    scry_core::IconId::WindowRestore,
                    11.5,
                    "Catalog",
                    12.0,
                    is_cat,
                    &p,
                    ViewEvent::Core(RedditMessage::ToggleListingViewMode(tab_id)),
                ))
                .push_right(scry_iced::icons::toolbar_icon_toggle_button(
                    scry_core::IconId::Image,
                    11.5,
                    "Media Only",
                    12.0,
                    sess.media_only,
                    &p,
                    ViewEvent::Core(RedditMessage::ToggleMediaOnly(tab_id)),
                ));
        }

        let toolbar = tb
            .search_for_tab(tab_id, "Filter", &sess.filter_query, move |q| {
                ViewEvent::Core(RedditMessage::SetFilterQuery { tab_id, query: q })
            })
            .view();

        let mut list_col: iced::widget::Column<Element<'a, ViewEvent<RedditMessage, RedditIcedViewMsg>>> =
            column![].spacing(10).padding(16).width(Length::Fill);

        let font_scale = scry_core::post_font_scale(ctx.post_font_size);

        if let Some(ref rec) = sess.auth_recovery {
            let active_src = core.cookies.cookie_import_source();
            let src_opts = core.cookies.available_import_sources();
            let banner = AuthRecoveryBanner::new(rec, &p)
                .scope(format!("reddit_tab_{tab_id}"))
                .font_scale(font_scale)
                .import_source(&active_src, &src_opts)
                .on_action(move |action| {
                    ViewEvent::Core(RedditMessage::AuthRecoveryAction { tab_id, action })
                })
                .into_element();
            list_col = list_col.push(banner);
        }

        if let Some(ref err) = sess.error_message {
            list_col = list_col.push(
                text(err.clone())
                    .size(scaled_pt(12.0, font_scale))
                    .color(p.danger)
                    .boxed(),
            );
        }

        let media_cache = snap.media;
        let stream_avail_w = (ctx.window_size.width - ctx.sidebar_width - 48.0).max(320.0);
        let vp_h = (ctx.window_size.height - 80.0).max(240.0);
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
        let measured_cache = self.layout_cache_for_tab(tab_id, snap.is_tab_private(tab_id));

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
                                    reddit_card_outer_width(op, stream_avail_w, font_scale),
                                    op.estimate_height_px(stream_avail_w, font_scale),
                                );
                            }
                        } else if let Some(Some(root)) = slots.1.get(idx - 1) {
                            return (
                                resolve_reddit_nested_widths(
                                    root,
                                    stream_avail_w,
                                    max_visual_depth,
                                    font_scale,
                                )
                                .outer_width,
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
                                    false,
                                    &ctx,
                                    &p,
                                );
                            }
                        } else if let Some(slot) = slots.1.get_mut(idx - 1)
                            && let Some(root_node) = slot.take()
                        {
                            return render_reddit_nested_node(
                                tab_id,
                                idx,
                                root_node,
                                None,
                                sess,
                                media_cache,
                                0,
                                max_visual_depth,
                                stream_avail_w,
                                false,
                                &ctx,
                                &p,
                            );
                        }
                    }
                    Space::new().width(Length::Fill).height(Length::Fixed(1.0)).boxed()
                },
            );
            list_col = list_col.push(vcol.into_element());
        } else if sess.effective_listing_view_mode(&core.settings)
            == scry_core::ListingViewMode::Catalog
        {
            let match_set: std::collections::HashSet<usize> =
                sess.search_matches.iter().copied().collect();
            let projected = sess.project_catalog_tiles(
                &core.settings,
                ctx.timestamp_display_mode,
                &match_set,
            );
            let has_load_more = sess
                .listing
                .as_ref()
                .is_some_and(|page| page.after.is_some());
            if projected.is_empty() && !has_load_more && !sess.loading {
                list_col = list_col.push(
                    text("No Reddit items loaded yet. Click Refresh to fetch.")
                        .size(scaled_pt(13.0, font_scale))
                        .color(p.text_muted)
                        .boxed(),
                );
            } else if !projected.is_empty() || has_load_more {
                let (routes, mut tiles): (Vec<RedditRoute>, Vec<scry_core::CatalogTileSpec>) =
                    projected.into_iter().unzip();
                for tile in &mut tiles {
                    if tile.thumbnail_dims.is_none()
                        && let Some(ref k) = tile.thumbnail
                    {
                        tile.thumbnail_dims = media_cache.resolve_full_dimensions(k.clone());
                    }
                }
                let metrics = scry_core::compute_catalog_card_metrics(font_scale);
                let layout_mode = core.settings.gallery_layout_mode;
                let vp_w = if sess.stream.viewport_width > 1.0 {
                    sess.stream.viewport_width.max(320.0)
                } else {
                    (stream_avail_w + 32.0).max(320.0)
                };
                let avail_inner_w = (vp_w - 2.0 * scry_core::GRID_VIEWPORT_PADDING)
                    .max(metrics.outer_width);
                let load_more_tile = sess
                    .listing
                    .as_ref()
                    .is_some_and(|page| page.after.is_some())
                    .then(|| scry_iced::catalog::CatalogLoadMoreTile {
                        label: if sess.loading_more {
                            "Loading more…".to_string()
                        } else {
                            "Load more".to_string()
                        },
                        loading: sess.loading_more,
                        is_focused: sess.stream.focused_idx == tiles.len(),
                        on_press: (!sess.loading_more).then_some(ViewEvent::Core(
                            RedditMessage::LoadMoreListing(tab_id),
                        )),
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
                let routes_rc = Arc::new(routes);
                let routes_mid = Arc::clone(&routes_rc);
                let cmd_held = ctx.modifiers.command();
                let header_el = (sess.auth_recovery.is_some() || sess.error_message.is_some())
                    .then(|| list_col.boxed());
                let grid_el = scry_iced::catalog::view_catalog_grid(
                    scry_iced::catalog::CatalogGridViewSpec {
                        layout: &grid_layout,
                        metrics,
                        layout_mode,
                        stream: &sess.stream,
                        cache: &measured_cache,
                        geometry_key: geometry_key ^ 0xCA7A_1060 ^ ((layout_mode as u64) << 4),
                        scroller_id: reddit_scroller_id(tab_id),
                        viewport_height: vp_h,
                        focused_item_idx: (sess.stream.focused_idx < total_grid_items)
                            .then_some(sess.stream.focused_idx),
                        smooth_wheel_scrolling: self.scroll_prefs.smooth_wheel,
                        header: header_el,
                        footer: None,
                        load_more: load_more_tile,
                        hint_mode: ctx.hint_mode,
                    },
                    &tiles,
                    media_cache,
                    &p,
                    move |_, item_key| reddit_card_id(tab_id, item_key),
                    move |idx, _| {
                        let r = routes_rc.get(idx).cloned().unwrap_or_else(|| {
                            RedditRoute::Subreddit {
                                subreddit: "popular".to_string(),
                                sort: RedditListingSort::Hot,
                                time: None,
                            }
                        });
                        ViewEvent::Core(RedditMessage::OpenSubmissionThread {
                            tab_id,
                            route: r,
                            background: cmd_held,
                        })
                    },
                    move |idx, _| {
                        let r = routes_mid.get(idx)?.clone();
                        Some(ViewEvent::Core(RedditMessage::OpenSubmissionThread {
                            tab_id,
                            route: r,
                            background: true,
                        }))
                    },
                    move |vp| {
                        ViewEvent::Core(RedditMessage::SyncViewport {
                            tab_id,
                            scroll_y: vp.absolute_offset().y,
                            viewport_width: vp.bounds.width,
                            viewport_height: vp.bounds.height,
                            content_height: vp.content.height,
                        })
                    },
                );
                return PageLayout::view(toolbar, grid_el, &p);
            }
        } else {
            let cards = sess.project_cards(&core.settings, ctx.timestamp_display_mode);
            if cards.is_empty() && !sess.loading {
                list_col = list_col.push(
                    text("No Reddit items loaded yet. Click Refresh to fetch.")
                        .size(scaled_pt(13.0, font_scale))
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
                                reddit_card_outer_width(spec, stream_avail_w, font_scale),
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
                                false,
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
                button(text(lbl).size(scaled_pt(12.0, font_scale)))
                    .padding([8, 16])
                    .style(move |_theme, status| toolbar_button_style(&p, status))
                    .on_press(ViewEvent::Core(RedditMessage::LoadMoreListing(tab_id)))
                    .boxed(),
            );
        }

        let scroll_filter = StreamScrollFilter::from_stream(&sess.stream);
        let body = scry_iced::scroll_ops::autoscroll_scrollable(
            scrollable(list_col)
                .id(reddit_scroller_id(tab_id))
                .smooth_scroll(self.scroll_prefs.smooth_wheel)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |vp| {
                    should_emit_stream_scroll(scroll_filter, vp).then_some(ViewEvent::Core(
                        RedditMessage::SyncViewport {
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
        _core: &RedditCore,
        _ctx: CoreUpdateContext,
        _state: PluginStateRef<'_, RedditRoute, RedditTabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<RedditMessage, Self::ViewMessage>> {
        if scroll_intents.is_empty() {
            return Task::none();
        }
        scry_iced::scroll_ops::execute_scroll_intents_with_scroll_prefs(
            scroll_intents,
            self.scroll_prefs,
            |tid, _| reddit_scroller_id(tid),
            |tid, item_key, _, _| reddit_card_id(tid, item_key),
        )
    }

    fn render_screenshot(&self) -> Option<OffscreenScreenshotRenderer> {
        Some(Arc::new(|payload, private_bytes, _fallback_palette| {
            let job = payload
                .downcast_ref::<RedditScreenshotJob>()
                .ok_or_else(|| "Invalid RedditScreenshotJob payload".to_string())?;
            render_reddit_screenshot_job(job, private_bytes)
        }))
    }
}

/// Renders a toolkit-free [`RedditScreenshotJob`] to a chrome-free PNG offscreen via `vello-cpu`.
pub fn render_reddit_screenshot_job(
    job: &RedditScreenshotJob,
    private_bytes: &SharedPrivateBytes,
) -> Result<RenderedScreenshot, String> {
    if job.captured_cards.is_empty() {
        return Err("No Reddit stream cards to capture".to_string());
    }
    let palette = job.effective_theme.to_palette();
    let media_cache =
        MediaCache::with_shared_private_bytes(private_bytes.clone()).without_progressive_async();
    let scale = job.font_scale.clamp(0.5, 3.0);
    let width_mode = job.settings.card_width_mode;
    let vp_w = job.render_width.max(240.0);
    let vp_h = job.render_height.max(240.0);
    let stream_avail_w = (vp_w - 24.0).max(240.0);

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

    let nested_roots =
        crate::core::card_spec::build_nested_nodes_from_captured_cards(&job.captured_cards);
    let mut cards: Vec<Element<'_, ()>> = Vec::with_capacity(nested_roots.len());
    let mut max_outer_w = 0.0_f32;
    let max_visual_depth = 5u16;

    for node in nested_roots {
        let wt = resolve_reddit_nested_widths(&node, stream_avail_w, max_visual_depth, scale);
        max_outer_w = max_outer_w.max(wt.outer_width.min(stream_avail_w));
        let row_idx = node.item_key as usize;
        let card_el = render_reddit_nested_node(
            job.tab_id,
            row_idx,
            node,
            Some(&wt),
            &job.tab_state,
            &media_cache,
            0,
            max_visual_depth,
            stream_avail_w,
            true,
            &ctx,
            &palette,
        )
        .map(|_| ())
        .boxed();
        cards.push(card_el);
    }

    let root = wrap_screenshot_card_column(cards, width_mode, max_outer_w, vp_w, &palette);
    render_element_to_rendered_screenshot(root, vp_w, job.crop_to_content_width, &palette)
}
