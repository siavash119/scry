//! `iced` `0.15-dev` [`PluginView<ForumCore>`] implementation (`ForumIcedView`).

use std::collections::HashSet;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, RwLock};

use iced::widget::{Id, Space, button, column, container, row, scrollable, text};
use iced::{Alignment, Element, Length, Task, Widget};
use scry_core::{
    CardPadding, CardWidthMode, ListingViewMode, NESTED_CARD_RAIL_INDENT_PX, NestedCardWidthTree,
    TabId, TimestampDisplayMode, child_nested_avail_width, compute_nested_card_outer_width,
    nested_card_rail_overhead,
};
use scry_iced::{
    AppPalette, CoreUpdateContext, CustomColorsExt, IntoRegisteredPlugin, KeyedVirtualColumn,
    MeasuredLayoutCache, OffscreenScreenshotRenderer, PageLayout, PluginSnapshot, PluginStateRef,
    PluginView, PluginViewContext, RegisteredPluginBundle, RenderedScreenshot, RwLockTabViewCache,
    StreamScrollFilter, Toolbar, UniversalCard, ViewEvent, VirtualSliceMountSpec,
    card_padding_to_iced, compute_stream_geometry_key, compute_universal_card_width,
    mount_virtual_stream_slice, render_element_to_rendered_screenshot, render_rich_text_spans,
    should_emit_stream_scroll, toolbar_button, toolbar_toggle_button, wrap_screenshot_card_column,
};
use scry_runtime::ScrollIntent;

use crate::core::card_spec::{
    ForumCardSpec, ForumCardTone, ForumNestedCardNode, NESTED_CARD_PADDING, ROOT_CARD_PADDING,
    build_forum_nested_tree, resolve_forum_nested_tree_widths,
};
use crate::core::{ForumCore, ForumMessage, ForumScreenshotJob, ForumTabSession};
use crate::model::forum::ForumLinkTarget;
use crate::model::route::ForumRoute;

#[derive(Debug, Clone)]
pub enum ForumIcedViewMsg {
    Noop,
}

#[derive(Default)]
pub struct ForumIcedView {
    scroll_prefs: scry_core::ScrollPrefs,
    layout_caches: RwLockTabViewCache<Arc<RwLock<MeasuredLayoutCache>>>,
}

impl ForumIcedView {
    pub fn new() -> Self {
        Self::default()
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
        core: &ForumCore,
        route: &ForumRoute,
        sess: &ForumTabSession,
        ts_mode: TimestampDisplayMode,
    ) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        route.hash(&mut h);
        (sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog)
            .hash(&mut h);
        core.settings.max_nested_indent_depth.hash(&mut h);
        sess.filter_query.hash(&mut h);
        sess.flat_expanded_replies_hash().hash(&mut h);
        sess.revealed_stubs.len().hash(&mut h);
        sess.revealed_spoilers.len().hash(&mut h);
        sess.expanded_media_urls.len().hash(&mut h);
        sess.selected_only_filter.hash(&mut h);
        sess.stream.selection.len().hash(&mut h);
        sess.search_query.hash(&mut h);
        sess.search_highlight.hash(&mut h);
        ts_mode.hash(&mut h);
        if let Some(ref th) = sess.thread {
            th.thread_id.hash(&mut h);
            th.pages.len().hash(&mut h);
            th.post_count().hash(&mut h);
        }
        if let Some(ref l) = sess.listing {
            l.threads.len().hash(&mut h);
            l.current_page.hash(&mut h);
        }
        if let Some(ref idx) = sess.site_index {
            idx.categories.len().hash(&mut h);
        }
        sess.member.is_some().hash(&mut h);
        h.finish()
    }
}

pub fn forum_scroller_id(tab_id: TabId) -> Id {
    Id::from(format!("forum_stream_scroller_{tab_id}"))
}

pub fn forum_card_id(tab_id: TabId, item_key: u64) -> Id {
    Id::from(format!("forum_card_{tab_id}_{item_key}"))
}

fn scaled_pt(base: f32, font_scale: f32) -> f32 {
    (base * font_scale).clamp(8.0, 48.0)
}

fn tone_color(tone: ForumCardTone, p: &AppPalette) -> iced::Color {
    match tone {
        ForumCardTone::Primary => p.text_primary,
        ForumCardTone::Secondary => p.text_secondary,
        ForumCardTone::Muted => p.text_muted,
        ForumCardTone::Accent => p.accent,
        ForumCardTone::Success => p.accent_green,
        ForumCardTone::Warning => p.accent_orange,
    }
}

fn iced_forum_tight_width(
    spec: &ForumCardSpec,
    padding: CardPadding,
    avail_w: f32,
    font_scale: f32,
    for_screenshot: bool,
) -> f32 {
    let u_spec = spec.to_universal_card_spec(font_scale, padding, for_screenshot);
    compute_universal_card_width(&u_spec, avail_w.max(160.0), spec.max_width_px as f32)
}

fn iced_forum_card_outer_width(
    spec: &ForumCardSpec,
    padding: CardPadding,
    avail_w: f32,
    font_scale: f32,
    for_screenshot: bool,
) -> f32 {
    let own_tight_w = if spec.width_mode == CardWidthMode::Tight {
        iced_forum_tight_width(spec, padding, avail_w, font_scale, for_screenshot)
    } else {
        0.0
    };
    compute_nested_card_outer_width(
        spec.width_mode,
        spec.max_width_px as f32,
        avail_w.max(160.0),
        own_tight_w,
        0.0,
        0.0,
    )
}

fn resolve_iced_forum_nested_widths(
    root: &ForumNestedCardNode,
    stream_avail_w: f32,
    max_visual_depth: u16,
    font_scale: f32,
    for_screenshot: bool,
) -> NestedCardWidthTree {
    let root_rail_overhead =
        nested_card_rail_overhead(ROOT_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    let nested_rail_overhead =
        nested_card_rail_overhead(NESTED_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    resolve_forum_nested_tree_widths(
        root,
        stream_avail_w,
        max_visual_depth,
        root_rail_overhead,
        nested_rail_overhead,
        &|spec, pad, avail| iced_forum_tight_width(spec, pad, avail, font_scale, for_screenshot),
    )
}

#[allow(clippy::too_many_arguments)]
fn build_forum_universal_card<'a>(
    spec: &ForumCardSpec,
    tab_id: TabId,
    card_idx: usize,
    is_focused: bool,
    is_matched: bool,
    outer_w: f32,
    padding: CardPadding,
    bg_override: Option<iced::Color>,
    semantic_border: Option<(iced::Color, f32)>,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&scry_core::HintModeState>,
) -> UniversalCard<'a, ViewEvent<ForumMessage, ForumIcedViewMsg>> {
    let card_width = match spec.width_mode {
        CardWidthMode::Expand => Length::Fill,
        CardWidthMode::Fixed | CardWidthMode::Tight => Length::Fixed(outer_w),
    };

    let mut card = UniversalCard::new(card_idx, p)
        .id(forum_card_id(tab_id, spec.stream_key))
        .width(card_width)
        .padding(card_padding_to_iced(padding))
        .font_scale(font_scale)
        .focused(is_focused)
        .matched(is_matched && !for_screenshot)
        .for_screenshot(for_screenshot);
    if let Some(bg) = bg_override {
        card = card.background_override(Some(bg));
    }
    if let Some(border) = semantic_border {
        card = card.semantic_border(Some(border));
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
                .on_press(ViewEvent::Core(ForumMessage::OpenLink {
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
        .on_press(ViewEvent::Core(ForumMessage::RevealStub {
            tab_id,
            card_key: key_owned,
        }));
        card = card.body(reveal_btn.boxed());
    } else if !spec.body_spans.is_empty() || !spec.media.is_empty() || !spec.embeds.is_empty() {
        let mut body_col: iced::widget::Column<Element<'a, ViewEvent<ForumMessage, ForumIcedViewMsg>>> =
            column![].spacing(6).width(Length::Fill);

        if !spec.body_spans.is_empty() {
            let mut link_idx = 0usize;
            let item_key = spec.stream_key;
            let hinted_spans = scry_core::inject_hint_badges_in_spans(
                spec.body_spans.clone(),
                (!for_screenshot).then_some(hint_mode).flatten(),
                |_| {
                    let id = format!("forum:span:{item_key}:{link_idx}");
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
                move |target: ForumLinkTarget| {
                    ViewEvent::Core(ForumMessage::OpenLink {
                        tab_id,
                        target,
                        background: false,
                        force_external: false,
                    })
                },
            );
            body_col = body_col.push(body_el);
        }

        // Media attachment pills (clickable to open in-window lightbox)
        if !spec.media.is_empty() {
            let mut mrow = row![].spacing(8).align_y(Alignment::Center);
            for m in &spec.media {
                let lbl = text(format!("Image: {}", m.filename))
                    .size(scaled_pt(11.5, font_scale))
                    .color(p.accent);
                if for_screenshot {
                    mrow = mrow.push(lbl.boxed());
                } else {
                    let url_owned = m.url.clone();
                    let alt_owned = m.filename.clone();
                    let col = p.accent;
                    let btn = button(lbl)
                        .padding([2, 6])
                        .style(move |_theme, _status| button::Style {
                            background: None,
                            text_color: col,
                            border: iced::Border::default(),
                            ..Default::default()
                        })
                        .on_press(ViewEvent::Core(ForumMessage::OpenMediaLightbox {
                            tab_id,
                            url: url_owned,
                            alt: alt_owned,
                        }));
                    mrow = mrow.push(btn.boxed());
                }
            }
            body_col = body_col.push(mrow.boxed());
        }

        // Third-party embeds (YouTube, SoundCloud, Bandcamp, Vimeo)
        if !spec.embeds.is_empty() {
            let mut erow = row![].spacing(8).align_y(Alignment::Center);
            for emb in &spec.embeds {
                let lbl = text(emb.label.clone())
                    .size(scaled_pt(11.5, font_scale))
                    .color(p.accent_orange);
                if for_screenshot {
                    erow = erow.push(lbl.boxed());
                } else {
                    let url_owned = emb.url.clone();
                    let col = p.accent_orange;
                    let btn = button(lbl)
                        .padding([2, 6])
                        .style(move |_theme, _status| button::Style {
                            background: None,
                            text_color: col,
                            border: iced::Border::default(),
                            ..Default::default()
                        })
                        .on_press(ViewEvent::Core(ForumMessage::OpenLink {
                            tab_id,
                            target: ForumLinkTarget::ExternalUrl(url_owned),
                            background: false,
                            force_external: false,
                        }));
                    erow = erow.push(btn.boxed());
                }
            }
            body_col = body_col.push(erow.boxed());
        }

        card = card.body(body_col.boxed());
    }

    if !spec.footer_pills.is_empty() {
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
                    .on_press(ViewEvent::Core(ForumMessage::OpenLink {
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

    card
}

#[allow(clippy::too_many_arguments)]
fn render_forum_card<'a>(
    spec: &ForumCardSpec,
    tab_id: TabId,
    card_idx: usize,
    is_focused: bool,
    is_selected: bool,
    is_matched: bool,
    stream_avail_w: f32,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&scry_core::HintModeState>,
) -> Element<'a, ViewEvent<ForumMessage, ForumIcedViewMsg>> {
    let outer_w = iced_forum_card_outer_width(
        spec,
        ROOT_CARD_PADDING,
        stream_avail_w,
        font_scale,
        for_screenshot,
    );
    let semantic_border = if is_selected && !for_screenshot {
        Some((p.accent, 2.0))
    } else if spec.is_sticky {
        Some((p.accent_orange, 1.0))
    } else {
        None
    };
    let bg_override = spec.is_category_header.then_some(p.bg_surface);
    let card = build_forum_universal_card(
        spec,
        tab_id,
        card_idx,
        is_focused,
        is_matched,
        outer_w,
        ROOT_CARD_PADDING,
        bg_override,
        semantic_border,
        font_scale,
        for_screenshot,
        p,
        hint_mode,
    );

    let mut card_el = card.into_element();
    if !for_screenshot
        && !spec.is_filtered_stub
        && let Some(target_route) = spec.thread_route.as_ref().or(spec.subforum_route.as_ref())
    {
        let r1 = target_route.clone();
        let r2 = target_route.clone();
        card_el = iced::widget::mouse_area(card_el)
            .on_press(ViewEvent::Core(ForumMessage::OpenLink {
                tab_id,
                target: ForumLinkTarget::Route(r1),
                background: false,
                force_external: false,
            }))
            .on_middle_press(ViewEvent::Core(ForumMessage::OpenLink {
                tab_id,
                target: ForumLinkTarget::Route(r2),
                background: true,
                force_external: false,
            }))
            .boxed();
    }
    card_el
}

#[allow(clippy::too_many_arguments)]
fn render_forum_nested_node<'a>(
    node: &ForumNestedCardNode,
    width_tree: Option<&NestedCardWidthTree>,
    tab_id: TabId,
    focused_idx: Option<usize>,
    selected_keys: Option<&scry_core::StreamSelection>,
    matched_keys: Option<&HashSet<u64>>,
    visual_depth: u16,
    max_visual_depth: u16,
    avail_width: f32,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&scry_core::HintModeState>,
) -> Element<'a, ViewEvent<ForumMessage, ForumIcedViewMsg>> {
    let computed_tree = if width_tree.is_none() {
        Some(resolve_iced_forum_nested_widths(
            node,
            avail_width,
            max_visual_depth.saturating_sub(visual_depth),
            font_scale,
            for_screenshot,
        ))
    } else {
        None
    };
    let active_tree = width_tree.or(computed_tree.as_ref());

    let is_nested = visual_depth > 0;
    let padding = if is_nested {
        NESTED_CARD_PADDING
    } else {
        ROOT_CARD_PADDING
    };
    let outer_w = active_tree.map_or_else(
        || {
            iced_forum_card_outer_width(
                &node.spec,
                padding,
                avail_width,
                font_scale,
                for_screenshot,
            )
        },
        |t| t.outer_width,
    );
    let bg_override = if !is_nested {
        None
    } else if visual_depth.is_multiple_of(2) {
        Some(p.bg_input_alt)
    } else {
        Some(p.bg_input)
    };
    let is_focused = !for_screenshot && focused_idx == Some(node.card_idx);
    let is_selected =
        !for_screenshot && selected_keys.is_some_and(|sel| sel.contains(node.spec.stream_key));
    let is_matched =
        !for_screenshot && matched_keys.is_some_and(|m| m.contains(&node.spec.stream_key));
    let depth_border_col = match node.raw_depth % 4 {
        1 => p.accent,
        2 => p.accent_orange,
        3 => p.accent_green,
        _ => p.border_subtle,
    };
    let semantic_border = if is_selected {
        Some((p.accent, 2.0))
    } else if is_nested {
        Some((depth_border_col, 1.0))
    } else {
        None
    };

    let rail_overhead = nested_card_rail_overhead(padding, NESTED_CARD_RAIL_INDENT_PX);
    let can_indent_children = visual_depth < max_visual_depth;

    let mut card = build_forum_universal_card(
        &node.spec,
        tab_id,
        node.card_idx,
        is_focused,
        is_matched,
        outer_w,
        padding,
        bg_override,
        semantic_border,
        font_scale,
        for_screenshot,
        p,
        hint_mode,
    );

    let mut flattened_siblings: Vec<&ForumNestedCardNode> = Vec::new();
    if !node.children.is_empty() {
        if can_indent_children {
            let child_avail = child_nested_avail_width(avail_width, rail_overhead);
            for (child_idx, child) in node.children.iter().enumerate() {
                let child_is_focused = !for_screenshot && focused_idx == Some(child.card_idx);
                let child_wt = active_tree.and_then(|t| t.children.get(child_idx));
                let child_el = render_forum_nested_node(
                    child,
                    child_wt,
                    tab_id,
                    focused_idx,
                    selected_keys,
                    matched_keys,
                    visual_depth.saturating_add(1),
                    max_visual_depth,
                    child_avail,
                    font_scale,
                    for_screenshot,
                    p,
                    hint_mode,
                );
                card = card.push_nested_child(child_el, Length::Fill, child_is_focused);
            }
        } else {
            flattened_siblings.extend(node.children.iter());
        }
    }

    let self_el = card.into_element();
    if flattened_siblings.is_empty() {
        self_el
    } else {
        let mut flat_col: iced::widget::Column<
            Element<'a, ViewEvent<ForumMessage, ForumIcedViewMsg>>,
        > = column![self_el].spacing(6).width(Length::Fill);
        for child in flattened_siblings {
            flat_col = flat_col.push(render_forum_nested_node(
                child,
                None,
                tab_id,
                focused_idx,
                selected_keys,
                matched_keys,
                visual_depth,
                max_visual_depth,
                avail_width,
                font_scale,
                for_screenshot,
                p,
                hint_mode,
            ));
        }
        flat_col.boxed()
    }
}

fn build_toolbar<'a>(
    core: &ForumCore,
    tab_id: TabId,
    route: &ForumRoute,
    sess: &ForumTabSession,
    p: &AppPalette,
) -> Element<'a, ViewEvent<ForumMessage, ForumIcedViewMsg>> {
    let title = route.display_title(&core.settings.site_registry);
    let mut tb = Toolbar::new(p).title(title);

    if let Some(site_id) = route.site_id() {
        let idx_route = ForumRoute::SiteIndex {
            site_id: site_id.to_string(),
        };
        let wn_route = ForumRoute::WhatsNew {
            site_id: site_id.to_string(),
            page: 1,
        };
        tb = tb.push_left(toolbar_toggle_button(
            "Index",
            matches!(route, ForumRoute::SiteIndex { .. }),
            p,
            ViewEvent::Core(ForumMessage::OpenLink {
                tab_id,
                target: ForumLinkTarget::Route(idx_route),
                background: false,
                force_external: false,
            }),
        ));
        tb = tb.push_left(toolbar_toggle_button(
            "What's New",
            matches!(route, ForumRoute::WhatsNew { .. }),
            p,
            ViewEvent::Core(ForumMessage::OpenLink {
                tab_id,
                target: ForumLinkTarget::Route(wn_route),
                background: false,
                force_external: false,
            }),
        ));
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
            ViewEvent::Core(ForumMessage::ToggleListingViewMode(tab_id)),
        ));
    }

    if let Some(ref th) = sess.thread {
        if th.has_prev_page() {
            tb = tb.push_left(toolbar_button(
                "Prev Page",
                p,
                ViewEvent::Core(ForumMessage::LoadPrevPage(tab_id)),
            ));
        }
        tb = tb.push_pill(format!(
            "Page {}-{} / {}",
            th.lowest_loaded_page(),
            th.highest_loaded_page(),
            th.total_pages
        ));
        if th.has_next_page() {
            tb = tb.push_left(toolbar_button(
                if sess.is_loading_more {
                    "Loading..."
                } else {
                    "Next Page"
                },
                p,
                ViewEvent::Core(ForumMessage::LoadNextPage(tab_id)),
            ));
        }
        tb = tb.push_right(toolbar_toggle_button(
            if sess.is_archived { "Archived" } else { "Archive" },
            sess.is_archived,
            p,
            ViewEvent::Core(ForumMessage::ToggleArchiveThread(tab_id)),
        ));
        if th.total_pages > 1 {
            let all_label = match sess.archive_all_progress {
                Some((done, total)) => format!("Archiving {done}/{total}..."),
                None => "Archive All Pages".to_string(),
            };
            tb = tb.push_right(toolbar_button(
                all_label,
                p,
                ViewEvent::Core(ForumMessage::ArchiveAllPages(tab_id)),
            ));
        }
    }

    if !sess.stream.selection.is_empty() {
        tb = tb.push_right(toolbar_button(
            format!("Screenshot ({})", sess.stream.selection.len()),
            p,
            ViewEvent::Core(ForumMessage::ScreenshotSelected(tab_id)),
        ));
        tb = tb.push_right(toolbar_button(
            "Clear",
            p,
            ViewEvent::Core(ForumMessage::ClearSelection(tab_id)),
        ));
    }

    tb = tb.push_right(toolbar_button(
        if sess.is_loading {
            "Loading..."
        } else {
            "Refresh"
        },
        p,
        ViewEvent::Core(ForumMessage::RefreshTab(tab_id)),
    ));

    tb.view()
}

impl PluginView<ForumCore> for ForumIcedView {
    type ViewMessage = ForumIcedViewMsg;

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
        _core: &ForumCore,
        _ctx: CoreUpdateContext,
        _state: PluginStateRef<'_, ForumRoute, ForumTabSession>,
        scroll_intents: &[ScrollIntent],
    ) -> Task<ViewEvent<ForumMessage, Self::ViewMessage>> {
        if scroll_intents.is_empty() {
            return Task::none();
        }
        scry_iced::scroll_ops::execute_scroll_intents_with_scroll_prefs(
            scroll_intents,
            self.scroll_prefs,
            |tid, _| forum_scroller_id(tid),
            |tid, item_key, _, _| forum_card_id(tid, item_key),
        )
    }

    fn view<'a>(
        &'a self,
        core: &'a ForumCore,
        tab_id: TabId,
        route: &ForumRoute,
        snap: PluginSnapshot<'a, ForumRoute, ForumTabSession>,
        ctx: PluginViewContext<'a>,
    ) -> Element<'a, ViewEvent<ForumMessage, Self::ViewMessage>> {
        let p = ctx.palette;
        let font_scale = scry_core::post_font_scale(ctx.post_font_size);
        let media_cache = snap.media;
        let Some(sess) = snap.tab(tab_id) else {
            return PageLayout::view(
                Space::new().height(0).boxed(),
                container(text("Loading forum...").size(13).color(p.text_muted))
                    .padding(16)
                    .boxed(),
                &p,
            );
        };

        let active_route = if matches!(route, ForumRoute::ProbeUrl { .. }) {
            &sess.route
        } else {
            route
        };
        let toolbar = build_toolbar(core, tab_id, active_route, sess, &p);
        let is_private = snap.is_tab_private(tab_id);
        let measured_cache = self.layout_cache_for_tab(tab_id, is_private);
        let vp_w = if sess.stream.viewport_width >= 200.0 {
            sess.stream.viewport_width
        } else {
            ctx.window_size.width.max(320.0)
        };
        let vp_h = if sess.stream.viewport_height >= 160.0 {
            sess.stream.viewport_height
        } else {
            ctx.window_size.height.max(240.0)
        };
        let stream_avail_w = (vp_w - 32.0).max(220.0);
        let state_hash =
            Self::compute_state_hash(core, active_route, sess, ctx.timestamp_display_mode);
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

        let matched_set = sess.search_matched_set();

        // Shared virtualized CatalogGrid for Subforum & WhatsNew listings
        if active_route.is_listing()
            && sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog
        {
            let header_banner: Option<Element<'a, ViewEvent<ForumMessage, Self::ViewMessage>>> =
                if let Some(ref rec) = sess.auth_recovery {
                    let active_src = core.cookies.cookie_import_source();
                    let src_opts = core.cookies.available_import_sources();
                    Some(
                        scry_iced::AuthRecoveryBanner::new(rec, &p)
                            .scope(format!("forum_tab_{tab_id}"))
                            .font_scale(font_scale)
                            .import_source(&active_src, &src_opts)
                            .on_action(move |action| {
                                ViewEvent::Core(ForumMessage::AuthRecoveryAction { tab_id, action })
                            })
                            .into_element(),
                    )
                } else {
                    sess.error.as_ref().map(|err| {
                        text(format!("Error: {err}"))
                            .size(scaled_pt(12.5, font_scale))
                            .color(p.danger)
                            .boxed()
                    })
                };
            let projected = sess.project_catalog_tiles(
                &core.settings,
                ctx.timestamp_display_mode,
                &matched_set,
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
                    "Load Next Page".to_string()
                },
                is_focused: sess.load_more_focused,
                loading: sess.is_loading_more,
                on_press: Some(ViewEvent::Core(ForumMessage::LoadNextPage(tab_id))),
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
                    geometry_key: geometry_key ^ 0xF020_CA7A ^ ((layout_mode as u64) << 4),
                    scroller_id: forum_scroller_id(tab_id),
                    viewport_height: vp_h,
                    focused_item_idx: if sess.load_more_focused && has_more {
                        Some(tiles.len())
                    } else {
                        (sess.stream.focused_idx < tiles.len()).then_some(sess.stream.focused_idx)
                    },
                    smooth_wheel_scrolling: self.scroll_prefs.smooth_wheel,
                    header: header_banner,
                    footer: None,
                    load_more: load_more_tile,
                    hint_mode: ctx.hint_mode,
                },
                &tiles,
                media_cache,
                &p,
                move |_, item_key| forum_card_id(tab_id, item_key),
                move |idx, _| {
                    let target = routes_rc
                        .get(idx)
                        .cloned()
                        .map(ForumLinkTarget::Route)
                        .unwrap_or(ForumLinkTarget::JumpToPost(0));
                    ViewEvent::Core(ForumMessage::OpenLink {
                        tab_id,
                        target,
                        background: cmd_held,
                        force_external: false,
                    })
                },
                move |idx, _| {
                    let target = routes_mid.get(idx).cloned().map(ForumLinkTarget::Route)?;
                    Some(ViewEvent::Core(ForumMessage::OpenLink {
                        tab_id,
                        target,
                        background: true,
                        force_external: false,
                    }))
                },
                move |vp| {
                    ViewEvent::Core(ForumMessage::CatalogScrolled {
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
        let mut list_col: iced::widget::Column<
            Element<'a, ViewEvent<ForumMessage, Self::ViewMessage>>,
        > = column![].spacing(8).padding([8, 16]).width(Length::Fill);

        if let Some(ref rec) = sess.auth_recovery {
            let active_src = core.cookies.cookie_import_source();
            let src_opts = core.cookies.available_import_sources();
            let banner = scry_iced::AuthRecoveryBanner::new(rec, &p)
                .scope(format!("forum_tab_{tab_id}"))
                .font_scale(font_scale)
                .import_source(&active_src, &src_opts)
                .on_action(move |action| {
                    ViewEvent::Core(ForumMessage::AuthRecoveryAction { tab_id, action })
                })
                .into_element();
            list_col = list_col.push(banner);
        } else if let Some(ref err) = sess.error {
            list_col = list_col.push(
                text(format!("Error: {err}"))
                    .size(scaled_pt(12.5, font_scale))
                    .color(p.danger)
                    .boxed(),
            );
        }

        if sess.thread.is_some() {
            let roots = sess.project_thread_tree(
                &core.settings,
                core.global_card_layout,
                ctx.timestamp_display_mode,
            );
            if roots.is_empty() && !sess.is_loading {
                list_col = list_col.push(
                    text("No posts loaded yet. Click Refresh to fetch.")
                        .size(scaled_pt(13.0, font_scale))
                        .color(p.text_muted)
                        .boxed(),
                );
            } else if !roots.is_empty() {
                let max_visual_depth = core.settings.max_nested_indent_depth;
                let total_items = roots.len();
                let pos = roots
                    .partition_point(|r| r.card_idx <= sess.stream.focused_idx)
                    .saturating_sub(1);
                let focused_vis_idx = Some(pos.min(total_items - 1));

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
                    |idx| roots[idx].item_key,
                    |idx, _exact| {
                        let wt = resolve_iced_forum_nested_widths(
                            &roots[idx],
                            stream_avail_w,
                            max_visual_depth,
                            font_scale,
                            false,
                        );
                        (wt.outer_width, 120.0)
                    },
                    |idx, _| {
                        render_forum_nested_node(
                            &roots[idx],
                            None,
                            tab_id,
                            Some(sess.stream.focused_idx),
                            Some(&sess.stream.selection),
                            Some(&matched_set),
                            0,
                            max_visual_depth,
                            stream_avail_w,
                            font_scale,
                            false,
                            &p,
                            ctx.hint_mode,
                        )
                    },
                );
                list_col = list_col.push(vcol.into_element());

                if sess.thread.as_ref().is_some_and(|t| t.has_next_page()) {
                    list_col = list_col.push(toolbar_button(
                        if sess.is_loading_more {
                            "Loading next page..."
                        } else {
                            "Load Next Page"
                        },
                        &p,
                        ViewEvent::Core(ForumMessage::LoadNextPage(tab_id)),
                    ));
                }
            }
        } else {
            let cards = sess.project_cards(
                &core.settings,
                core.global_card_layout,
                ctx.timestamp_display_mode,
            );
            if cards.is_empty() && !sess.is_loading {
                list_col = list_col.push(
                    text("No forum items loaded yet. Click Refresh to fetch.")
                        .size(scaled_pt(13.0, font_scale))
                        .color(p.text_muted)
                        .boxed(),
                );
            } else if !cards.is_empty() {
                let total_items = cards.len();
                let focused_vis_idx = Some(sess.stream.focused_idx.min(total_items - 1));
                let card_specs: Vec<ForumCardSpec> = cards.into_iter().map(|(_, s)| s).collect();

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
                            iced_forum_card_outer_width(
                                s,
                                ROOT_CARD_PADDING,
                                stream_avail_w,
                                font_scale,
                                false,
                            )
                        });
                        (w, 100.0)
                    },
                    |idx, _| {
                        let spec = &card_specs[idx];
                        let is_focused = sess.stream.focused_idx == idx;
                        let is_selected = sess.stream.selection.contains(spec.stream_key);
                        let is_matched = matched_set.contains(&spec.stream_key);
                        render_forum_card(
                            spec,
                            tab_id,
                            idx,
                            is_focused,
                            is_selected,
                            is_matched,
                            stream_avail_w,
                            font_scale,
                            false,
                            &p,
                            ctx.hint_mode,
                        )
                    },
                );
                list_col = list_col.push(vcol.into_element());

                if active_route.is_listing() && sess.has_more_listing() {
                    list_col = list_col.push(toolbar_button(
                        if sess.is_loading_more {
                            "Loading next page..."
                        } else {
                            "Load Next Page"
                        },
                        &p,
                        ViewEvent::Core(ForumMessage::LoadNextPage(tab_id)),
                    ));
                }
            }
        }

        let scroll_filter = StreamScrollFilter::from_stream(&sess.stream);
        let body = scry_iced::scroll_ops::autoscroll_scrollable(
            scrollable(list_col)
                .id(forum_scroller_id(tab_id))
                .smooth_scroll(self.scroll_prefs.smooth_wheel)
                .width(Length::Fill)
                .height(Length::Fill)
                .on_scroll(move |vp| {
                    should_emit_stream_scroll(scroll_filter, vp).then_some(ViewEvent::Core(
                        ForumMessage::StreamScrolled {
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
                .downcast_ref::<ForumScreenshotJob>()
                .ok_or_else(|| "Invalid ForumScreenshotJob payload".to_string())?;
            render_forum_screenshot_job(job)
        }))
    }
}

/// Renders a [`ForumScreenshotJob`] to a chrome-free offscreen PNG via `vello-cpu`.
pub fn render_forum_screenshot_job(
    job: &ForumScreenshotJob,
) -> Result<RenderedScreenshot, String> {
    let p = job.effective_theme.to_palette();
    let stream_avail_w = (job.render_width - 32.0).max(240.0);
    let keyed: Vec<(u64, ForumCardSpec)> = job
        .captured_cards
        .iter()
        .cloned()
        .map(|s| (s.stream_key, s))
        .collect();
    let roots = build_forum_nested_tree(keyed);
    let max_visual_depth = job.settings.max_nested_indent_depth;

    let mut cards: Vec<Element<'_, ViewEvent<ForumMessage, ForumIcedViewMsg>>> =
        Vec::with_capacity(roots.len());
    for node in &roots {
        cards.push(render_forum_nested_node(
            node,
            None,
            job.tab_id,
            None,
            None,
            None,
            0,
            max_visual_depth,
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

impl IntoRegisteredPlugin for ForumCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, ForumIcedView::new())
    }
}
