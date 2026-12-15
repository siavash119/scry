//! `egui` `0.38` [`PluginView<ForumCore>`] implementation (`ForumEguiView`).

use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{Hash, Hasher};

use egui::{CornerRadius, Frame, Margin, RichText, Stroke};
use scry_core::{
    CardPadding, CardWidthMode, ListingViewMode, MIN_NESTED_CARD_WIDTH_PX,
    NESTED_CARD_RAIL_INDENT_PX, NestedCardWidthTree, TabId, TabViewCache, TimestampDisplayMode,
    VIRTUAL_STREAM_SENTINEL_START, child_nested_avail_width, compute_nested_card_outer_width,
    nested_card_rail_overhead,
};
use scry_egui::{
    AppPalette, CardSlotRects, CustomColorsExt, EguiViewContext, EguiVirtualStreamState,
    IntoRegisteredPlugin, OffscreenRenderOptions, OffscreenScreenshotRenderer, PluginSnapshot,
    PluginView, RegisteredPluginBundle, RenderedScreenshot, UniversalCard, compute_egui_card_width,
    compute_egui_stream_geometry_key, render_egui_offscreen_with_options, show_nested_card_rail,
};
use scry_runtime::{ScrollIntent, SharedPrivateBytes};

use crate::core::card_spec::{
    ForumCardSpec, ForumCardTone, ForumNestedCardNode, NESTED_CARD_PADDING, ROOT_CARD_PADDING,
    build_forum_nested_tree, resolve_forum_nested_tree_widths,
};
use crate::core::{ForumCore, ForumMessage, ForumScreenshotJob, ForumTabSession};
use crate::model::forum::ForumLinkTarget;
use crate::model::route::ForumRoute;

const LOAD_MORE_ITEM_KEY: u64 = VIRTUAL_STREAM_SENTINEL_START - 2;

#[derive(Default)]
struct ForumEguiTabCache {
    stream: EguiVirtualStreamState<String>,
    catalog_scroll: scry_egui::EguiScrollSurface,
    last_viewport: Option<(f32, f32)>,
}

#[derive(Default)]
pub struct ForumEguiView {
    tabs: TabViewCache<ForumEguiTabCache>,
}

impl ForumEguiView {
    pub fn new() -> Self {
        Self::default()
    }

    fn ensure_tab_mut(&mut self, tab_id: TabId, is_private: bool) -> &mut ForumEguiTabCache {
        self.tabs
            .get_or_insert_with(tab_id, is_private, ForumEguiTabCache::default)
    }

    fn compute_state_hash(
        core: &ForumCore,
        route: &ForumRoute,
        sess: &ForumTabSession,
        ts_mode: TimestampDisplayMode,
        has_load_more: bool,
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
        has_load_more.hash(&mut h);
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

impl IntoRegisteredPlugin for ForumCore {
    fn into_registered_plugin(self) -> RegisteredPluginBundle {
        RegisteredPluginBundle::from_core_and_view(self, ForumEguiView::new())
    }
}

fn scaled_pt(base: f32, font_scale: f32) -> f32 {
    (base * font_scale).clamp(8.0, 48.0)
}

fn tone_color(tone: ForumCardTone, p: &AppPalette) -> egui::Color32 {
    match tone {
        ForumCardTone::Primary => p.text_primary,
        ForumCardTone::Secondary => p.text_secondary,
        ForumCardTone::Muted => p.text_muted,
        ForumCardTone::Accent => p.accent,
        ForumCardTone::Success => p.accent_green,
        ForumCardTone::Warning => p.accent_orange,
    }
}

fn egui_forum_tight_width(
    ctx: &egui::Context,
    spec: &ForumCardSpec,
    padding: CardPadding,
    avail_w: f32,
    font_scale: f32,
    for_screenshot: bool,
) -> f32 {
    let u_spec = spec.to_universal_card_spec(font_scale, padding, for_screenshot);
    compute_egui_card_width(ctx, &u_spec, avail_w.max(160.0), spec.max_width_px as f32)
}

fn egui_forum_card_outer_width(
    ctx: &egui::Context,
    spec: &ForumCardSpec,
    padding: CardPadding,
    avail_w: f32,
    font_scale: f32,
    for_screenshot: bool,
) -> f32 {
    let own_tight_w = if spec.width_mode == CardWidthMode::Tight {
        egui_forum_tight_width(ctx, spec, padding, avail_w, font_scale, for_screenshot)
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

fn resolve_egui_forum_nested_widths(
    ctx: &egui::Context,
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
        &|spec, pad, avail| {
            egui_forum_tight_width(ctx, spec, pad, avail, font_scale, for_screenshot)
        },
    )
}

#[allow(clippy::too_many_arguments)]
fn show_egui_forum_header(
    ui: &mut egui::Ui,
    spec: &ForumCardSpec,
    tab_id: TabId,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    emit: &mut dyn FnMut(ForumMessage),
) {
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
                    emit(ForumMessage::OpenLink {
                        tab_id,
                        target: target.clone(),
                        background: ui.input(|i| i.modifiers.command || i.modifiers.alt),
                        force_external: false,
                    });
                }
            } else {
                ui.label(rt);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn show_egui_forum_body(
    ui: &mut egui::Ui,
    spec: &ForumCardSpec,
    tab_id: TabId,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&scry_core::HintModeState>,
    emit: &mut dyn FnMut(ForumMessage),
) {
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
            emit(ForumMessage::RevealStub {
                tab_id,
                card_key: spec.key.clone(),
            });
        }
    } else if !spec.body_spans.is_empty() {
        let hint_prefix = format!("forum:span:{}", spec.stream_key);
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
                    scry_core::RichTextStyle::PinkQuote | scry_core::RichTextStyle::Danger => {
                        p.danger
                    }
                    scry_core::RichTextStyle::Callout => p.accent,
                    scry_core::RichTextStyle::InlineCode | scry_core::RichTextStyle::BlockCode => {
                        p.text_secondary
                    }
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
                    scry_core::RichTextStyle::InlineCode | scry_core::RichTextStyle::BlockCode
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
                    if ui.add(egui::Label::new(rt).sense(egui::Sense::click())).clicked() {
                        emit(ForumMessage::OpenLink {
                            tab_id,
                            target: target.clone(),
                            background: ui.input(|i| i.modifiers.command || i.modifiers.alt),
                            force_external: false,
                        });
                    }
                } else {
                    ui.label(rt);
                }
            }
        });
    }

    // Media attachment pills (clickable to open in-window lightbox)
    if !spec.media.is_empty() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for m in &spec.media {
                let rt = RichText::new(format!("Image: {}", m.filename))
                    .size(scaled_pt(11.5, font_scale))
                    .color(p.accent);
                if !for_screenshot
                    && ui.add(egui::Label::new(rt).sense(egui::Sense::click())).clicked()
                {
                    emit(ForumMessage::OpenMediaLightbox {
                        tab_id,
                        url: m.url.clone(),
                        alt: m.filename.clone(),
                    });
                } else if for_screenshot {
                    ui.label(
                        RichText::new(format!("Image: {}", m.filename))
                            .size(scaled_pt(11.5, font_scale))
                            .color(p.accent),
                    );
                }
            }
        });
    }

    // Third-party embeds
    if !spec.embeds.is_empty() {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for emb in &spec.embeds {
                let rt = RichText::new(&emb.label)
                    .size(scaled_pt(11.5, font_scale))
                    .color(p.accent_orange);
                if !for_screenshot
                    && ui.add(egui::Label::new(rt).sense(egui::Sense::click())).clicked()
                {
                    emit(ForumMessage::OpenLink {
                        tab_id,
                        target: ForumLinkTarget::ExternalUrl(emb.url.clone()),
                        background: false,
                        force_external: false,
                    });
                } else if for_screenshot {
                    ui.label(
                        RichText::new(&emb.label)
                            .size(scaled_pt(11.5, font_scale))
                            .color(p.accent_orange),
                    );
                }
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn show_egui_forum_footer(
    ui: &mut egui::Ui,
    spec: &ForumCardSpec,
    tab_id: TabId,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    emit: &mut dyn FnMut(ForumMessage),
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        for pill in &spec.footer_pills {
            let color = tone_color(pill.tone, p);
            let rt = RichText::new(&pill.label)
                .size(scaled_pt(11.5, font_scale))
                .color(color);
            if let Some(ref target) = pill.link
                && !for_screenshot
            {
                if ui.add(egui::Label::new(rt).sense(egui::Sense::click())).clicked() {
                    emit(ForumMessage::OpenLink {
                        tab_id,
                        target: target.clone(),
                        background: ui.input(|i| i.modifiers.command || i.modifiers.alt),
                        force_external: false,
                    });
                }
            } else {
                ui.label(rt);
            }
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn render_egui_forum_card(
    ui: &mut egui::Ui,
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
    emit: &mut dyn FnMut(ForumMessage),
) -> CardSlotRects {
    let outer_w = egui_forum_card_outer_width(
        ui.ctx(),
        spec,
        ROOT_CARD_PADDING,
        stream_avail_w,
        font_scale,
        for_screenshot,
    );
    let pending: RefCell<Vec<ForumMessage>> = RefCell::new(Vec::new());
    let pending_ref = &pending;
    let mut card = UniversalCard::new(card_idx, p)
        .outer_width(Some(outer_w))
        .padding(ROOT_CARD_PADDING)
        .font_scale(font_scale)
        .focused(is_focused)
        .matched(is_matched && !for_screenshot)
        .for_screenshot(for_screenshot);
    if spec.is_category_header {
        card = card.background_override(Some(p.bg_surface));
    }
    if is_selected && !for_screenshot {
        card = card.semantic_border(Some((p.accent, 2.0)));
    } else if spec.is_sticky {
        card = card.semantic_border(Some((p.accent_orange, 1.0)));
    }

    if !spec.header_chips.is_empty() {
        card = card.header_left(move |ui| {
            let mut push_msg = |m: ForumMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            show_egui_forum_header(ui, spec, tab_id, font_scale, for_screenshot, p, &mut push_msg);
        });
    }
    if spec.is_filtered_stub
        || !spec.body_spans.is_empty()
        || !spec.media.is_empty()
        || !spec.embeds.is_empty()
    {
        card = card.body(move |ui| {
            let mut push_msg = |m: ForumMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            show_egui_forum_body(
                ui,
                spec,
                tab_id,
                font_scale,
                for_screenshot,
                p,
                hint_mode,
                &mut push_msg,
            );
        });
    }
    if !spec.footer_pills.is_empty() {
        card = card.footer(move |ui| {
            let mut push_msg = |m: ForumMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            show_egui_forum_footer(ui, spec, tab_id, font_scale, for_screenshot, p, &mut push_msg);
        });
    }
    let resp = card.show(ui);

    for m in pending.into_inner() {
        emit(m);
    }

    if !for_screenshot {
        let nav_route = spec.thread_route.as_ref().or(spec.subforum_route.as_ref());
        if resp.middle_clicked
            && !spec.is_filtered_stub
            && let Some(r) = nav_route
        {
            emit(ForumMessage::OpenLink {
                tab_id,
                target: ForumLinkTarget::Route(r.clone()),
                background: true,
                force_external: false,
            });
        } else if resp.clicked {
            if !spec.is_filtered_stub
                && let Some(r) = nav_route
            {
                emit(ForumMessage::OpenLink {
                    tab_id,
                    target: ForumLinkTarget::Route(r.clone()),
                    background: ui.input(|i| i.modifiers.command || i.modifiers.alt),
                    force_external: false,
                });
            } else {
                emit(ForumMessage::FocusCard {
                    tab_id,
                    index: card_idx,
                });
            }
        }
    }

    CardSlotRects {
        card_rect: resp.card_rect,
        body_rect: resp.body_rect,
        media_rect: resp.media_rect,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_forum_nested_node(
    ui: &mut egui::Ui,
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
    emit: &mut dyn FnMut(ForumMessage),
) -> CardSlotRects {
    let avail_w = avail_width.max(MIN_NESTED_CARD_WIDTH_PX);
    let computed_tree = if width_tree.is_none() {
        Some(resolve_egui_forum_nested_widths(
            ui.ctx(),
            node,
            avail_w,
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
            egui_forum_card_outer_width(
                ui.ctx(),
                &node.spec,
                padding,
                avail_w,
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

    let pending: RefCell<Vec<ForumMessage>> = RefCell::new(Vec::new());
    let pending_ref = &pending;
    let mut card = UniversalCard::new(node.card_idx, p)
        .outer_width(Some(outer_w))
        .padding(padding)
        .font_scale(font_scale)
        .focused(is_focused)
        .matched(is_matched)
        .for_screenshot(for_screenshot);
    if let Some(bg) = bg_override {
        card = card.background_override(Some(bg));
    }
    if let Some(border) = semantic_border {
        card = card.semantic_border(Some(border));
    }

    if !node.spec.header_chips.is_empty() {
        let spec_ref = &node.spec;
        card = card.header_left(move |ui| {
            let mut push_msg = |m: ForumMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            show_egui_forum_header(ui, spec_ref, tab_id, font_scale, for_screenshot, p, &mut push_msg);
        });
    }
    if node.spec.is_filtered_stub
        || !node.spec.body_spans.is_empty()
        || !node.spec.media.is_empty()
        || !node.spec.embeds.is_empty()
    {
        let spec_ref = &node.spec;
        card = card.body(move |ui| {
            let mut push_msg = |m: ForumMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            show_egui_forum_body(
                ui,
                spec_ref,
                tab_id,
                font_scale,
                for_screenshot,
                p,
                hint_mode,
                &mut push_msg,
            );
        });
    }
    if !node.spec.footer_pills.is_empty() {
        let spec_ref = &node.spec;
        card = card.footer(move |ui| {
            let mut push_msg = |m: ForumMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            show_egui_forum_footer(ui, spec_ref, tab_id, font_scale, for_screenshot, p, &mut push_msg);
        });
    }

    if !node.children.is_empty() && can_indent_children {
        let children = &node.children;
        let child_avail = child_nested_avail_width(avail_w, rail_overhead);
        card = card.extra_children(move |ui| {
            let mut push_msg = |m: ForumMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            for (child_idx, child) in children.iter().enumerate() {
                if child_idx > 0 {
                    ui.add_space(6.0);
                }
                let child_is_focused = !for_screenshot && focused_idx == Some(child.card_idx);
                let child_wt = active_tree.and_then(|t| t.children.get(child_idx));
                let _ = show_nested_card_rail(ui, child_is_focused, for_screenshot, p, |ui| {
                    render_egui_forum_nested_node(
                        ui,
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
                        &mut push_msg,
                    )
                });
            }
        });
    }

    let resp = card.show(ui);

    for m in pending.into_inner() {
        emit(m);
    }

    if !for_screenshot && resp.clicked {
        emit(ForumMessage::FocusCard {
            tab_id,
            index: node.card_idx,
        });
    }

    if !node.children.is_empty() && !can_indent_children {
        for child in &node.children {
            ui.add_space(6.0);
            let _ = render_egui_forum_nested_node(
                ui,
                child,
                None,
                tab_id,
                focused_idx,
                selected_keys,
                matched_keys,
                visual_depth,
                max_visual_depth,
                avail_w,
                font_scale,
                for_screenshot,
                p,
                hint_mode,
                emit,
            );
        }
    }

    CardSlotRects {
        card_rect: resp.card_rect,
        body_rect: resp.body_rect,
        media_rect: resp.media_rect,
    }
}

fn show_toolbar(
    ui: &mut egui::Ui,
    core: &ForumCore,
    tab_id: TabId,
    route: &ForumRoute,
    sess: &ForumTabSession,
    p: &AppPalette,
    emit: &mut dyn FnMut(ForumMessage),
) {
    Frame::new()
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                if let Some(site_id) = route.site_id() {
                    if scry_egui::toolbar::ui_toolbar_toggle_button(
                        ui,
                        "Index",
                        matches!(route, ForumRoute::SiteIndex { .. }),
                        p,
                    )
                    .clicked()
                    {
                        emit(ForumMessage::OpenLink {
                            tab_id,
                            target: ForumLinkTarget::Route(ForumRoute::SiteIndex {
                                site_id: site_id.to_string(),
                            }),
                            background: false,
                            force_external: false,
                        });
                    }
                    if scry_egui::toolbar::ui_toolbar_toggle_button(
                        ui,
                        "What's New",
                        matches!(route, ForumRoute::WhatsNew { .. }),
                        p,
                    )
                    .clicked()
                    {
                        emit(ForumMessage::OpenLink {
                            tab_id,
                            target: ForumLinkTarget::Route(ForumRoute::WhatsNew {
                                site_id: site_id.to_string(),
                                page: 1,
                            }),
                            background: false,
                            force_external: false,
                        });
                    }
                }

                if route.is_listing() {
                    let mode = sess.effective_listing_view_mode(&core.settings);
                    if scry_egui::toolbar::ui_toolbar_toggle_button(
                        ui,
                        if mode == ListingViewMode::Catalog {
                            "Catalog"
                        } else {
                            "Stream"
                        },
                        mode == ListingViewMode::Catalog,
                        p,
                    )
                    .clicked()
                    {
                        emit(ForumMessage::ToggleListingViewMode(tab_id));
                    }
                }

                if let Some(ref th) = sess.thread {
                    if th.has_prev_page()
                        && scry_egui::toolbar::ui_toolbar_button(ui, "Prev Page", p).clicked()
                    {
                        emit(ForumMessage::LoadPrevPage(tab_id));
                    }
                    scry_egui::toolbar::ui_toolbar_pill(
                        ui,
                        &format!(
                            "Page {}-{} / {}",
                            th.lowest_loaded_page(),
                            th.highest_loaded_page(),
                            th.total_pages
                        ),
                        p,
                    );
                    if th.has_next_page()
                        && scry_egui::toolbar::ui_toolbar_button(
                            ui,
                            if sess.is_loading_more {
                                "Loading..."
                            } else {
                                "Next Page"
                            },
                            p,
                        )
                        .clicked()
                    {
                        emit(ForumMessage::LoadNextPage(tab_id));
                    }
                    if scry_egui::toolbar::ui_toolbar_toggle_button(
                        ui,
                        if sess.is_archived { "Archived" } else { "Archive" },
                        sess.is_archived,
                        p,
                    )
                    .clicked()
                    {
                        emit(ForumMessage::ToggleArchiveThread(tab_id));
                    }
                    if th.total_pages > 1 {
                        let lbl = match sess.archive_all_progress {
                            Some((done, total)) => format!("Archiving {done}/{total}..."),
                            None => "Archive All Pages".to_string(),
                        };
                        if scry_egui::toolbar::ui_toolbar_button(ui, &lbl, p).clicked() {
                            emit(ForumMessage::ArchiveAllPages(tab_id));
                        }
                    }
                }

                ui.separator();
                if !sess.stream.selection.is_empty() {
                    if scry_egui::toolbar::ui_toolbar_button(
                        ui,
                        &format!("Screenshot ({})", sess.stream.selection.len()),
                        p,
                    )
                    .clicked()
                    {
                        emit(ForumMessage::ScreenshotSelected(tab_id));
                    }
                    if scry_egui::toolbar::ui_toolbar_button(ui, "Clear", p).clicked() {
                        emit(ForumMessage::ClearSelection(tab_id));
                    }
                }
                if scry_egui::toolbar::ui_toolbar_button(
                    ui,
                    if sess.is_loading {
                        "Loading..."
                    } else {
                        "Refresh"
                    },
                    p,
                )
                .clicked()
                {
                    emit(ForumMessage::RefreshTab(tab_id));
                }
            });
        });
}

impl PluginView<ForumCore> for ForumEguiView {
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
        core: &ForumCore,
        tab_id: TabId,
        route: &ForumRoute,
        snap: PluginSnapshot<'_, ForumRoute, ForumTabSession, scry_runtime::MediaStore>,
        ctx: &EguiViewContext<'_>,
        emit: &mut dyn FnMut(ForumMessage),
    ) {
        let p = ctx.palette;
        let Some(sess) = snap.tab(tab_id) else {
            ui.label(RichText::new("Loading forum...").color(p.text_muted));
            return;
        };

        let active_route = if matches!(route, ForumRoute::ProbeUrl { .. }) {
            &sess.route
        } else {
            route
        };
        show_toolbar(ui, core, tab_id, active_route, sess, &p, emit);

        let font_scale = scry_core::post_font_scale(ctx.post_font_size);

        if let Some(ref rec) = sess.auth_recovery {
            let active_src = core.cookies.cookie_import_source();
            let src_opts = core.cookies.available_import_sources();
            let resp = scry_egui::AuthRecoveryBanner::new(rec, &p)
                .id_salt(("forum_egui_recovery", tab_id))
                .font_scale(font_scale)
                .import_source(&active_src, &src_opts)
                .show(ui);
            if let Some(action) = resp.action {
                emit(ForumMessage::AuthRecoveryAction { tab_id, action });
            }
        } else if let Some(ref err) = sess.error {
            ui.label(RichText::new(format!("Error: {err}")).color(p.danger));
        }

        let vp_rect = ui.available_rect_before_wrap();
        let vp_w = vp_rect.width().max(320.0);
        let vp_h = vp_rect.height().max(240.0);
        let stream_avail_w = (vp_w - 32.0).max(240.0);
        let has_load_more = active_route.is_listing() && sess.has_more_listing();
        let state_hash = Self::compute_state_hash(
            core,
            active_route,
            sess,
            ctx.timestamp_display_mode,
            has_load_more,
        );
        let layout_settings = core
            .settings
            .effective_card_layout(core.global_card_layout);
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
        let is_private = snap.is_tab_private(tab_id);
        let tab_cache = self.ensure_tab_mut(tab_id, is_private);
        let (last_y, last_vp_h) = tab_cache
            .last_viewport
            .unwrap_or((sess.stream.scroll_y, sess.stream.viewport_height));

        let matched_set = sess.search_matched_set();

        // CatalogGrid mode for listings
        if active_route.is_listing()
            && sess.effective_listing_view_mode(&core.settings) == ListingViewMode::Catalog
        {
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
            let metrics = scry_core::compute_catalog_card_metrics(font_scale);
            let layout_mode = layout_settings.gallery_layout_mode;
            let pad_i8 = scry_core::GRID_VIEWPORT_PADDING.round() as i8;
            let mut cols_seen = 1usize;
            let mut events = Vec::new();
            let surf = tab_cache.catalog_scroll.show_viewport(
                ui,
                ("forum_egui_catalog", tab_id),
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
                                        "Load Next Page".to_string()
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
                    emit(ForumMessage::LoadNextPage(tab_id));
                } else if let Some(r) = routes.get(ev.index) {
                    emit(ForumMessage::OpenLink {
                        tab_id,
                        target: ForumLinkTarget::Route(r.clone()),
                        background: ev.kind
                            == scry_egui::catalog::CatalogTileClickKind::Background,
                        force_external: false,
                    });
                }
            }
            let new_y = surf.scroll_y;
            if (new_y - last_y).abs() > 1.0 || (vp_h - last_vp_h).abs() > 1.0 {
                tab_cache.last_viewport = Some((new_y, vp_h));
                emit(ForumMessage::CatalogScrolled {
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

        if sess.thread.is_some() {
            let roots = sess.project_thread_tree(
                &core.settings,
                core.global_card_layout,
                ctx.timestamp_display_mode,
            );
            if roots.is_empty() && !sess.is_loading {
                ui.add_space(16.0);
                ui.label(
                    RichText::new("No posts loaded yet. Click Refresh to fetch.")
                        .color(p.text_muted),
                );
                return;
            }
            let max_visual_depth = core.settings.max_nested_indent_depth;
            let has_next_thread_page = sess.thread.as_ref().is_some_and(|t| t.has_next_page());
            let total_items = roots.len() + usize::from(has_next_thread_page);
            let pos = roots
                .partition_point(|r| r.card_idx <= sess.stream.focused_idx)
                .saturating_sub(1);
            vstate.stream.focused_idx = pos.min(total_items.saturating_sub(1));

            vstate.show_virtual_cards_estimated(
                ui,
                ("forum_egui_stream", tab_id),
                filter_key,
                state_hash,
                total_items,
                |idx| roots.get(idx).map_or(LOAD_MORE_ITEM_KEY, |n| n.item_key),
                |_idx, _| 120.0,
                16.0,
                16.0,
                8.0,
                &p,
                |ui, idx| {
                    if let Some(node) = roots.get(idx) {
                        let rects = render_egui_forum_nested_node(
                            ui,
                            node,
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
                            emit,
                        );
                        (node.item_key, rects)
                    } else {
                        let resp = ui.button(if sess.is_loading_more {
                            "Loading next page..."
                        } else {
                            "Load Next Page"
                        });
                        if resp.clicked() {
                            emit(ForumMessage::LoadNextPage(tab_id));
                        }
                        (
                            LOAD_MORE_ITEM_KEY,
                            CardSlotRects {
                                card_rect: resp.rect,
                                body_rect: resp.rect,
                                media_rect: None,
                            },
                        )
                    }
                },
            );
        } else {
            let cards = sess.project_cards(
                &core.settings,
                core.global_card_layout,
                ctx.timestamp_display_mode,
            );
            if cards.is_empty() && !sess.is_loading {
                ui.add_space(16.0);
                ui.label(
                    RichText::new("No forum items loaded yet. Click Refresh to fetch.")
                        .color(p.text_muted),
                );
                return;
            }
            let total_items = cards.len() + usize::from(has_load_more);
            vstate.stream.focused_idx = sess.stream.focused_idx.min(total_items.saturating_sub(1));

            vstate.show_virtual_cards_estimated(
                ui,
                ("forum_egui_stream", tab_id),
                filter_key,
                state_hash,
                total_items,
                |idx| cards.get(idx).map_or(LOAD_MORE_ITEM_KEY, |(k, _)| *k),
                |_idx, _| 100.0,
                16.0,
                16.0,
                8.0,
                &p,
                |ui, idx| {
                    if let Some((key, spec)) = cards.get(idx) {
                        let is_focused = sess.stream.focused_idx == idx;
                        let is_selected = sess.stream.selection.contains(*key);
                        let is_matched = matched_set.contains(key);
                        let rects = render_egui_forum_card(
                            ui,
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
                            emit,
                        );
                        (*key, rects)
                    } else {
                        let resp = ui.button(if sess.is_loading_more {
                            "Loading next page..."
                        } else {
                            "Load Next Page"
                        });
                        if resp.clicked() {
                            emit(ForumMessage::LoadNextPage(tab_id));
                        }
                        (
                            LOAD_MORE_ITEM_KEY,
                            CardSlotRects {
                                card_rect: resp.rect,
                                body_rect: resp.rect,
                                media_rect: None,
                            },
                        )
                    }
                },
            );
        }

        let new_y = vstate.stream.scroll_y;
        if (new_y - last_y).abs() > 1.0 || (vp_h - last_vp_h).abs() > 1.0 {
            tab_cache.last_viewport = Some((new_y, vp_h));
            emit(ForumMessage::StreamScrolled {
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
                .downcast_ref::<ForumScreenshotJob>()
                .ok_or_else(|| "Invalid ForumScreenshotJob payload".to_string())?;
            render_forum_screenshot_job(job)
        }))
    }
}

/// Renders a [`ForumScreenshotJob`] to a chrome-free offscreen PNG via `egui` offscreen renderer.
pub fn render_forum_screenshot_job(
    job: &ForumScreenshotJob,
) -> Result<RenderedScreenshot, String> {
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
    let keyed: Vec<(u64, ForumCardSpec)> = job
        .captured_cards
        .iter()
        .cloned()
        .map(|s| (s.stream_key, s))
        .collect();
    let roots = build_forum_nested_tree(keyed);
    let max_visual_depth = job.settings.max_nested_indent_depth;

    render_egui_offscreen_with_options(&opts, empty_private, |ui| {
        Frame::NONE
            .fill(p.bg_base)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let mut noop = |_msg: ForumMessage| {};
                    for node in &roots {
                        let _ = render_egui_forum_nested_node(
                            ui,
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
                            &mut noop,
                        );
                    }
                });
            });
    })
}
