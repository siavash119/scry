//! `egui` `0.38` [`PluginView<HnCore>`] implementation (`HnEguiView`).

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
    HnCardSpec, HnCardTone, HnNestedCardNode, NESTED_CARD_PADDING, ROOT_CARD_PADDING,
    build_hn_nested_tree, resolve_hn_nested_tree_widths,
};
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
        sess.flat_expanded_replies_hash().hash(&mut h);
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

fn egui_hn_tight_width(
    ctx: &egui::Context,
    spec: &HnCardSpec,
    padding: CardPadding,
    avail_w: f32,
    font_scale: f32,
    for_screenshot: bool,
) -> f32 {
    let u_spec = spec.to_universal_card_spec(font_scale, padding, for_screenshot);
    compute_egui_card_width(ctx, &u_spec, avail_w.max(160.0), spec.max_width_px as f32)
}

fn egui_hn_card_outer_width(
    ctx: &egui::Context,
    spec: &HnCardSpec,
    padding: CardPadding,
    avail_w: f32,
    font_scale: f32,
    for_screenshot: bool,
) -> f32 {
    let own_tight_w = if spec.width_mode == CardWidthMode::Tight {
        egui_hn_tight_width(ctx, spec, padding, avail_w, font_scale, for_screenshot)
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

fn resolve_egui_hn_nested_widths(
    ctx: &egui::Context,
    root: &HnNestedCardNode,
    stream_avail_w: f32,
    max_visual_depth: u16,
    font_scale: f32,
    for_screenshot: bool,
) -> NestedCardWidthTree {
    let root_rail_overhead =
        nested_card_rail_overhead(ROOT_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    let nested_rail_overhead =
        nested_card_rail_overhead(NESTED_CARD_PADDING, NESTED_CARD_RAIL_INDENT_PX);
    resolve_hn_nested_tree_widths(
        root,
        stream_avail_w,
        max_visual_depth,
        root_rail_overhead,
        nested_rail_overhead,
        &|spec, pad, avail| egui_hn_tight_width(ctx, spec, pad, avail, font_scale, for_screenshot),
    )
}

#[allow(clippy::too_many_arguments)]
fn show_egui_hn_card_contents(
    ui: &mut egui::Ui,
    spec: &HnCardSpec,
    tab_id: TabId,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&scry_core::HintModeState>,
    emit: &mut dyn FnMut(HnMessage),
) {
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
                        background: ui.input(|i| i.modifiers.command || i.modifiers.alt),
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
                        emit(HnMessage::OpenLink {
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
                if let Some(ref target) = pill.link
                    && !for_screenshot
                {
                    if ui.add(egui::Label::new(rt).sense(egui::Sense::click())).clicked() {
                        emit(HnMessage::OpenLink {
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
) -> CardSlotRects {
    let outer_w = egui_hn_card_outer_width(
        ui.ctx(),
        spec,
        ROOT_CARD_PADDING,
        stream_avail_w,
        font_scale,
        for_screenshot,
    );
    let pending: RefCell<Vec<HnMessage>> = RefCell::new(Vec::new());
    let pending_ref = &pending;
    let mut card = UniversalCard::new(card_idx, p)
        .outer_width(Some(outer_w))
        .padding(ROOT_CARD_PADDING)
        .font_scale(font_scale)
        .focused(is_focused)
        .for_screenshot(for_screenshot);
    if is_selected && !for_screenshot {
        card = card.semantic_border(Some((p.accent, 2.0)));
    }
    let resp = card
        .body(|ui| {
            let mut push_msg = |m: HnMessage| {
                if let Ok(mut q) = pending_ref.try_borrow_mut() {
                    q.push(m);
                }
            };
            show_egui_hn_card_contents(
                ui,
                spec,
                tab_id,
                font_scale,
                for_screenshot,
                p,
                hint_mode,
                &mut push_msg,
            );
        })
        .show(ui);

    for m in pending.into_inner() {
        emit(m);
    }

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

    CardSlotRects {
        card_rect: resp.card_rect,
        body_rect: resp.body_rect,
        media_rect: resp.media_rect,
    }
}

#[allow(clippy::too_many_arguments)]
fn render_egui_hn_nested_node(
    ui: &mut egui::Ui,
    node: &HnNestedCardNode,
    width_tree: Option<&NestedCardWidthTree>,
    tab_id: TabId,
    focused_idx: Option<usize>,
    selected_keys: Option<&scry_core::StreamSelection>,
    visual_depth: u16,
    max_visual_depth: u16,
    avail_width: f32,
    font_scale: f32,
    for_screenshot: bool,
    p: &AppPalette,
    hint_mode: Option<&scry_core::HintModeState>,
    emit: &mut dyn FnMut(HnMessage),
) -> CardSlotRects {
    let avail_w = avail_width.max(MIN_NESTED_CARD_WIDTH_PX);
    let computed_tree = if width_tree.is_none() {
        Some(resolve_egui_hn_nested_widths(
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
            egui_hn_card_outer_width(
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

    let pending: RefCell<Vec<HnMessage>> = RefCell::new(Vec::new());
    let pending_ref = &pending;
    let mut card = UniversalCard::new(node.card_idx, p)
        .outer_width(Some(outer_w))
        .padding(padding)
        .font_scale(font_scale)
        .focused(is_focused)
        .for_screenshot(for_screenshot);
    if let Some(bg) = bg_override {
        card = card.background_override(Some(bg));
    }
    if let Some(border) = semantic_border {
        card = card.semantic_border(Some(border));
    }
    card = card.body(|ui| {
        let mut push_msg = |m: HnMessage| {
            if let Ok(mut q) = pending_ref.try_borrow_mut() {
                q.push(m);
            }
        };
        show_egui_hn_card_contents(
            ui,
            &node.spec,
            tab_id,
            font_scale,
            for_screenshot,
            p,
            hint_mode,
            &mut push_msg,
        );
    });

    if !node.children.is_empty() && can_indent_children {
        let children = &node.children;
        let child_avail = child_nested_avail_width(avail_w, rail_overhead);
        card = card.extra_children(move |ui| {
            let mut push_msg = |m: HnMessage| {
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
                    render_egui_hn_nested_node(
                        ui,
                        child,
                        child_wt,
                        tab_id,
                        focused_idx,
                        selected_keys,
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
        emit(HnMessage::FocusCard {
            tab_id,
            index: node.card_idx,
        });
    }

    if !node.children.is_empty() && !can_indent_children {
        for child in &node.children {
            ui.add_space(6.0);
            let _ = render_egui_hn_nested_node(
                ui,
                child,
                None,
                tab_id,
                focused_idx,
                selected_keys,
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

        if let Some(ref err) = sess.error {
            ui.label(RichText::new(format!("Error: {err}")).color(p.danger));
        }

        if sess.thread.is_some() {
            let (root_story, roots) = sess.project_thread_tree(
                &core.settings,
                core.global_card_layout,
                ctx.timestamp_display_mode,
            );
            let has_root_story = usize::from(root_story.is_some());
            let total_items = has_root_story + roots.len();
            if total_items == 0 && !sess.is_loading {
                ui.add_space(16.0);
                ui.label(
                    RichText::new("No Hacker News items loaded yet. Click Refresh to fetch.")
                        .color(p.text_muted),
                );
                return;
            }
            let max_visual_depth = core.settings.max_comment_indent_depth;
            let focused_idx = sess.stream.focused_idx;
            vstate.stream.focused_idx = if has_root_story == 1 && focused_idx == 0 {
                0
            } else if !roots.is_empty() {
                let pos = roots
                    .partition_point(|r| r.card_idx <= focused_idx)
                    .saturating_sub(1);
                (has_root_story + pos).min(total_items.saturating_sub(1))
            } else {
                0
            };

            vstate.show_virtual_cards_estimated(
                ui,
                ("hn_egui_stream", tab_id),
                filter_key,
                state_hash,
                total_items,
                |idx| {
                    if has_root_story == 1 && idx == 0 {
                        root_story.as_ref().map_or(0, |(_, s)| s.stream_key)
                    } else {
                        roots[idx - has_root_story].item_key
                    }
                },
                |_idx, _| 110.0,
                16.0,
                16.0,
                8.0,
                &p,
                |ui, idx| {
                    if has_root_story == 1 && idx == 0 {
                        if let Some((card_idx, ref spec)) = root_story {
                            let is_focused = sess.stream.focused_idx == card_idx;
                            let is_selected = sess.stream.selection.contains(spec.stream_key);
                            let rects = render_egui_hn_card(
                                ui,
                                spec,
                                tab_id,
                                card_idx,
                                is_focused,
                                is_selected,
                                stream_avail_w,
                                font_scale,
                                false,
                                &p,
                                ctx.hint_mode,
                                emit,
                            );
                            (spec.stream_key, rects)
                        } else {
                            let r = ui.min_rect();
                            (
                                0,
                                CardSlotRects {
                                    card_rect: r,
                                    body_rect: r,
                                    media_rect: None,
                                },
                            )
                        }
                    } else {
                        let node = &roots[idx - has_root_story];
                        let rects = render_egui_hn_nested_node(
                            ui,
                            node,
                            None,
                            tab_id,
                            Some(sess.stream.focused_idx),
                            Some(&sess.stream.selection),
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
                |idx| cards.get(idx).map_or(LOAD_MORE_ITEM_KEY, |(k, _)| *k),
                |_idx, _| 110.0,
                16.0,
                16.0,
                8.0,
                &p,
                |ui, idx| {
                    if let Some((key, spec)) = cards.get(idx) {
                        let is_focused = sess.stream.focused_idx == idx;
                        let is_selected = sess.stream.selection.contains(*key);
                        let rects = render_egui_hn_card(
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
                        (*key, rects)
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
        }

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
    let keyed_cards: Vec<(u64, HnCardSpec)> = job
        .captured_cards
        .iter()
        .cloned()
        .map(|s| (s.stream_key, s))
        .collect();
    let (root_story, roots) = build_hn_nested_tree(keyed_cards);
    let max_visual_depth = job.settings.max_comment_indent_depth;

    render_egui_offscreen_with_options(&opts, empty_private, |ui| {
        Frame::NONE
            .fill(p.bg_base)
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    let mut noop = |_msg: HnMessage| {};
                    if let Some((idx, ref spec)) = root_story {
                        let _ = render_egui_hn_card(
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
                    for node in &roots {
                        let _ = render_egui_hn_nested_node(
                            ui,
                            node,
                            None,
                            job.tab_id,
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
