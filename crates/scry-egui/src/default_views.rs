//! Built-in `Blank`, `Container` (`FolderOverview` / `UnifiedFeed` / `PluginMerged`), Dormant
//! Plugin, and Unclaimed URL views for `scry-egui`.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use scry_core::{
    CollapsedCardStubSpec, ContainerViewMode, FeedItem, FeedMediaAttachment, FeedMediaLayout, MAX_CARD_MEDIA_GRID_TILES, TabId, TabModifyOp, UNIFIED_FEED_THUMB_MAX_BOX,
    UniversalCardSpec, VIRTUAL_STREAM_CARD_SPACING, compute_universal_card_geometry,
    is_within_geometry_lookahead,
};
use scry_runtime::{
    ContainerSurfaceViewModel, CrossUrlMode, CrossUrlRequest, FolderOverviewChildModel,
    RuntimeWindowId, ScrollAlignMode, ScrollOp, ScrollSlot, ShellAction, collect_view_descendants,
    matching_feed_item_indices,
};
use egui::{Align, CornerRadius, Frame, Id, Label, Layout, Margin, RichText, ScrollArea, Stroke};

use crate::media::{CardMedia, CardMediaKind};
use crate::media_grid::{CardMediaGrid, CardMediaGridTile};
use crate::plugin::EguiViewContext;
use crate::shell::BrowserShell;
use crate::theme::{AppPalette, EguiTextMeasurer};
use crate::universal_card::{
    UniversalCard, note_inner_response_consumption, universal_card_action_button,
    universal_card_clickable_pill, universal_card_pill,
};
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
            ui.horizontal(|ui| {
                ui.label(RichText::new("View:").size(12.0).color(p.text_muted));
                for btn in &surface_vm.mode_bar.buttons {
                    if mode_button(ui, btn.label, btn.is_selected, &p) {
                        new_mode = Some(btn.mode);
                    }
                }
                if let Some(ref note) = surface_vm.mode_bar.unprojected_note {
                    ui.label(RichText::new(note).size(11.0).color(p.text_muted));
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
    UnifiedFeedMediaKind, project_unified_feed_card_spec, unified_feed_attachment_media_kind,
    unified_feed_est_inner_width, unified_feed_header_text, unified_feed_state_hash,
    unified_feed_stub_subject, unified_feed_sub_header_lines,
    unified_feed_tile_sub_key as uf_tile_sub_key,
};

fn uf_attachment_card_media_kind(att: &FeedMediaAttachment) -> CardMediaKind {
    match unified_feed_attachment_media_kind(att) {
        UnifiedFeedMediaKind::StaticImage => CardMediaKind::StaticImage,
        UnifiedFeedMediaKind::AnimatedGif => CardMediaKind::AnimatedGif,
        UnifiedFeedMediaKind::Video { badge_label } => CardMediaKind::Video { badge_label },
    }
}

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
    est_inner_w: f32,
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
    let p = ctx.palette;
    let for_screenshot = ctx.for_screenshot;
    let post_font_scale = ctx.post_font_scale;
    let item_key = item.stable_u64_key();

    let effective_stub_reason = if for_screenshot {
        stub_reason.filter(|_| !ctx.stream.is_filter_stub_expanded(item_key))
    } else {
        stub_reason
    };

    let mut spec = scry_runtime::project_unified_feed_card_spec_with_mode(
        item,
        effective_stub_reason,
        !for_screenshot && is_matched,
        ctx.stream,
        Some(ctx.media_store),
        ctx.max_exp_h,
        for_screenshot,
    );
    spec.font_scale = post_font_scale;

    if let Some(reason) = stub_reason
        && !ctx.stream.is_filter_stub_expanded(item_key)
    {
        let stub_spec = CollapsedCardStubSpec::new(
            unified_feed_stub_subject(item),
            Some(Cow::Borrowed(reason)),
        );
        let mut stub_card = UniversalCard::new(idx, &p)
            .width_mode(ctx.card_width_mode, ctx.max_card_width, Some(&spec))
            .font_scale(post_font_scale)
            .for_screenshot(for_screenshot);
        if !for_screenshot {
            stub_card = stub_card
                .id(unified_feed_card_id(ctx.container_id, idx))
                .focused(is_focused)
                .matched(is_matched);
        }
        let c_resp = stub_card.collapsed_stub(stub_spec).show(ui);
        if !for_screenshot {
            if c_resp.stub_toggle_clicked {
                out.toggled_stub_key = Some((idx, item_key));
            } else if c_resp.clicked {
                out.clicked_focus_idx = Some((idx, None));
            }
        }
        out.slot_rects = CardSlotRects {
            card_rect: c_resp.card_rect,
            body_rect: c_resp.body_rect,
            media_rect: c_resp.media_rect,
        };
        return out;
    }

    let badge_str = scry_runtime::format_unified_feed_source_badge(item);
    let semantic_border = if item.is_highlighted {
        Some((p.accent_orange, 2.0))
    } else if !for_screenshot && item.is_unread {
        Some((p.accent, 1.5))
    } else {
        None
    };

    let focus_child_cell: std::cell::Cell<Option<TabId>> = std::cell::Cell::new(None);
    let open_url_cell: std::cell::Cell<Option<(TabId, String, CrossUrlMode)>> =
        std::cell::Cell::new(None);
    let inner_media_acted_cell = std::cell::Cell::new(false);
    let grid_toggle_cell: std::cell::Cell<Option<(usize, u64, u8)>> = std::cell::Cell::new(None);
    let grid_zoom_cell: std::cell::Cell<Option<(usize, u64, u8)>> = std::cell::Cell::new(None);
    let grid_reveal_cell: std::cell::Cell<Option<(u64, u8)>> = std::cell::Cell::new(None);
    let play_ext_cell: std::cell::Cell<Option<(String, bool)>> = std::cell::Cell::new(None);
    let quoted_open_cell: std::cell::Cell<Option<(TabId, String, CrossUrlMode)>> =
        std::cell::Cell::new(None);
    let grid_tile_rects_cell: std::cell::RefCell<Vec<(usize, egui::Rect)>> =
        std::cell::RefCell::new(Vec::new());

    let focus_child_ref = &focus_child_cell;
    let open_url_ref = &open_url_cell;

    let mut card = UniversalCard::new(idx, &p)
        .width_mode(ctx.card_width_mode, ctx.max_card_width, Some(&spec))
        .font_scale(post_font_scale)
        .for_screenshot(for_screenshot)
        .semantic_border(semantic_border);

    if !for_screenshot {
        let is_selected = ctx.stream.is_card_selected(item_key);
        card = card
            .id(unified_feed_card_id(ctx.container_id, idx))
            .focused(is_focused)
            .matched(is_matched)
            .selectable(is_selected)
            .expanded_filter_stub(stub_reason.is_some())
            .sense_click(true)
            .sense_middle_click(true);
    }

    card = card.header_left(move |ui| {
        if for_screenshot {
            universal_card_pill(ui, &badge_str, &p);
        } else {
            let pill_resp = universal_card_clickable_pill(ui, &badge_str, &p);
            if pill_resp.clicked() {
                focus_child_ref.set(Some(item.source_tab_id));
            }
        }
        if let Some(ref handle) = item.handle_or_subtitle {
            if let Some(ref a) = item.author
                && !a.is_empty()
            {
                ui.label(
                    RichText::new(a)
                        .size(13.5 * post_font_scale)
                        .color(p.text_primary)
                        .strong(),
                );
            }
            if !handle.is_empty() {
                ui.label(
                    RichText::new(handle)
                        .size(12.5 * post_font_scale)
                        .color(p.text_secondary),
                );
            }
            if let Some(ref t) = item.title
                && !t.is_empty()
            {
                ui.label(
                    RichText::new(t)
                        .size(13.5 * post_font_scale)
                        .color(p.accent)
                        .strong(),
                );
            }
        } else {
            let header_str = unified_feed_header_text(item);
            ui.label(
                RichText::new(&header_str)
                    .size(13.5 * post_font_scale)
                    .color(p.accent)
                    .strong(),
            );
        }
        let ts_str = scry_runtime::unified_feed_timestamp_display(item, ctx.timestamp_display_mode);
        if !ts_str.is_empty() {
            ui.label(
                RichText::new(ts_str)
                    .size(11.5 * post_font_scale)
                    .color(p.text_muted),
            );
        }
        for hb in &item.header_badges {
            universal_card_pill(ui, hb, &p);
        }
    });

    if !for_screenshot {
        let hint_badge = ctx
            .hint_mode
            .and_then(|hm| hm.badge_for(&format!("uf:target:{item_key}")))
            .map(|b| (b.label.to_string(), b.matched_len, b.is_dimmed));
        card = card.header_right(move |ui| {
            if let Some((ref label, matched_len, is_dimmed)) = hint_badge {
                crate::hint_mode::ui_inline_hint_badge(
                    ui,
                    scry_core::HintBadgeView {
                        label: label.as_str(),
                        matched_len,
                        is_dimmed,
                    },
                    &p,
                );
            }
            let open_resp = universal_card_action_button(ui, "Open →", true, &p);
            if open_resp.clicked() {
                open_url_ref.set(Some((
                    item.source_tab_id,
                    item.target_url.clone(),
                    CrossUrlMode::OpenChild,
                )));
            } else if open_resp.middle_clicked() {
                crate::universal_card::mark_middle_press_consumed(ui.ctx());
                open_url_ref.set(Some((
                    item.source_tab_id,
                    item.target_url.clone(),
                    CrossUrlMode::OpenChildBackground,
                )));
            }
        });
    }

    for sub_line in unified_feed_sub_header_lines(item) {
        card = card.push_sub_header(move |ui| {
            ui.label(
                RichText::new(sub_line)
                    .size(11.5 * post_font_scale)
                    .color(p.text_secondary),
            );
        });
    }

    if !item.body_summary.is_empty() {
        let body_ranges = if !for_screenshot && is_matched {
            ctx.highlight_matcher
                .filter(|m| !m.is_empty())
                .map(|m| m.find_ranges(&item.body_summary))
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let body_font_px = 13.0 * post_font_scale;
        card = card.body(move |ui| {
            if !body_ranges.is_empty() {
                let mut job = egui::text::LayoutJob::default();
                let font_id = egui::FontId::proportional(body_font_px);
                let line_height = Some(crate::theme::body_line_height(body_font_px));
                let base_fmt = egui::TextFormat {
                    font_id: font_id.clone(),
                    color: p.text_primary,
                    line_height,
                    ..Default::default()
                };
                let hl_fmt = egui::TextFormat {
                    font_id,
                    color: crate::theme::contrast_text_on_highlight(&p),
                    background: p.match_highlight,
                    line_height,
                    ..Default::default()
                };
                let mut cursor = 0usize;
                for r in &body_ranges {
                    if r.start > cursor
                        && let Some(seg) = item.body_summary.get(cursor..r.start)
                    {
                        job.append(seg, 0.0, base_fmt.clone());
                    }
                    if let Some(seg) = item.body_summary.get(r.start..r.end) {
                        job.append(seg, 0.0, hl_fmt.clone());
                    }
                    cursor = r.end.max(cursor);
                }
                if cursor < item.body_summary.len()
                    && let Some(tail) = item.body_summary.get(cursor..)
                {
                    job.append(tail, 0.0, base_fmt);
                }
                ui.add(Label::new(job).selectable(!for_screenshot));
            } else {
                ui.add(
                    Label::new(
                        RichText::new(&item.body_summary)
                            .size(body_font_px)
                            .line_height(Some(crate::theme::body_line_height(body_font_px)))
                            .color(p.text_primary),
                    )
                    .selectable(!for_screenshot),
                );
            }
        });
    }

    let eff_media = item.effective_media();
    if !eff_media.is_empty() {
        if item.media_layout == FeedMediaLayout::PostBodyGrid {
            let eff_owned: Vec<FeedMediaAttachment> = eff_media.into_owned();
            let inner_acted_ref = &inner_media_acted_cell;
            let toggle_ref = &grid_toggle_cell;
            let zoom_ref = &grid_zoom_cell;
            let reveal_ref = &grid_reveal_cell;
            let play_ref = &play_ext_cell;
            let tile_rects_ref = &grid_tile_rects_cell;
            let stream_for_grid = ctx.stream;
            let media_store = ctx.media_store;
            let max_exp_h = ctx.max_exp_h;
            let tab_id_opt = (!for_screenshot && ctx.is_private).then_some(ctx.container_id);
            card = card.media_after_body(move |ui| {
                let avail_w = ui.available_width().max(160.0);
                let total_tiles = eff_owned.len();
                let active_tile = scry_runtime::unified_feed_active_tile(
                    stream_for_grid,
                    item_key,
                    total_tiles,
                );
                let page_start =
                    scry_runtime::unified_feed_grid_page_start(total_tiles, active_tile);
                let mut grid = CardMediaGrid::for_item(item_key)
                    .tab_id(tab_id_opt)
                    .layout_bounds(avail_w, max_exp_h)
                    .after_body(true)
                    .for_screenshot(for_screenshot)
                    .image_scaling_mode(ctx.image_scaling_mode);
                for (t_idx, att) in eff_owned
                    .iter()
                    .enumerate()
                    .skip(page_start)
                    .take(MAX_CARD_MEDIA_GRID_TILES)
                {
                    let tile_u8 = t_idx.min(u8::MAX as usize) as u8;
                    let exp = stream_for_grid
                        .media_expansion_mode(item_key, uf_tile_sub_key(tile_u8).as_ref());
                    let blurred = att.sensitive_blurred
                        && !stream_for_grid.is_sensitive_revealed(item_key, Some(&tile_u8));
                    let is_sub =
                        !for_screenshot && is_focused && total_tiles > 1 && t_idx == active_tile;
                    grid = grid.push_tile(
                        CardMediaGridTile::new()
                            .attachment_idx(t_idx)
                            .thumbnail_maybe(att.thumbnail.clone())
                            .full_media_maybe(att.full_media.clone())
                            .thumbnail_dims(att.thumb_dims)
                            .natural_dims(att.natural_dims)
                            .kind(att.kind)
                            .expansion_mode(exp)
                            .sensitive_blurred(blurred)
                            .sub_focused(is_sub),
                    );
                }
                let g_resp = grid.show(ui, media_store, &p);
                if !for_screenshot {
                    if let Ok(mut tr) = tile_rects_ref.try_borrow_mut() {
                        tr.extend(
                            g_resp
                                .tiles
                                .iter()
                                .map(|t| (page_start.saturating_add(t.tile_index), t.rect)),
                        );
                    }
                    for t_resp in g_resp.tiles {
                        let logical_idx = page_start.saturating_add(t_resp.tile_index);
                        let ti = logical_idx.min(u8::MAX as usize) as u8;
                        if t_resp.reveal_sensitive_clicked {
                            inner_acted_ref.set(true);
                            reveal_ref.set(Some((item_key, ti)));
                        } else if t_resp.toggle_zoom_clicked {
                            inner_acted_ref.set(true);
                            zoom_ref.set(Some((idx, item_key, ti)));
                        } else if t_resp.clicked {
                            inner_acted_ref.set(true);
                            if let Some(att) = eff_owned.get(logical_idx) {
                                match scry_runtime::resolve_feed_media_click_action(att, item) {
                                    scry_runtime::UnifiedFeedMediaClickAction::PlayExternal {
                                        target,
                                        is_file,
                                    } => play_ref.set(Some((target, is_file))),
                                    scry_runtime::UnifiedFeedMediaClickAction::ToggleInline => {
                                        toggle_ref.set(Some((idx, item_key, ti)));
                                    }
                                }
                            } else {
                                toggle_ref.set(Some((idx, item_key, ti)));
                            }
                        }
                    }
                }
            });
        } else {
            let eff_owned: Vec<FeedMediaAttachment> = eff_media.into_owned();
            let multi_count = eff_owned.len();
            let inner_w = ctx.est_inner_w.min((ui.available_width() - 28.0).max(160.0));
            let media_store = ctx.media_store;
            let tab_id_opt = (!for_screenshot && ctx.is_private).then_some(ctx.container_id);
            for (att_idx, att) in eff_owned.into_iter().enumerate() {
                let tile_u8 = att_idx.min(u8::MAX as usize) as u8;
                let exp = ctx
                    .stream
                    .media_expansion_mode(item_key, uf_tile_sub_key(tile_u8).as_ref());
                let full_or_thumb = att.full_media.clone().or_else(|| att.thumbnail.clone());
                let cm = CardMedia::for_item_attachment(item_key, att_idx)
                    .tab_id(tab_id_opt)
                    .thumbnail_maybe(att.thumbnail.clone())
                    .full_media_maybe(full_or_thumb)
                    .thumbnail_dims(att.thumb_dims)
                    .natural_dims(att.natural_dims)
                    .kind(uf_attachment_card_media_kind(&att))
                    .max_thumbnail_box(UNIFIED_FEED_THUMB_MAX_BOX)
                    .expansion_mode(exp)
                    .layout_bounds(inner_w, ctx.max_exp_h)
                    .for_screenshot(for_screenshot)
                    .image_scaling_mode(ctx.image_scaling_mode);
                let push_down = cm.should_push_down(media_store);
                let active_slot =
                    scry_runtime::unified_feed_active_tile(ctx.stream, item_key, multi_count);
                let is_active_slot =
                    !for_screenshot && multi_count > 1 && is_focused && att_idx == active_slot;
                let inner_acted_ref = &inner_media_acted_cell;
                let toggle_ref = &grid_toggle_cell;
                let zoom_ref = &grid_zoom_cell;
                let play_ref = &play_ext_cell;
                let click_action = scry_runtime::resolve_feed_media_click_action(&att, item);
                card = card.push_media_item(push_down, is_active_slot, move |ui| {
                    let m_resp = cm.show(ui, media_store, &p);
                    if !for_screenshot {
                        if m_resp.toggle_zoom_clicked {
                            inner_acted_ref.set(true);
                            zoom_ref.set(Some((idx, item_key, tile_u8)));
                        } else if m_resp.toggle_expand_clicked {
                            inner_acted_ref.set(true);
                            match &click_action {
                                scry_runtime::UnifiedFeedMediaClickAction::PlayExternal {
                                    target,
                                    is_file,
                                } => play_ref.set(Some((target.clone(), *is_file))),
                                scry_runtime::UnifiedFeedMediaClickAction::ToggleInline => {
                                    toggle_ref.set(Some((idx, item_key, tile_u8)));
                                }
                            }
                        }
                    }
                });
            }
        }
    }

    if let Some(ref qc) = item.quoted_card {
        let q_author = qc.author_label.clone();
        let q_body = qc.body_text.clone();
        let q_target = scry_runtime::resolve_feed_quoted_card_url(qc, item).to_string();
        let src_tid = item.source_tab_id;
        let q_open_ref = &quoted_open_cell;
        card = card.extra_children(move |ui| {
            let mut prepared = Frame::NONE
                .fill(crate::universal_card::nested_card_surface(&p, false))
                .stroke(Stroke::new(1.0, p.border_color))
                .corner_radius(CornerRadius::same(6))
                .inner_margin(Margin::symmetric(10, 8))
                .begin(ui);
            {
                let inner_ui = &mut prepared.content_ui;
                inner_ui.set_min_width(inner_ui.available_width());
                inner_ui.label(
                    RichText::new(&q_author)
                        .size(12.0 * post_font_scale)
                        .color(p.text_primary)
                        .strong(),
                );
                inner_ui.add_space(2.0);
                inner_ui.label(
                    RichText::new(&q_body)
                        .size(12.5 * post_font_scale)
                        .color(p.text_secondary),
                );
            }
            if !for_screenshot {
                let outer_rect = prepared
                    .content_ui
                    .min_rect()
                    .expand2(egui::vec2(10.0, 8.0));
                if ui.rect_contains_pointer(outer_rect) {
                    prepared.frame.fill = p.bg_card_hover;
                    prepared.frame.stroke = Stroke::new(1.0, p.accent);
                }
            }
            let frame_resp = prepared.end(ui);
            if !for_screenshot {
                let resp = frame_resp
                    .interact(egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                note_inner_response_consumption(ui.ctx(), &resp);
                if resp.clicked() {
                    q_open_ref.set(Some((src_tid, q_target.clone(), CrossUrlMode::OpenChild)));
                }
            }
        });
    }

    if !item.footer_badges.is_empty() {
        let badges = item.footer_badges.clone();
        card = card.footer(move |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for fb in &badges {
                    universal_card_pill(ui, fb, &p);
                }
            });
        });
    }

    let c_resp = card.show(ui);
    out.slot_rects = CardSlotRects {
        card_rect: c_resp.card_rect,
        body_rect: c_resp.body_rect,
        media_rect: c_resp.media_rect,
    };

    if !for_screenshot {
        out.focus_child_tab = focus_child_cell.take();
        out.open_url = open_url_cell.take();
        let mut inner_media_acted = inner_media_acted_cell.get();
        if let Some(q_open) = quoted_open_cell.take() {
            inner_media_acted = true;
            out.open_url = Some(q_open);
        }
        out.media_reveal_item = grid_reveal_cell.take();
        out.media_zoom_item = grid_zoom_cell.take();
        out.media_toggle_item = grid_toggle_cell.take();
        out.play_external_media = play_ext_cell.take();
        if c_resp.stub_toggle_clicked {
            out.toggled_stub_key = Some((idx, item_key));
        }
        if c_resp.selection_toggled {
            out.toggled_selection_key = Some(item_key);
        }
        if let Some(att_idx) = c_resp.attachment_clicked {
            out.clicked_focus_idx = Some((idx, Some(att_idx.min(u8::MAX as usize) as u8)));
        } else if !inner_media_acted && c_resp.clicked {
            out.clicked_focus_idx = Some((idx, None));
        }
        if c_resp.middle_clicked {
            out.open_url = Some((
                item.source_tab_id,
                item.target_url.clone(),
                CrossUrlMode::OpenChildBackground,
            ));
        }
        let grid_rects = grid_tile_rects_cell.into_inner();
        if !grid_rects.is_empty() {
            out.media_rects = grid_rects;
        } else if !c_resp.media_slot_rects.is_empty() {
            out.media_rects = c_resp.media_slot_rects.into_iter().enumerate().collect();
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
    let (body_pt, _, _, _) = crate::theme::ui_chrome_font_sizes(ui);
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

    let mut filter_hasher = std::collections::hash_map::DefaultHasher::new();
    width_geom_key.hash(&mut filter_hasher);
    newest_first.hash(&mut filter_hasher);
    media_only.hash(&mut filter_hasher);
    selected_only.hash(&mut filter_hasher);
    surface_vm.filter_query.hash(&mut filter_hasher);
    collapsed_stub_reasons.len().hash(&mut filter_hasher);
    let filter_geom_key = filter_hasher.finish();
    uf_state.ensure_geometry_keys(width_geom_key, filter_geom_key);

    let mut est_cfg_hasher = std::collections::hash_map::DefaultHasher::new();
    width_geom_key.hash(&mut est_cfg_hasher);
    highlight_query.hash(&mut est_cfg_hasher);
    collapsed_stub_reasons.len().hash(&mut est_cfg_hasher);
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
        uf_state.stream.expansion_state_hash() ^ (collapsed_stub_reasons.len() as u64),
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
        est_inner_w,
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
    let vp_w = job.render_width.max(320.0);
    let vp_h = job.render_height.max(240.0);
    let est_inner_w = unified_feed_est_inner_width(vp_w, 12.0, job.card_width_mode, job.max_card_width);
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
        est_inner_w,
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
            let (body_pt, _, _, _) = crate::theme::ui_chrome_font_sizes(ui);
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
                    let (body_pt, ctrl_pt, small_pt, _) = crate::theme::ui_chrome_font_sizes(ui);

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
