//! Built-in `Blank`, `Container` (`FolderOverview` / `UnifiedFeed` / `PluginMerged`), Dormant
//! Plugin, and Unclaimed URL views for `scry-egui`.

use std::hash::{Hash, Hasher};

use scry_core::{
    ContainerViewMode, FeedItem, TabId, TabModifyOp, UniversalCardSpec,
    VIRTUAL_STREAM_CARD_SPACING, compute_universal_card_geometry, is_within_geometry_lookahead,
};
use scry_runtime::{
    ContainerSurfaceViewModel, CrossUrlMode, CrossUrlRequest, FolderOverviewChildModel,
    RuntimeWindowId, ScrollAlignMode, ScrollOp, ScrollSlot, ShellAction, collect_view_descendants,
    matching_feed_item_indices,
};
use egui::{Align, CornerRadius, Frame, Id, Layout, Margin, RichText, ScrollArea, Stroke};

use crate::plugin::EguiViewContext;
use crate::shell::BrowserShell;
use crate::theme::{AppPalette, EguiTextMeasurer};
use crate::virtual_stream::{
    CardSlotRects, MiddleClickAutoScroll, compute_egui_stream_geometry_key,
};

/// Per-container scroll offset and middle-click auto-scroll state for `FolderOverview`.
#[derive(Debug, Clone, Default)]
pub struct FolderOverviewState {
    pub scroll_y: f32,
    pub autoscroll: MiddleClickAutoScroll,
}

/// Stable outer card [`egui::Id`] for item `index` inside a `Container`'s `UnifiedFeed`.
pub fn unified_feed_card_id(container_id: TabId, index: usize) -> Id {
    Id::unique(("scry_unified_feed_card", container_id, index))
}

pub fn ui_blank_tab(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    is_private: bool,
    palette: &AppPalette,
) {
    let p = *palette;
    let model = shell.core.blank_tab_view_model(is_private);

    let mut focus_url = false;
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.28).max(20.0));
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_color))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(36, 28))
            .show(ui, |ui| {
                ui.set_max_width(480.0);
                ui.vertical_centered(|ui| {
                    if model.is_private {
                        let galley = ui.painter().layout_no_wrap(
                            model.heading.to_string(),
                            egui::FontId::proportional(22.0),
                            p.text_primary,
                        );
                        let row_w = 20.0 + 6.0 + galley.size().x;
                        let row_h = galley.size().y.max(22.0);
                        ui.allocate_ui_with_layout(
                            egui::vec2(row_w, row_h),
                            Layout::left_to_right(Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                crate::icons::egui_icon(
                                    ui,
                                    scry_core::IconId::Mask,
                                    20.0,
                                    p.text_primary,
                                );
                                ui.label(
                                    RichText::new(model.heading)
                                        .size(22.0)
                                        .color(p.text_primary),
                                );
                            },
                        );
                    } else {
                        ui.label(
                            RichText::new(model.heading)
                                .size(22.0)
                                .color(p.text_primary),
                        );
                    }
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&model.subtitle)
                            .size(13.0)
                            .color(p.text_secondary),
                    );
                    ui.add_space(12.0);
                    if ui.button(model.open_url_label).clicked() {
                        focus_url = true;
                    }
                });
            });
    });

    if focus_url {
        let fx = shell.core.workspace_mut().ensure_sidebar_visible(wid);
        shell.commit(fx);
        shell.core.window_chrome_mut(wid).pending_focus_url = true;
    }
}

pub fn ui_dormant_plugin_tab(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    plugin_id: &str,
    tab_title: &str,
    palette: &AppPalette,
) {
    let p = *palette;
    let model = shell.core.dormant_plugin_view_model(plugin_id, tab_title);
    let mut enable_clicked = false;
    let mut manage_clicked = false;

    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.25).max(20.0));
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_color))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(36, 28))
            .show(ui, |ui| {
                ui.set_max_width(540.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(model.heading)
                            .size(20.0)
                            .color(p.accent_orange),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&model.headline)
                            .size(15.0)
                            .color(p.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&model.subtitle)
                            .size(13.0)
                            .color(p.text_secondary),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button(model.enable_label).clicked() {
                            enable_clicked = true;
                        }
                        if ui.button(model.manage_label).clicked() {
                            manage_clicked = true;
                        }
                    });
                });
            });
    });

    if enable_clicked {
        let out = shell
            .core
            .settings_mut()
            .set_plugin_enabled(&model.plugin_id, true);
        let fx = shell.core.apply_settings_outcome(out);
        shell.apply_host_effects(fx);
    } else if manage_clicked {
        shell.open_settings(Some(model.manage_section));
    }
}

pub fn ui_unclaimed_url_tab(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    url: &str,
    palette: &AppPalette,
) {
    let p = *palette;
    let model = shell.core.unclaimed_url_view_model(url);

    let mut open_fallback = false;
    let mut open_privacy = false;
    let mut open_plugins = false;

    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() * 0.25).max(20.0));
        Frame::NONE
            .fill(p.bg_surface)
            .stroke(Stroke::new(1.0, p.border_color))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(36, 28))
            .show(ui, |ui| {
                ui.set_max_width(580.0);
                ui.vertical_centered(|ui| {
                    ui.horizontal(|ui| {
                        let text_w = ui
                            .fonts_mut(|f| {
                                f.layout_no_wrap(
                                    model.heading.to_string(),
                                    egui::FontId::proportional(20.0),
                                    p.text_primary,
                                )
                            })
                            .size()
                            .x;
                        let total_w = 18.0 + 8.0 + text_w;
                        let pad = ((ui.available_width() - total_w) * 0.5).max(0.0);
                        if pad > 0.0 {
                            ui.add_space(pad);
                        }
                        crate::icons::egui_icon(ui, scry_core::IconId::Globe, 18.0, p.text_primary);
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(model.heading)
                                .size(20.0)
                                .color(p.text_primary),
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(&model.headline)
                            .size(14.0)
                            .color(p.text_secondary),
                    );
                    ui.add_space(4.0);
                    ui.label(RichText::new(model.hint).size(12.0).color(p.text_muted));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if model.has_explicit_fallback
                            && ui.button(model.open_fallback_label).clicked()
                        {
                            open_fallback = true;
                        }
                        if ui.button(model.configure_fallback_label).clicked() {
                            open_privacy = true;
                        }
                        if model.show_manage_plugins && ui.button(model.manage_plugins_label).clicked()
                        {
                            open_plugins = true;
                        }
                    });
                });
            });
    });

    if open_fallback {
        let _ = shell.dispatch_shell(ShellAction::CrossUrl(CrossUrlRequest {
            source_tab: None,
            url: model.url,
            mode: CrossUrlMode::ForceExternal,
        }));
    } else if open_privacy {
        shell.open_settings(Some(model.privacy_section));
    } else if open_plugins {
        shell.open_settings(Some(model.plugins_section));
    }
}

pub fn ui_container_tab(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    container_id: TabId,
    view_ctx: &EguiViewContext<'_>,
) {
    let p = view_ctx.palette;
    let Some(surface_vm) = shell.core.container_surface_view_model(wid, container_id) else {
        return;
    };

    // Container View Mode Switcher Bar
    let mut new_mode: Option<ContainerViewMode> = None;
    Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            let sz = crate::ui_chrome_font_sizes(ui);
            let (ctrl_pt, small_pt) = (sz.control, sz.small);
            ui.horizontal(|ui| {
                ui.label(RichText::new("View:").size(ctrl_pt).color(p.text_muted));
                for btn in &surface_vm.mode_bar.buttons {
                    if mode_button(ui, btn.label, btn.is_selected, &p) {
                        new_mode = Some(btn.mode);
                    }
                }
                if let Some(ref note) = surface_vm.mode_bar.unprojected_note {
                    ui.label(RichText::new(note).size(small_pt).color(p.text_muted));
                }
            });
        });

    if let Some(mode) = new_mode {
        let _ = shell.dispatch_shell(ShellAction::SetContainerViewMode {
            container_id,
            mode,
        });
        return;
    }

    match surface_vm.mode_bar.resolved_mode {
        ContainerViewMode::PluginMerged => {
            if let Some(pid) = surface_vm.merge_plugin_id {
                let mut out_msgs = Vec::new();
                let rendered = {
                    let core_ref = &shell.core;
                    let views_mut = &mut shell.views;
                    if let Some(win) = core_ref.workspace().window(wid) {
                        let mut desc = Vec::new();
                        collect_view_descendants(win.tab_tree(), container_id, &mut desc);
                        views_mut.ui_plugin_container(
                            ui,
                            core_ref.router(),
                            core_ref.workspace(),
                            core_ref.media_store(),
                            pid,
                            container_id,
                            &desc,
                            view_ctx,
                            &mut out_msgs,
                        )
                    } else {
                        false
                    }
                };
                let had_out_msgs = !out_msgs.is_empty();
                for rmsg in out_msgs {
                    let _ = shell.dispatch_shell(ShellAction::PluginMessage(rmsg));
                }
                if had_out_msgs {
                    ui.ctx().request_repaint();
                }
                if rendered {
                    return;
                }
            }
            let child_rows = shell.core.folder_overview_rows(wid, container_id);
            render_folder_overview(
                shell,
                ui,
                wid,
                container_id,
                view_ctx.is_private,
                &surface_vm.folder_title,
                &child_rows,
                &p,
            );
        }
        ContainerViewMode::UnifiedFeed => {
            render_unified_feed(shell, ui, wid, container_id, &surface_vm, view_ctx);
        }
        ContainerViewMode::FolderOverview | ContainerViewMode::Auto => {
            let child_rows = shell.core.folder_overview_rows(wid, container_id);
            render_folder_overview(
                shell,
                ui,
                wid,
                container_id,
                view_ctx.is_private,
                &surface_vm.folder_title,
                &child_rows,
                &p,
            );
        }
    }
}

pub use scry_runtime::resolve_container_view_mode;

use scry_runtime::{
    UnifiedFeedCardAction, UnifiedFeedStreamCardCtx, project_unified_feed_card_spec,
    project_unified_feed_stream_card_live, unified_feed_est_inner_width, unified_feed_state_hash,
    unified_feed_tile_sub_key as uf_tile_sub_key,
};

fn build_feed_item_card_spec<'a>(
    item: &'a FeedItem,
    stub_reason: Option<&'a str>,
    is_matched: bool,
    uf_stream: &scry_core::VirtualStream<u8>,
    media_store: &scry_runtime::MediaStore,
    _est_inner_w: f32,
    max_exp_h: f32,
) -> UniversalCardSpec<'a> {
    project_unified_feed_card_spec(
        item,
        stub_reason,
        is_matched,
        uf_stream,
        Some(media_store),
        max_exp_h,
    )
}

struct UnifiedFeedCardRenderContext<'a> {
    container_id: TabId,
    is_private: bool,
    stream: &'a scry_core::VirtualStream<u8>,
    media_store: &'a scry_runtime::MediaStore,
    palette: AppPalette,
    card_width_mode: scry_core::CardWidthMode,
    max_card_width: f32,
    post_font_scale: f32,
    max_exp_h: f32,
    timestamp_display_mode: scry_core::TimestampDisplayMode,
    image_scaling_mode: scry_core::ImageScalingMode,
    highlight_matcher: Option<&'a scry_runtime::CompiledTextMatcher>,
    hint_mode: Option<&'a scry_core::HintModeState>,
    for_screenshot: bool,
}

struct UnifiedFeedCardOutcome {
    slot_rects: CardSlotRects,
    media_rects: Vec<(usize, egui::Rect)>,
    focus_child_tab: Option<TabId>,
    open_url: Option<(TabId, String, CrossUrlMode)>,
    clicked_focus_idx: Option<(usize, Option<u8>)>,
    toggled_selection_key: Option<u64>,
    toggled_stub_key: Option<(usize, u64)>,
    media_toggle_item: Option<(usize, u64, u8)>,
    media_zoom_item: Option<(usize, u64, u8)>,
    media_reveal_item: Option<(u64, u8)>,
    play_external_media: Option<(String, bool)>,
}

impl Default for UnifiedFeedCardOutcome {
    fn default() -> Self {
        Self {
            slot_rects: CardSlotRects {
                card_rect: egui::Rect::NOTHING,
                body_rect: egui::Rect::NOTHING,
                media_rect: None,
            },
            media_rects: Vec::new(),
            focus_child_tab: None,
            open_url: None,
            clicked_focus_idx: None,
            toggled_selection_key: None,
            toggled_stub_key: None,
            media_toggle_item: None,
            media_zoom_item: None,
            media_reveal_item: None,
            play_external_media: None,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_unified_feed_card(
    ui: &mut egui::Ui,
    ctx: &UnifiedFeedCardRenderContext<'_>,
    idx: usize,
    item: &FeedItem,
    is_focused: bool,
    is_matched: bool,
    stub_reason: Option<&str>,
) -> UnifiedFeedCardOutcome {
    let mut out = UnifiedFeedCardOutcome::default();
    let for_screenshot = ctx.for_screenshot;
    let item_key = item.stable_u64_key();

    let spec = project_unified_feed_stream_card_live(
        item,
        &UnifiedFeedStreamCardCtx {
            stub_reason,
            stream: ctx.stream,
            card_width_mode: ctx.card_width_mode,
            max_card_width: ctx.max_card_width,
            max_expanded_height: ctx.max_exp_h,
            timestamp_mode: ctx.timestamp_display_mode,
            is_focused,
            is_matched,
            highlight_matcher: ctx.highlight_matcher,
            for_screenshot,
        },
    );

    let overrides = crate::standard_view::StandardEguiCardOverrides {
        card_id: (!for_screenshot).then(|| unified_feed_card_id(ctx.container_id, idx)),
        media_tab_id: Some((!for_screenshot && ctx.is_private).then_some(ctx.container_id)),
    };
    let mut actions: Vec<UnifiedFeedCardAction> = Vec::new();
    let card_out = crate::standard_view::render_egui_standard_standalone_card(
        ui,
        &spec,
        idx,
        "uf",
        ctx.container_id,
        ui.available_width(),
        0.0,
        ctx.post_font_scale,
        for_screenshot,
        &ctx.palette,
        ctx.hint_mode,
        Some(ctx.media_store),
        ctx.image_scaling_mode,
        &overrides,
        &mut |act| actions.push(act),
    );

    out.slot_rects = card_out.slot_rects;
    out.media_rects = card_out.media_rects;

    if !for_screenshot {
        for act in actions {
            match act {
                UnifiedFeedCardAction::FocusCard => {
                    if out.clicked_focus_idx.is_none() {
                        out.clicked_focus_idx = Some((idx, None));
                    }
                }
                UnifiedFeedCardAction::FocusMediaTile { tile_idx } => {
                    out.clicked_focus_idx = Some((idx, Some(tile_idx)));
                }
                UnifiedFeedCardAction::OpenUrl { background } => {
                    out.open_url = Some((
                        item.source_tab_id,
                        item.target_url.clone(),
                        if background {
                            CrossUrlMode::OpenChildBackground
                        } else {
                            CrossUrlMode::OpenChild
                        },
                    ));
                }
                UnifiedFeedCardAction::FocusSourceTab(tid) => {
                    out.focus_child_tab = Some(tid);
                }
                UnifiedFeedCardAction::ToggleSelect => {
                    out.toggled_selection_key = Some(item_key);
                }
                UnifiedFeedCardAction::ToggleStub => {
                    out.toggled_stub_key = Some((idx, item_key));
                }
                UnifiedFeedCardAction::OpenQuotedUrl(url) => {
                    out.open_url = Some((item.source_tab_id, url, CrossUrlMode::OpenChild));
                }
                UnifiedFeedCardAction::ActivateMedia {
                    tile_idx,
                    external: Some((target, is_file)),
                } => {
                    let _ = tile_idx;
                    out.play_external_media = Some((target, is_file));
                }
                UnifiedFeedCardAction::ActivateMedia {
                    tile_idx,
                    external: None,
                } => {
                    out.media_toggle_item = Some((idx, item_key, tile_idx));
                }
                UnifiedFeedCardAction::ZoomMedia { tile_idx } => {
                    out.media_zoom_item = Some((idx, item_key, tile_idx));
                }
                UnifiedFeedCardAction::RevealSensitiveMedia { tile_idx } => {
                    out.media_reveal_item = Some((item_key, tile_idx));
                }
            }
        }
    }

    out
}

fn render_unified_feed(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    container_id: TabId,
    surface_vm: &ContainerSurfaceViewModel,
    view_ctx: &EguiViewContext<'_>,
) {
    let folder_title = surface_vm.folder_title.as_str();
    let feed_items = surface_vm.feed_items.as_slice();
    let collapsed_stub_reasons = &surface_vm.collapsed_stub_reasons;
    let newest_first = surface_vm.newest_first;
    let media_only = surface_vm.media_only;
    let selected_count = surface_vm.selected_count;
    let selected_only = surface_vm.selected_only;
    let card_width_mode = surface_vm.card_width_mode;
    let max_card_width = surface_vm.max_card_width;
    let child_tab_count = surface_vm.child_tab_count;

    let p = view_ctx.palette;
    let is_private = view_ctx.is_private;
    let timestamp_display_mode = view_ctx.timestamp_display_mode;
    let body_pt = crate::theme::ui_chrome_font_sizes(ui).body;
    let ui_font_scale = body_pt / 13.0;
    let post_font_scale = scry_core::post_font_scale(view_ctx.post_font_size);

    // Container Feed Toolbar (projected via toolkit-free `ToolbarSpec`)
    #[derive(Clone)]
    enum UnifiedFeedToolbarMsg {
        Refresh,
        ToggleMediaOnly,
        ToggleSelectedOnly,
        ClearSelection,
        ToggleSort,
        FilterChanged(String),
        AddChildTab,
    }
    let title_str = if child_tab_count > 0 {
        format!("{folder_title} ({child_tab_count} tabs)")
    } else {
        folder_title.to_string()
    };
    let sort_label = if newest_first {
        "Sort: Newest"
    } else {
        "Sort: Oldest"
    };
    let focus_filter = if shell.pending_focus_unified_feed_filter == Some(container_id) {
        shell.pending_focus_unified_feed_filter = None;
        true
    } else {
        false
    };
    let refresh_wave = shell.core.unified_feed_refresh_wave(container_id);
    let mut toolbar_spec = scry_core::ToolbarSpec::new()
        .title_with_icon(scry_core::IconId::Folder, title_str)
        .push_pill(format!("{} items", feed_items.len()))
        .push_refresh(refresh_wave, UnifiedFeedToolbarMsg::Refresh)
        .push_right_toggle(
            Some(scry_core::IconId::Image),
            "Media Only",
            media_only,
            None,
            UnifiedFeedToolbarMsg::ToggleMediaOnly,
        );
    if selected_count > 0 || selected_only {
        toolbar_spec = toolbar_spec
            .push_right_toggle(
                Some(scry_core::IconId::Check),
                format!("Selected ({selected_count})"),
                selected_only,
                None,
                UnifiedFeedToolbarMsg::ToggleSelectedOnly,
            )
            .push_right_button(
                Some(scry_core::IconId::Xmark),
                "Clear",
                UnifiedFeedToolbarMsg::ClearSelection,
            );
    }
    toolbar_spec = toolbar_spec
        .push_right_toggle(
            None,
            sort_label,
            false,
            Some(92.0),
            UnifiedFeedToolbarMsg::ToggleSort,
        )
        .push_right_filter_with_focus(
            Some(container_id),
            "Filter (/regex/i)…",
            surface_vm.filter_query.clone(),
            focus_filter,
            UnifiedFeedToolbarMsg::FilterChanged,
        )
        .push_right_button(None, "+ New Child Tab", UnifiedFeedToolbarMsg::AddChildTab);

    if let Some(msg) =
        crate::toolbar::ui_toolbar_spec(ui, ("scry_uf_toolbar", container_id), &toolbar_spec, &p)
            .into_iter()
            .next()
    {
        match msg {
            UnifiedFeedToolbarMsg::FilterChanged(new_filter) => {
                let _ = shell.dispatch_shell(ShellAction::SetUnifiedFeedFilterQuery {
                    container_id,
                    query: new_filter,
                });
                if let Some(uf) = shell.feed_ui.get_mut(container_id) {
                    uf.reset_virtual_list();
                }
                return;
            }
            UnifiedFeedToolbarMsg::ToggleSelectedOnly => {
                let _ = shell
                    .dispatch_shell(ShellAction::ToggleUnifiedFeedSelectedOnly { container_id });
                if let Some(uf) = shell.feed_ui.get_mut(container_id) {
                    uf.reset_virtual_list();
                }
                return;
            }
            UnifiedFeedToolbarMsg::ClearSelection => {
                let _ =
                    shell.dispatch_shell(ShellAction::ClearUnifiedFeedSelection { container_id });
                if let Some(uf) = shell.feed_ui.get_mut(container_id) {
                    uf.reset_virtual_list();
                }
                return;
            }
            UnifiedFeedToolbarMsg::ToggleMediaOnly => {
                let _ = shell.core.settings_mut().toggle_feed_media_only();
                if let Some(uf) = shell.feed_ui.get_mut(container_id) {
                    uf.reset_virtual_list();
                }
                return;
            }
            UnifiedFeedToolbarMsg::ToggleSort => {
                let _ = shell.core.settings_mut().toggle_feed_sort_order();
                if let Some(uf) = shell.feed_ui.get_mut(container_id) {
                    uf.reset_virtual_list();
                }
                return;
            }
            UnifiedFeedToolbarMsg::Refresh => {
                let _ = shell.dispatch_shell(ShellAction::UnifiedFeedStreamAction {
                    container_id,
                    action_id: scry_core::STREAM_ACTION_REFRESH.to_string(),
                });
                return;
            }
            UnifiedFeedToolbarMsg::AddChildTab => {
                open_new_child_tab_in_container(shell, wid, container_id);
                return;
            }
        }
    }

    if feed_items.is_empty() {
        let _ = shell.core.unified_feed_stream_mut(container_id, is_private);
        let _ = shell.feed_ui.entry_or_default(container_id, is_private);
        let (empty_heading, empty_sub) = if selected_only {
            (
                "No Selected Items",
                "Mark cards or disable the Selected filter to show all items.",
            )
        } else if media_only {
            (
                "No Media Items Match",
                "Disable Media Only or refresh tabs inside this container.",
            )
        } else {
            (
                "No Unified Feed Items Yet",
                "Open or refresh tabs inside this container to populate the cross-plugin timeline.",
            )
        };
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.28).max(20.0));
            ui.label(
                RichText::new(empty_heading)
                    .size(16.0)
                    .color(p.text_primary),
            );
            ui.add_space(4.0);
            ui.label(RichText::new(empty_sub).size(13.0).color(p.text_muted));
        });
        return;
    }

    let highlight_query = view_ctx
        .search
        .filter(|s| s.highlight_enabled && !s.query.trim().is_empty())
        .map(|s| s.query.trim());
    let highlight_matcher = highlight_query
        .map(scry_runtime::CompiledTextMatcher::compile_search)
        .unwrap_or_default();
    let mut matched_flags = vec![false; feed_items.len()];
    if let Some(q) = highlight_query {
        for m_idx in matching_feed_item_indices(feed_items, q) {
            if let Some(slot) = matched_flags.get_mut(m_idx) {
                *slot = true;
            }
        }
    }

    let avail_rect = ui.available_rect_before_wrap();
    let vp_w = avail_rect.width().max(320.0);
    let vp_h = avail_rect.height().max(240.0);
    let h_pad = 16.0;
    let v_pad = 12.0;
    let est_inner_w = unified_feed_est_inner_width(vp_w, h_pad, card_width_mode, max_card_width);
    let max_exp_h = (vp_h - 140.0).max(240.0);

    {
        let core_uf = shell.core.unified_feed_stream_mut(container_id, is_private);
        core_uf.clamp_focus_index(feed_items.len());
    }
    let core_stream_snapshot = shell
        .core
        .unified_feed_stream(container_id)
        .cloned()
        .unwrap_or_default();

    let uf_state = shell.feed_ui.entry_or_default(container_id, is_private);
    let prev_scroll_y = uf_state.stream.scroll_y;
    let prev_content_h = uf_state.stream.content_height;
    uf_state.stream = core_stream_snapshot;
    uf_state.stream.scroll_y = prev_scroll_y;
    uf_state.stream.content_height = prev_content_h;
    uf_state.stream.clamp_focus_index(feed_items.len());

    let mut width_hasher = std::collections::hash_map::DefaultHasher::new();
    ((ui.ctx().pixels_per_point() * 1000.0).round() as u32).hash(&mut width_hasher);
    view_ctx.post_font_size.hash(&mut width_hasher);
    let width_geom_key = compute_egui_stream_geometry_key(
        vp_w,
        vp_h,
        ui_font_scale,
        card_width_mode,
        max_card_width,
        width_hasher.finish(),
        false,
    );

    let collapsed_stubs_digest = {
        let mut sh = std::collections::hash_map::DefaultHasher::new();
        collapsed_stub_reasons.len().hash(&mut sh);
        let mut xor_acc: u64 = 0;
        for (k, reason) in collapsed_stub_reasons {
            let mut kh = std::collections::hash_map::DefaultHasher::new();
            k.hash(&mut kh);
            reason.hash(&mut kh);
            xor_acc ^= kh.finish();
        }
        xor_acc.hash(&mut sh);
        sh.finish()
    };

    let mut filter_hasher = std::collections::hash_map::DefaultHasher::new();
    width_geom_key.hash(&mut filter_hasher);
    newest_first.hash(&mut filter_hasher);
    media_only.hash(&mut filter_hasher);
    selected_only.hash(&mut filter_hasher);
    surface_vm.filter_query.hash(&mut filter_hasher);
    collapsed_stubs_digest.hash(&mut filter_hasher);
    let filter_geom_key = filter_hasher.finish();
    uf_state.ensure_geometry_keys(width_geom_key, filter_geom_key);

    let mut est_cfg_hasher = std::collections::hash_map::DefaultHasher::new();
    width_geom_key.hash(&mut est_cfg_hasher);
    highlight_query.hash(&mut est_cfg_hasher);
    collapsed_stubs_digest.hash(&mut est_cfg_hasher);
    uf_state
        .stream
        .expansion_state_hash()
        .hash(&mut est_cfg_hasher);
    let est_config_key = est_cfg_hasher.finish();

    let items_state_key = unified_feed_state_hash(
        newest_first,
        media_only,
        feed_items,
        highlight_query,
        uf_state.stream.expansion_state_hash() ^ collapsed_stubs_digest,
        uf_state.stream.sub_focus,
    );

    let egui_ctx = ui.ctx().clone();
    let measurer = EguiTextMeasurer(&egui_ctx);
    let cur_focused_idx =
        uf_state.peek_anchored_focused_idx(feed_items.len(), |i| feed_items[i].stable_u64_key());
    let media_store = shell.core.media_store();
    let est_scroll_y = uf_state.stream.scroll_y;
    let est_content_h = uf_state.stream.content_height;
    let stream_snapshot = uf_state.stream.clone();

    let mut focus_child_tab: Option<TabId> = None;
    let mut open_url: Option<(TabId, String, CrossUrlMode)> = None;
    let mut clicked_focus_idx: Option<(usize, Option<u8>)> = None;
    let mut toggled_selection_key: Option<u64> = None;
    let mut toggled_stub_key: Option<(usize, u64)> = None;
    let mut media_toggle_item: Option<(usize, u64, u8)> = None;
    let mut media_zoom_item: Option<(usize, u64, u8)> = None;
    let mut media_reveal_item: Option<(u64, u8)> = None;
    let mut play_external_media: Option<(String, bool)> = None;

    let mut mounted_media_rects: Vec<(u64, Vec<(usize, egui::Rect)>)> = Vec::new();
    uf_state.set_scroll_prefs(view_ctx.scroll);

    let card_render_ctx = UnifiedFeedCardRenderContext {
        container_id,
        is_private,
        stream: &stream_snapshot,
        media_store,
        palette: p,
        card_width_mode,
        max_card_width,
        post_font_scale,
        max_exp_h,
        timestamp_display_mode,
        image_scaling_mode: view_ctx.image_scaling_mode,
        highlight_matcher: Some(&highlight_matcher),
        hint_mode: view_ctx.hint_mode,
        for_screenshot: false,
    };

    uf_state.show_virtual_cards_estimated(
        ui,
        ("scry_unified_feed_scroll", container_id),
        est_config_key,
        items_state_key,
        feed_items.len(),
        |idx| feed_items[idx].stable_u64_key(),
        |idx, _| {
            let item = &feed_items[idx];
            let item_key = item.stable_u64_key();
            let exact = is_within_geometry_lookahead(
                idx,
                feed_items.len(),
                Some(cur_focused_idx),
                est_scroll_y,
                est_content_h,
            );
            let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
            let mut spec = build_feed_item_card_spec(
                item,
                collapsed_stub_reasons.get(&item_key).map(String::as_str),
                is_matched,
                &stream_snapshot,
                media_store,
                est_inner_w,
                max_exp_h,
            );
            spec.font_scale = post_font_scale;
            let (_, _, h) = compute_universal_card_geometry(
                &spec,
                card_width_mode,
                max_card_width,
                vp_w,
                vp_h,
                h_pad * 2.0,
                exact,
                Some(&measurer),
            );
            h.max(24.0)
        },
        h_pad,
        v_pad,
        VIRTUAL_STREAM_CARD_SPACING,
        &p,
        |row_ui, idx| {
            let item = &feed_items[idx];
            let item_key = item.stable_u64_key();
            let is_focused = idx == cur_focused_idx;
            let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
            let stub_reason = collapsed_stub_reasons.get(&item_key).map(String::as_str);

            let outcome = render_unified_feed_card(
                row_ui,
                &card_render_ctx,
                idx,
                item,
                is_focused,
                is_matched,
                stub_reason,
            );

            if let Some(cid) = outcome.focus_child_tab {
                focus_child_tab = Some(cid);
            }
            if let Some(ou) = outcome.open_url {
                open_url = Some(ou);
            }
            if let Some(cf) = outcome.clicked_focus_idx {
                clicked_focus_idx = Some(cf);
            }
            if let Some(ts) = outcome.toggled_selection_key {
                toggled_selection_key = Some(ts);
            }
            if let Some(tk) = outcome.toggled_stub_key {
                toggled_stub_key = Some(tk);
            }
            if let Some(mt) = outcome.media_toggle_item {
                media_toggle_item = Some(mt);
            }
            if let Some(mz) = outcome.media_zoom_item {
                media_zoom_item = Some(mz);
            }
            if let Some(mr) = outcome.media_reveal_item {
                media_reveal_item = Some(mr);
            }
            if let Some(pe) = outcome.play_external_media {
                play_external_media = Some(pe);
            }
            if !outcome.media_rects.is_empty() {
                mounted_media_rects.push((item_key, outcome.media_rects));
            }

            (item_key, outcome.slot_rects)
        },
    );

    for (ikey, rects) in mounted_media_rects {
        uf_state.record_indexed_media_attachment_rects(ikey, None, &rects);
    }

    if let Some((idx, sub_opt)) = clicked_focus_idx {
        let _ = uf_state.stream.set_focus(idx, sub_opt);
        if let Some(tile_u8) = sub_opt
            && let Some(item) = feed_items.get(idx)
        {
            let _ = uf_state
                .stream
                .set_active_attachment_at_path(vec![item.stable_u64_key()], usize::from(tile_u8));
        }
    }
    if let Some((idx, item_key)) = toggled_stub_key {
        let _ = uf_state.stream.set_focus(idx, None);
        uf_state.stream.toggle_filter_stub_expanded(item_key);
        uf_state.invalidate_measured_height(item_key);
        uf_state.virtual_list.reset();
        ui.ctx().request_repaint();
    } else if let Some((item_key, tile_u8)) = media_reveal_item {
        uf_state
            .stream
            .reveal_sensitive_media(item_key, Some(tile_u8));
        uf_state.invalidate_measured_height(item_key);
        uf_state.virtual_list.reset();
        ui.ctx().request_repaint();
    } else if let Some((idx, item_key, tile_u8)) = media_toggle_item {
        let is_exp = uf_state
            .stream
            .toggle_media_expanded(item_key, uf_tile_sub_key(tile_u8));
        uf_state.invalidate_measured_height(item_key);
        uf_state.virtual_list.reset();
        uf_state.queue_scroll_op(ScrollOp::AlignItem {
            item_key,
            sub_path: (tile_u8 > 0).then(|| vec![u64::from(tile_u8)]),
            slot: ScrollSlot::for_media_attachment(usize::from(tile_u8)),
            mode: ScrollAlignMode::ExpandedMedia {
                is_expanded: is_exp,
                is_selected: idx == uf_state.focused_idx(),
            },
        });
        ui.ctx().request_repaint();
    } else if let Some((idx, item_key, tile_u8)) = media_zoom_item {
        let mode = uf_state
            .stream
            .toggle_media_zoom(item_key, uf_tile_sub_key(tile_u8));
        uf_state.invalidate_measured_height(item_key);
        uf_state.virtual_list.reset();
        uf_state.queue_scroll_op(ScrollOp::AlignItem {
            item_key,
            sub_path: (tile_u8 > 0).then(|| vec![u64::from(tile_u8)]),
            slot: ScrollSlot::for_media_attachment(usize::from(tile_u8)),
            mode: ScrollAlignMode::ExpandedMedia {
                is_expanded: mode.is_expanded(),
                is_selected: idx == uf_state.focused_idx(),
            },
        });
        ui.ctx().request_repaint();
    }
    if let Some((target, is_file)) = play_external_media {
        let _ = shell.core.play_unified_feed_external_media(&target, is_file);
    }
    let updated_stream = uf_state.stream.clone();
    *shell.core.unified_feed_stream_mut(container_id, is_private) = updated_stream;
    shell
        .core
        .sync_unified_feed_media_residency(container_id, feed_items);

    if let Some(item_key) = toggled_selection_key {
        let _ = shell.dispatch_shell(ShellAction::ToggleUnifiedFeedCardSelection {
            container_id,
            item_key,
        });
        if let Some(uf) = shell.feed_ui.get_mut(container_id) {
            uf.invalidate_measured_height(item_key);
            uf.virtual_list.reset();
        }
        ui.ctx().request_repaint();
    }

    if let Some(cid) = focus_child_tab {
        let _ = shell.dispatch_shell(ShellAction::SelectTab {
            window_id: Some(wid),
            tab_id: cid,
        });
    } else if let Some((src, url, mode)) = open_url {
        let _ = shell.dispatch_shell(ShellAction::CrossUrl(CrossUrlRequest {
            source_tab: Some(src),
            url,
            mode,
        }));
    }
}

/// Renders chrome-free [`UniversalCard`]s (`for_screenshot(true)`, no checkboxes, focus rings, or
/// `"Open →"` buttons) inside an unvirtualized `egui::Ui` for offscreen `UnifiedFeed` screenshots.
pub fn render_unified_feed_screenshot_cards(
    ui: &mut egui::Ui,
    job: &scry_runtime::UnifiedFeedScreenshotJob,
    media_store: &scry_runtime::MediaStore,
    palette: &AppPalette,
) {
    let p = *palette;
    let vp_h = job.render_height.max(240.0);
    let max_exp_h = (vp_h * 0.82).clamp(200.0, 560.0);
    let font_scale = job.font_scale.clamp(0.5, 3.0);

    let card_render_ctx = UnifiedFeedCardRenderContext {
        container_id: 0,
        is_private: false,
        stream: &job.stream,
        media_store,
        palette: p,
        card_width_mode: job.card_width_mode,
        max_card_width: job.max_card_width,
        post_font_scale: font_scale,
        max_exp_h,
        timestamp_display_mode: scry_core::TimestampDisplayMode::SystemTime,
        image_scaling_mode: scry_core::ImageScalingMode::TiledCpu,
        highlight_matcher: None,
        hint_mode: None,
        for_screenshot: true,
    };

    Frame::NONE
        .fill(p.bg_base)
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = VIRTUAL_STREAM_CARD_SPACING;
            for (idx, item) in job.items.iter().enumerate() {
                let item_key = item.stable_u64_key();
                let stub_reason = job
                    .collapsed_stub_reasons
                    .get(&item_key)
                    .map(String::as_str);
                let _ = render_unified_feed_card(
                    ui,
                    &card_render_ctx,
                    idx,
                    item,
                    false,
                    false,
                    stub_reason,
                );
            }
        });
}

fn mode_button(ui: &mut egui::Ui, label: &str, active: bool, p: &AppPalette) -> bool {
    crate::toolbar::ui_toolbar_toggle_button(ui, label, active, p).clicked()
}

fn open_new_child_tab_in_container(
    shell: &mut BrowserShell,
    wid: RuntimeWindowId,
    container_id: TabId,
) {
    let mut fx = shell.core.workspace_mut().ensure_sidebar_visible(wid);
    fx.merge(shell.core.workspace_mut().modify_tab(
        wid,
        TabModifyOp::AddBlankTab {
            parent_id: Some(container_id),
            force_private: false,
            select: true,
        },
    ));
    let ch = shell.core.window_chrome_mut(wid);
    ch.sidebar_url_input.clear();
    ch.pending_focus_url = true;
    shell.commit(fx);
}

#[allow(clippy::too_many_arguments)]
fn render_folder_overview(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    container_id: TabId,
    is_private: bool,
    folder_title: &str,
    child_rows: &[FolderOverviewChildModel],
    p: &AppPalette,
) {
    let mut focus_child: Option<TabId> = None;
    let mut close_child: Option<TabId> = None;
    let mut add_child = false;

    let count_pill = format!("{} items", child_rows.len());
    let mut toolbar_state = &mut add_child;
    crate::toolbar::ui_responsive_toolbar(
        ui,
        ("scry_folder_overview_toolbar", container_id),
        p,
        &mut toolbar_state,
        |ui, _| {
            let body_pt = crate::theme::ui_chrome_font_sizes(ui).body;
            crate::icons::egui_icon(ui, scry_core::IconId::Folder, body_pt + 1.0, p.text_primary);
            ui.label(
                RichText::new(folder_title)
                    .size(body_pt + 2.0)
                    .strong()
                    .color(p.text_primary),
            );
            let _ = crate::toolbar::ui_toolbar_pill(ui, &count_pill, p);
        },
        |ui, add_flag| {
            if crate::toolbar::ui_toolbar_button(ui, "+ New Child Tab", p).clicked() {
                **add_flag = true;
            }
        },
    );

    let saved_scroll = shell.core.folder_overview_scroll(container_id);
    let fo_state = shell.folder_ui.entry_or_default(container_id, is_private);
    fo_state.scroll_y = saved_scroll;
    let scroll_area = ScrollArea::vertical()
        .id_salt(("scry_folder_overview", container_id))
        .auto_shrink([false, false]);
    fo_state.autoscroll.show_scroll_area(
        ui,
        scroll_area,
        false,
        &mut fo_state.scroll_y,
        p,
        |ui| {
            Frame::NONE
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    let sz = crate::theme::ui_chrome_font_sizes(ui);
                    let (body_pt, ctrl_pt, small_pt) = (sz.body, sz.control, sz.small);

                    if child_rows.is_empty() {
                        ui.label(
                            RichText::new("This container has no child tabs yet.")
                                .size(body_pt)
                                .color(p.text_muted),
                        );
                    } else {
                        for row_model in child_rows {
                            let cid = row_model.tab_id;
                            Frame::NONE
                                .fill(p.bg_card)
                                .stroke(Stroke::new(1.0, p.border_subtle))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        if row_model.depth > 0 {
                                            ui.add_space((row_model.depth as f32) * 16.0);
                                        }
                                        crate::icons::egui_icon(
                                            ui,
                                            row_model.icon_id,
                                            body_pt,
                                            p.text_primary,
                                        );
                                        if ui
                                            .link(
                                                RichText::new(&row_model.title)
                                                    .size(body_pt)
                                                    .color(p.text_primary),
                                            )
                                            .clicked()
                                        {
                                            focus_child = Some(cid);
                                        }
                                        if let Some(ref uri) = row_model.canonical_uri {
                                            ui.label(
                                                RichText::new(uri).size(small_pt).color(p.text_muted),
                                            );
                                        }
                                        if let Some(ref badge) = row_model.badge {
                                            let (badge_bg, badge_fg, badge_stroke) =
                                                crate::sidebar::sidebar_badge_style(p, badge.kind);
                                            let _ = crate::universal_card::universal_card_colored_pill(
                                                ui,
                                                &badge.label,
                                                small_pt,
                                                egui::vec2(6.0, 2.0),
                                                8,
                                                badge_bg,
                                                badge_stroke,
                                                badge_fg,
                                            );
                                        }
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                let close_style = crate::icons::IconButtonStyle {
                                                    fill: p.bg_card,
                                                    hover_fill: p.bg_card_hover,
                                                    stroke: Stroke::new(1.0, p.border_color),
                                                    hover_stroke: Stroke::new(1.0, p.danger),
                                                    fg: p.danger,
                                                    hover_fg: p.danger,
                                                    pad: egui::vec2(8.0, 4.0),
                                                    corner_radius: 4,
                                                };
                                                if crate::icons::egui_icon_button(
                                                    ui,
                                                    scry_core::IconId::Xmark,
                                                    ctrl_pt,
                                                    &close_style,
                                                )
                                                .on_hover_text("Close Tab")
                                                .clicked()
                                                {
                                                    close_child = Some(cid);
                                                }
                                                if crate::toolbar::ui_toolbar_button(ui, "Open", p)
                                                    .clicked()
                                                {
                                                    focus_child = Some(cid);
                                                }
                                            },
                                        );
                                    });
                                });
                            ui.add_space(6.0);
                        }
                    }
                });
        });

    let new_scroll = fo_state.scroll_y;
    let _ = shell.dispatch_shell(ShellAction::SetFolderOverviewScroll {
        container_id,
        is_private,
        offset_y: new_scroll,
    });

    if let Some(cid) = focus_child {
        let _ = shell.dispatch_shell(ShellAction::SelectTab {
            window_id: Some(wid),
            tab_id: cid,
        });
    } else if let Some(cid) = close_child {
        shell.close_tab_by_id(cid);
    } else if add_child {
        open_new_child_tab_in_container(shell, wid, container_id);
    }
}
