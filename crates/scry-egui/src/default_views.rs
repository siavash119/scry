//! Built-in `Blank`, `Container` (`FolderOverview` / `UnifiedFeed` / `PluginMerged`), Dormant
//! Plugin, and Unclaimed URL views for `scry-egui`.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use scry_core::{
    CardMediaSpec, CardMediaTileKind, CardWidthMode, CollapsedCardStubSpec, ContainerViewMode,
    FeedItem, FeedMediaAttachment, FeedMediaLayout, HeaderItemSpec, MAX_CARD_MEDIA_GRID_TILES,
    TabId, TabModifyOp, UNIFIED_FEED_THUMB_MAX_BOX, UniversalCardSpec, VIRTUAL_STREAM_CARD_SPACING,
    compute_universal_card_geometry, is_within_geometry_lookahead,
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
                    ui.label(
                        RichText::new(model.heading)
                            .size(22.0)
                            .color(p.text_primary),
                    );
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
                    ui.label(
                        RichText::new(model.heading)
                            .size(20.0)
                            .color(p.text_primary),
                    );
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

const fn uf_tile_sub_key(tile_idx: u8) -> Option<u8> {
    if tile_idx == 0 { None } else { Some(tile_idx) }
}

fn uf_attachment_card_media_kind(att: &FeedMediaAttachment) -> CardMediaKind {
    match att.kind {
        CardMediaTileKind::Video => CardMediaKind::Video {
            badge_label: att
                .full_media
                .as_ref()
                .and_then(|k| k.extension())
                .map(str::to_ascii_uppercase)
                .unwrap_or_else(|| "VIDEO".to_string()),
        },
        CardMediaTileKind::Gif => CardMediaKind::AnimatedGif,
        CardMediaTileKind::Image => {
            let is_gif = att
                .full_media
                .as_ref()
                .or(att.thumbnail.as_ref())
                .and_then(|k| k.extension())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("gif"));
            if is_gif {
                CardMediaKind::AnimatedGif
            } else {
                CardMediaKind::StaticImage
            }
        }
    }
}

fn unified_feed_est_inner_width(
    vp_w: f32,
    h_pad: f32,
    card_width_mode: CardWidthMode,
    max_card_width: f32,
) -> f32 {
    let avail_outer = (vp_w - h_pad * 2.0).max(188.0);
    let max_outer = if matches!(card_width_mode, CardWidthMode::Expand) || max_card_width <= 0.0 {
        avail_outer
    } else {
        avail_outer.min(max_card_width).max(188.0)
    };
    (max_outer - 28.0).max(160.0)
}

fn unified_feed_header_text(item: &FeedItem) -> String {
    match (&item.author, &item.title) {
        (Some(a), Some(t)) if !t.is_empty() => format!("{a} — {t}"),
        (None, Some(t)) if !t.is_empty() => t.clone(),
        (Some(a), _) => a.clone(),
        _ => item.source_label.clone(),
    }
}

fn unified_feed_sub_header_lines(item: &FeedItem) -> Vec<String> {
    let mut lines = item.sub_headers.clone();
    if item.media_layout == FeedMediaLayout::SideBySideThumbs {
        for att in &item.media {
            if let Some(ref info) = att.file_info
                && !info.trim().is_empty()
            {
                lines.push(info.clone());
            }
        }
    }
    lines
}

fn unified_feed_state_hash(
    newest_first: bool,
    media_only: bool,
    items: &[FeedItem],
    highlight_query: Option<&str>,
    expansion_hash: u64,
    sub_focus: Option<u8>,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    newest_first.hash(&mut hasher);
    media_only.hash(&mut hasher);
    items.len().hash(&mut hasher);
    highlight_query.hash(&mut hasher);
    expansion_hash.hash(&mut hasher);
    sub_focus.hash(&mut hasher);
    let mut content_mix: u64 = 0;
    for (i, it) in items.iter().enumerate() {
        let media_ready_bits: u64 = it
            .media
            .iter()
            .enumerate()
            .fold(0u64, |acc, (mi, m)| {
                let t_bit = u64::from(m.thumbnail.is_some()) << ((mi * 2) & 62);
                let f_bit = u64::from(m.full_media.is_some()) << (((mi * 2) + 1) & 62);
                acc ^ t_bit ^ f_bit
            });
        let len_sig = (it.body_summary.len() as u64)
            ^ ((it.title.as_deref().map_or(0, str::len) as u64) << 16)
            ^ ((u64::from(it.thumbnail_path.is_some())) << 32)
            ^ ((it.media.len() as u64) << 36)
            ^ media_ready_bits.rotate_left(7);
        content_mix = content_mix.wrapping_add(len_sig.rotate_left((i & 63) as u32));
    }
    content_mix.hash(&mut hasher);
    hasher.finish()
}

fn unified_feed_stub_subject(item: &FeedItem) -> String {
    if let Some(ref handle) = item.handle_or_subtitle
        && !handle.is_empty()
    {
        format!("{} {} · {handle}", item.plugin_badge, item.source_label)
    } else if let Some(ref author) = item.author
        && !author.is_empty()
    {
        format!("{} {} · {author}", item.plugin_badge, item.source_label)
    } else {
        format!("{} {}", item.plugin_badge, item.source_label)
    }
}

fn build_feed_item_card_spec<'a>(
    item: &'a FeedItem,
    stub_reason: Option<&'a str>,
    is_matched: bool,
    uf_stream: &scry_core::VirtualStream<u8>,
    media_store: &scry_runtime::MediaStore,
    est_inner_w: f32,
    max_exp_h: f32,
) -> UniversalCardSpec<'a> {
    let badge_str = format!("{} {}", item.plugin_badge, item.source_label);
    let item_key = item.stable_u64_key();
    if let Some(reason) = stub_reason
        && !uf_stream.is_filter_stub_expanded(item_key)
    {
        let stub_spec = CollapsedCardStubSpec::new(
            unified_feed_stub_subject(item),
            Some(Cow::Borrowed(reason)),
        );
        return UniversalCardSpec::from_collapsed_stub(&stub_spec, 1.0, 12.0.into(), is_matched);
    }

    let mut header_items = vec![
        HeaderItemSpec {
            label: Cow::Borrowed("☐"),
            font_size: 11.0,
            horizontal_padding: 8.0,
        },
        HeaderItemSpec {
            label: Cow::Owned(badge_str),
            font_size: 11.0,
            horizontal_padding: 12.0,
        },
    ];
    if let Some(ref handle) = item.handle_or_subtitle {
        if let Some(ref a) = item.author
            && !a.is_empty()
        {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed(a.as_str()),
                font_size: 13.5,
                horizontal_padding: 0.0,
            });
        }
        if !handle.is_empty() {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed(handle.as_str()),
                font_size: 12.5,
                horizontal_padding: 0.0,
            });
        }
        if let Some(ref t) = item.title
            && !t.is_empty()
        {
            header_items.push(HeaderItemSpec {
                label: Cow::Borrowed(t.as_str()),
                font_size: 13.5,
                horizontal_padding: 0.0,
            });
        }
    } else {
        header_items.push(HeaderItemSpec {
            label: Cow::Owned(unified_feed_header_text(item)),
            font_size: 13.5,
            horizontal_padding: 0.0,
        });
    }
    if !item.timestamp_display.is_empty() {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed(&item.timestamp_display),
            font_size: 11.5,
            horizontal_padding: 0.0,
        });
    }
    for hb in &item.header_badges {
        header_items.push(HeaderItemSpec {
            label: Cow::Borrowed(hb.as_str()),
            font_size: 11.0,
            horizontal_padding: 12.0,
        });
    }

    let sub_lines = unified_feed_sub_header_lines(item);
    let sub_header_texts: Vec<Cow<'a, str>> = sub_lines.into_iter().map(Cow::Owned).collect();

    let eff_media = item.effective_media();
    let media_items: Vec<CardMediaSpec> = if eff_media.is_empty() {
        Vec::new()
    } else if item.media_layout == FeedMediaLayout::PostBodyGrid {
        let mut grid = CardMediaGrid::for_item(item_key)
            .layout_bounds(est_inner_w, max_exp_h)
            .after_body(true);
        for (t_idx, att) in eff_media.iter().take(MAX_CARD_MEDIA_GRID_TILES).enumerate() {
            let ti = t_idx as u8;
            let exp = uf_stream.media_expansion_mode(item_key, uf_tile_sub_key(ti).as_ref());
            let blurred =
                att.sensitive_blurred && !uf_stream.is_sensitive_revealed(item_key, Some(&ti));
            grid = grid.push_tile(
                CardMediaGridTile::new()
                    .thumbnail_maybe(att.thumbnail.clone())
                    .full_media_maybe(att.full_media.clone())
                    .thumbnail_dims(att.thumb_dims)
                    .natural_dims(att.natural_dims)
                    .kind(att.kind)
                    .expansion_mode(exp)
                    .sensitive_blurred(blurred),
            );
        }
        UniversalCardSpec::media_items_from_single(grid.resolve_spec(media_store))
    } else {
        eff_media
            .iter()
            .enumerate()
            .map(|(att_idx, att)| {
                let ti = att_idx.min(u8::MAX as usize) as u8;
                let exp = uf_stream.media_expansion_mode(item_key, uf_tile_sub_key(ti).as_ref());
                let full_or_thumb = att.full_media.clone().or_else(|| att.thumbnail.clone());
                CardMedia::for_item_attachment(item_key, att_idx)
                    .thumbnail_maybe(att.thumbnail.clone())
                    .full_media_maybe(full_or_thumb)
                    .thumbnail_dims(att.thumb_dims)
                    .natural_dims(att.natural_dims)
                    .kind(uf_attachment_card_media_kind(att))
                    .max_thumbnail_box(UNIFIED_FEED_THUMB_MAX_BOX)
                    .expansion_mode(exp)
                    .layout_bounds(est_inner_w, max_exp_h)
                    .resolve_spec(media_store)
            })
            .collect()
    };

    let mut extra_children_height = 0.0_f32;
    let mut min_inner_width = 0.0_f32;
    if let Some(ref qc) = item.quoted_card {
        let lines = (qc.body_text.chars().count() / 68).clamp(1, 6) as f32;
        extra_children_height += 36.0 + lines * 18.0;
        min_inner_width = min_inner_width.max(300.0);
    }

    let (footer_min_width, footer_height) = if item.footer_badges.is_empty() {
        (0.0, 0.0)
    } else {
        let pills_w: f32 = item
            .footer_badges
            .iter()
            .map(|s| (s.chars().count() as f32) * 6.8 + 16.0)
            .sum::<f32>()
            + (item.footer_badges.len().saturating_sub(1) as f32) * 8.0;
        (pills_w.min(360.0), 22.0)
    };

    UniversalCardSpec {
        header_items,
        right_header_items: vec![HeaderItemSpec {
            label: Cow::Borrowed("Open →"),
            font_size: 12.0,
            horizontal_padding: 16.0,
        }],
        is_matched,
        sub_header_texts,
        media_items,
        body_text: (!item.body_summary.is_empty()).then_some(Cow::Borrowed(&item.body_summary)),
        extra_children_height,
        footer_min_width,
        footer_height,
        min_inner_width,
        ..UniversalCardSpec::default()
    }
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
    let (body_pt, _, _, title_pt) = crate::theme::ui_chrome_font_sizes(ui);
    let ui_font_scale = body_pt / 13.0;

    // Container Feed Toolbar
    let mut filter_buf = surface_vm.filter_query.clone();
    let mut filter_changed: Option<String> = None;
    let mut toggle_sort = false;
    let mut toggle_media_only = false;
    let mut toggle_selected_only = false;
    let mut clear_selected = false;
    let mut refresh_clicked = false;
    let mut add_child = false;
    let title_str = if child_tab_count > 0 {
        format!("📁 {folder_title} ({child_tab_count} tabs)")
    } else {
        format!("📁 {folder_title}")
    };
    Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(title_str)
                        .size(title_pt + 1.0)
                        .strong()
                        .color(p.text_primary),
                );
                universal_card_pill(ui, &format!("{} items", feed_items.len()), &p);
                if ui.selectable_label(media_only, "🖼 Media Only").clicked() {
                    toggle_media_only = true;
                }
                if selected_count > 0 || selected_only {
                    if ui
                        .selectable_label(selected_only, format!("☑ Selected ({selected_count})"))
                        .clicked()
                    {
                        toggle_selected_only = true;
                    }
                    if ui.small_button("✕ Clear").clicked() {
                        clear_selected = true;
                    }
                }
                let sort_label = if newest_first {
                    "Sort: Newest"
                } else {
                    "Sort: Oldest"
                };
                if ui.small_button(sort_label).clicked() {
                    toggle_sort = true;
                }
                if ui.small_button("↻ Refresh").clicked() {
                    refresh_clicked = true;
                }
                let flt_resp = ui.add(
                    egui::TextEdit::singleline(&mut filter_buf)
                        .hint_text("Filter (/regex/i)…")
                        .desired_width(160.0),
                );
                if flt_resp.changed() {
                    filter_changed = Some(filter_buf);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("+ New Child Tab").clicked() {
                        add_child = true;
                    }
                });
            });
        });

    if let Some(new_filter) = filter_changed {
        let _ = shell.dispatch_shell(ShellAction::SetUnifiedFeedFilterQuery {
            container_id,
            query: new_filter,
        });
        if let Some(uf) = shell.feed_ui.get_mut(container_id) {
            uf.reset_virtual_list();
        }
        return;
    }

    if toggle_selected_only {
        let _ = shell.dispatch_shell(ShellAction::ToggleUnifiedFeedSelectedOnly { container_id });
        if let Some(uf) = shell.feed_ui.get_mut(container_id) {
            uf.reset_virtual_list();
        }
        return;
    }
    if clear_selected {
        let _ = shell.dispatch_shell(ShellAction::ClearUnifiedFeedSelection { container_id });
        if let Some(uf) = shell.feed_ui.get_mut(container_id) {
            uf.reset_virtual_list();
        }
        return;
    }
    if toggle_media_only {
        let _ = shell.core.settings_mut().toggle_feed_media_only();
        if let Some(uf) = shell.feed_ui.get_mut(container_id) {
            uf.reset_virtual_list();
        }
        return;
    }
    if toggle_sort {
        let _ = shell.core.settings_mut().toggle_feed_sort_order();
        if let Some(uf) = shell.feed_ui.get_mut(container_id) {
            uf.reset_virtual_list();
        }
        return;
    }
    if refresh_clicked {
        let _ = shell.dispatch_shell(ShellAction::UnifiedFeedStreamAction {
            container_id,
            action_id: scry_core::STREAM_ACTION_REFRESH.to_string(),
        });
        return;
    }
    if add_child {
        open_new_child_tab_in_container(shell, wid, container_id);
        return;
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
    let max_exp_h = (vp_h * 0.82).clamp(200.0, 560.0);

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

    let mut mounted_media_rects: Vec<(u64, Vec<egui::Rect>)> = Vec::new();
    uf_state.set_smooth_keyboard_scrolling(view_ctx.smooth_keyboard_scrolling);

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
            let spec = build_feed_item_card_spec(
                item,
                collapsed_stub_reasons.get(&item_key).map(String::as_str),
                is_matched,
                &stream_snapshot,
                media_store,
                est_inner_w,
                max_exp_h,
            );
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
            let stub_reason = collapsed_stub_reasons.get(&item_key);
            let badge_str = format!("{} {}", item.plugin_badge, item.source_label);
            let spec = build_feed_item_card_spec(
                item,
                stub_reason.map(String::as_str),
                is_matched,
                &stream_snapshot,
                media_store,
                est_inner_w,
                max_exp_h,
            );

            if let Some(reason) = stub_reason
                && !stream_snapshot.is_filter_stub_expanded(item_key)
            {
                let stub_spec = CollapsedCardStubSpec::new(
                    unified_feed_stub_subject(item),
                    Some(Cow::Borrowed(reason.as_str())),
                );
                let c_resp = UniversalCard::new(idx, &p)
                    .id(unified_feed_card_id(container_id, idx))
                    .width_mode(card_width_mode, max_card_width, Some(&spec))
                    .focused(is_focused)
                    .matched(is_matched)
                    .collapsed_stub(stub_spec)
                    .show(row_ui);
                if c_resp.stub_toggle_clicked {
                    toggled_stub_key = Some((idx, item_key));
                } else if c_resp.clicked {
                    clicked_focus_idx = Some((idx, None));
                }
                return (
                    item_key,
                    CardSlotRects {
                        card_rect: c_resp.card_rect,
                        body_rect: c_resp.body_rect,
                        media_rect: c_resp.media_rect,
                    },
                );
            }

            let semantic_border = if item.is_highlighted {
                Some((p.accent_orange, 2.0))
            } else if item.is_unread {
                Some((p.accent, 1.5))
            } else {
                None
            };

            let mut inner_media_acted = false;
            let inner_media_acted_cell = std::cell::Cell::new(false);
            let grid_toggle_cell: std::cell::Cell<Option<(usize, u64, u8)>> =
                std::cell::Cell::new(None);
            let grid_zoom_cell: std::cell::Cell<Option<(usize, u64, u8)>> =
                std::cell::Cell::new(None);
            let grid_reveal_cell: std::cell::Cell<Option<(u64, u8)>> =
                std::cell::Cell::new(None);
            let play_ext_cell: std::cell::Cell<Option<(String, bool)>> =
                std::cell::Cell::new(None);
            let quoted_open_cell: std::cell::Cell<Option<(TabId, String, CrossUrlMode)>> =
                std::cell::Cell::new(None);
            let grid_tile_rects_cell: std::cell::RefCell<Vec<egui::Rect>> =
                std::cell::RefCell::new(Vec::new());

            let is_selected = stream_snapshot.is_card_selected(item_key);
            let mut card = UniversalCard::new(idx, &p)
                .id(unified_feed_card_id(container_id, idx))
                .width_mode(card_width_mode, max_card_width, Some(&spec))
                .focused(is_focused)
                .matched(is_matched)
                .semantic_border(semantic_border)
                .selectable(is_selected)
                .expanded_filter_stub(stub_reason.is_some())
                .sense_click(true)
                .sense_middle_click(true)
                .header_left(|ui| {
                    let pill_resp = universal_card_clickable_pill(ui, &badge_str, &p);
                    if pill_resp.clicked() {
                        focus_child_tab = Some(item.source_tab_id);
                    }
                    if let Some(ref handle) = item.handle_or_subtitle {
                        if let Some(ref a) = item.author
                            && !a.is_empty()
                        {
                            ui.label(
                                RichText::new(a)
                                    .size(13.5)
                                    .color(p.text_primary)
                                    .strong(),
                            );
                        }
                        if !handle.is_empty() {
                            ui.label(
                                RichText::new(handle)
                                    .size(12.5)
                                    .color(p.text_secondary),
                            );
                        }
                        if let Some(ref t) = item.title
                            && !t.is_empty()
                        {
                            ui.label(RichText::new(t).size(13.5).color(p.accent).strong());
                        }
                    } else {
                        let header_str = unified_feed_header_text(item);
                        ui.label(RichText::new(&header_str).size(13.5).color(p.accent).strong());
                    }
                    if !item.timestamp_display.is_empty() {
                        ui.label(
                            RichText::new(&item.timestamp_display)
                                .size(11.5)
                                .color(p.text_muted),
                        );
                    }
                    for hb in &item.header_badges {
                        universal_card_pill(ui, hb, &p);
                    }
                })
                .header_right(|ui| {
                    let open_resp = universal_card_action_button(ui, "Open →", true, &p);
                    if open_resp.clicked() {
                        open_url = Some((
                            item.source_tab_id,
                            item.target_url.clone(),
                            CrossUrlMode::OpenChild,
                        ));
                    } else if open_resp.middle_clicked() {
                        crate::universal_card::mark_middle_press_consumed(ui.ctx());
                        open_url = Some((
                            item.source_tab_id,
                            item.target_url.clone(),
                            CrossUrlMode::OpenChildBackground,
                        ));
                    }
                });

            for sub_line in unified_feed_sub_header_lines(item) {
                card = card.push_sub_header(move |ui| {
                    ui.label(RichText::new(sub_line).size(11.5).color(p.text_secondary));
                });
            }

            if !item.body_summary.is_empty() {
                let body_ranges = if is_matched && !highlight_matcher.is_empty() {
                    highlight_matcher.find_ranges(&item.body_summary)
                } else {
                    Vec::new()
                };
                card = card.body(move |ui| {
                    if !body_ranges.is_empty() {
                        let mut job = egui::text::LayoutJob::default();
                        let font_id = egui::FontId::proportional(13.0);
                        let line_height = Some(crate::theme::body_line_height(13.0));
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
                            if r.start > cursor {
                                job.append(&item.body_summary[cursor..r.start], 0.0, base_fmt.clone());
                            }
                            job.append(&item.body_summary[r.start..r.end], 0.0, hl_fmt.clone());
                            cursor = r.end;
                        }
                        if cursor < item.body_summary.len() {
                            job.append(&item.body_summary[cursor..], 0.0, base_fmt);
                        }
                        ui.add(Label::new(job).selectable(true));
                    } else {
                        ui.add(
                            Label::new(
                                RichText::new(&item.body_summary)
                                    .size(13.0)
                                    .line_height(Some(crate::theme::body_line_height(13.0)))
                                    .color(p.text_primary),
                            )
                            .selectable(true),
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
                    let fallback_target_url = item.target_url.clone();
                    let stream_for_grid = &stream_snapshot;
                    card = card.media_after_body(move |ui| {
                        let avail_w = ui.available_width().max(160.0);
                        let mut grid = CardMediaGrid::for_item(item_key)
                            .tab_id(is_private.then_some(container_id))
                            .layout_bounds(avail_w, max_exp_h)
                            .after_body(true);
                        for (t_idx, att) in
                            eff_owned.iter().take(MAX_CARD_MEDIA_GRID_TILES).enumerate()
                        {
                            let tile_u8 = t_idx as u8;
                            let exp = stream_for_grid
                                .media_expansion_mode(item_key, uf_tile_sub_key(tile_u8).as_ref());
                            let blurred = att.sensitive_blurred
                                && !stream_for_grid
                                    .is_sensitive_revealed(item_key, Some(&tile_u8));
                            let is_sub =
                                is_focused && stream_for_grid.sub_focus == Some(tile_u8);
                            grid = grid.push_tile(
                                CardMediaGridTile::new()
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
                        if let Ok(mut tr) = tile_rects_ref.try_borrow_mut() {
                            tr.extend(g_resp.tiles.iter().map(|t| t.rect));
                        }
                        for t_resp in g_resp.tiles {
                            let ti = t_resp.tile_index as u8;
                            if t_resp.reveal_sensitive_clicked {
                                inner_acted_ref.set(true);
                                reveal_ref.set(Some((item_key, ti)));
                            } else if t_resp.toggle_zoom_clicked {
                                inner_acted_ref.set(true);
                                zoom_ref.set(Some((idx, item_key, ti)));
                            } else if t_resp.clicked {
                                inner_acted_ref.set(true);
                                if let Some(att) = eff_owned.get(t_resp.tile_index)
                                    && att.kind == CardMediaTileKind::Video
                                {
                                    if let Some(p_disk) = att
                                        .full_media
                                        .as_ref()
                                        .and_then(|k| k.as_disk_path())
                                        .filter(|p_disk| p_disk.is_file())
                                    {
                                        play_ref.set(Some((
                                            p_disk.to_string_lossy().into_owned(),
                                            true,
                                        )));
                                    } else {
                                        play_ref.set(Some((
                                            att.external_url
                                                .clone()
                                                .unwrap_or_else(|| fallback_target_url.clone()),
                                            false,
                                        )));
                                    }
                                } else {
                                    toggle_ref.set(Some((idx, item_key, ti)));
                                }
                            }
                        }
                    });
                } else {
                    let eff_owned: Vec<FeedMediaAttachment> = eff_media.into_owned();
                    let multi_count = eff_owned.len();
                    let inner_w = est_inner_w.min((row_ui.available_width() - 28.0).max(160.0));
                    for (att_idx, att) in eff_owned.into_iter().enumerate() {
                        let tile_u8 = att_idx.min(u8::MAX as usize) as u8;
                        let exp = stream_snapshot
                            .media_expansion_mode(item_key, uf_tile_sub_key(tile_u8).as_ref());
                        let full_or_thumb =
                            att.full_media.clone().or_else(|| att.thumbnail.clone());
                        let cm = CardMedia::for_item_attachment(item_key, att_idx)
                            .tab_id(is_private.then_some(container_id))
                            .thumbnail_maybe(att.thumbnail.clone())
                            .full_media_maybe(full_or_thumb)
                            .thumbnail_dims(att.thumb_dims)
                            .natural_dims(att.natural_dims)
                            .kind(uf_attachment_card_media_kind(&att))
                            .max_thumbnail_box(UNIFIED_FEED_THUMB_MAX_BOX)
                            .expansion_mode(exp)
                            .image_scaling_mode(view_ctx.image_scaling_mode)
                            .layout_bounds(inner_w, max_exp_h);
                        let push_down = cm.should_push_down(media_store);
                        let is_active_slot = multi_count > 1
                            && is_focused
                            && stream_snapshot.sub_focus == Some(tile_u8);
                        let inner_acted_ref = &inner_media_acted_cell;
                        let toggle_ref = &grid_toggle_cell;
                        let zoom_ref = &grid_zoom_cell;
                        let play_ref = &play_ext_cell;
                        let fallback_target_url = item.target_url.clone();
                        let att_kind = att.kind;
                        let att_full = att.full_media.clone();
                        let att_ext_url = att.external_url.clone();
                        card = card.push_media_item(push_down, is_active_slot, move |ui| {
                            let m_resp = cm.show(ui, media_store, &p);
                            if m_resp.toggle_zoom_clicked {
                                inner_acted_ref.set(true);
                                zoom_ref.set(Some((idx, item_key, tile_u8)));
                            } else if m_resp.toggle_expand_clicked {
                                inner_acted_ref.set(true);
                                if att_kind == CardMediaTileKind::Video {
                                    if let Some(p_disk) = att_full
                                        .as_ref()
                                        .and_then(|k| k.as_disk_path())
                                        .filter(|p_disk| p_disk.is_file())
                                    {
                                        play_ref.set(Some((
                                            p_disk.to_string_lossy().into_owned(),
                                            true,
                                        )));
                                    } else {
                                        play_ref.set(Some((
                                            att_ext_url
                                                .unwrap_or_else(|| fallback_target_url.clone()),
                                            false,
                                        )));
                                    }
                                } else {
                                    toggle_ref.set(Some((idx, item_key, tile_u8)));
                                }
                            }
                        });
                    }
                }
            }

            if let Some(ref qc) = item.quoted_card {
                let q_author = qc.author_label.clone();
                let q_body = qc.body_text.clone();
                let q_target = if qc.target_url.trim().is_empty() {
                    item.target_url.clone()
                } else {
                    qc.target_url.clone()
                };
                let src_tid = item.source_tab_id;
                let q_open_ref = &quoted_open_cell;
                card = card.extra_children(move |ui| {
                    let resp = Frame::NONE
                        .fill(p.bg_surface)
                        .stroke(Stroke::new(1.0, p.border_color))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(
                                RichText::new(&q_author)
                                    .size(12.0)
                                    .color(p.text_primary)
                                    .strong(),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(&q_body)
                                    .size(12.5)
                                    .color(p.text_secondary),
                            );
                        })
                        .response
                        .interact(egui::Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand);
                    note_inner_response_consumption(ui.ctx(), &resp);
                    if resp.clicked() {
                        q_open_ref.set(Some((src_tid, q_target.clone(), CrossUrlMode::OpenChild)));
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

            let c_resp = card.show(row_ui);
            inner_media_acted |= inner_media_acted_cell.get();
            if let Some(q_open) = quoted_open_cell.take() {
                inner_media_acted = true;
                open_url = Some(q_open);
            }
            if let Some(rev) = grid_reveal_cell.take() {
                media_reveal_item = Some(rev);
            }
            if let Some(zm) = grid_zoom_cell.take() {
                media_zoom_item = Some(zm);
            }
            if let Some(tg) = grid_toggle_cell.take() {
                media_toggle_item = Some(tg);
            }
            if let Some(pl) = play_ext_cell.take() {
                play_external_media = Some(pl);
            }
            if c_resp.stub_toggle_clicked {
                toggled_stub_key = Some((idx, item_key));
            }
            if c_resp.selection_toggled {
                toggled_selection_key = Some(item_key);
            }
            if let Some(att_idx) = c_resp.attachment_clicked {
                clicked_focus_idx = Some((idx, Some(att_idx.min(u8::MAX as usize) as u8)));
            } else if !inner_media_acted && c_resp.clicked {
                clicked_focus_idx = Some((idx, None));
            }
            if c_resp.middle_clicked {
                open_url = Some((
                    item.source_tab_id,
                    item.target_url.clone(),
                    CrossUrlMode::OpenChildBackground,
                ));
            }

            let grid_rects = grid_tile_rects_cell.into_inner();
            if !grid_rects.is_empty() {
                mounted_media_rects.push((item_key, grid_rects));
            } else if !c_resp.media_slot_rects.is_empty() {
                mounted_media_rects.push((item_key, c_resp.media_slot_rects));
            }

            (
                item_key,
                CardSlotRects {
                    card_rect: c_resp.card_rect,
                    body_rect: c_resp.body_rect,
                    media_rect: c_resp.media_rect,
                },
            )
        },
    );

    for (ikey, rects) in mounted_media_rects {
        uf_state.record_media_attachment_rects(ikey, None, &rects);
    }

    if let Some((idx, sub_opt)) = clicked_focus_idx {
        let _ = uf_state.stream.set_focus(idx, sub_opt);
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
                    .filter(|_| !job.stream.is_filter_stub_expanded(item_key));
                let mut spec = build_feed_item_card_spec(
                    item,
                    stub_reason.map(String::as_str),
                    false,
                    &job.stream,
                    media_store,
                    est_inner_w,
                    max_exp_h,
                );
                spec.right_header_items.clear();
                if !spec.header_items.is_empty() {
                    spec.header_items.remove(0);
                }

                if let Some(reason) = stub_reason {
                    let stub_spec = CollapsedCardStubSpec::new(
                        unified_feed_stub_subject(item),
                        Some(Cow::Borrowed(reason.as_str())),
                    );
                    UniversalCard::new(idx, &p)
                        .width_mode(job.card_width_mode, job.max_card_width, Some(&spec))
                        .font_scale(font_scale)
                        .for_screenshot(true)
                        .collapsed_stub(stub_spec)
                        .show(ui);
                    continue;
                }

                let badge_str = format!("{} {}", item.plugin_badge, item.source_label);
                let semantic_border = if item.is_highlighted {
                    Some((p.accent_orange, 2.0))
                } else {
                    None
                };

                let mut card = UniversalCard::new(idx, &p)
                    .width_mode(job.card_width_mode, job.max_card_width, Some(&spec))
                    .font_scale(font_scale)
                    .for_screenshot(true)
                    .semantic_border(semantic_border)
                    .header_left(|ui| {
                        universal_card_pill(ui, &badge_str, &p);
                        if let Some(ref handle) = item.handle_or_subtitle {
                            if let Some(ref a) = item.author
                                && !a.is_empty()
                            {
                                ui.label(
                                    RichText::new(a)
                                        .size(13.5 * font_scale)
                                        .color(p.text_primary)
                                        .strong(),
                                );
                            }
                            if !handle.is_empty() {
                                ui.label(
                                    RichText::new(handle)
                                        .size(12.5 * font_scale)
                                        .color(p.text_secondary),
                                );
                            }
                            if let Some(ref t) = item.title
                                && !t.is_empty()
                            {
                                ui.label(
                                    RichText::new(t)
                                        .size(13.5 * font_scale)
                                        .color(p.accent)
                                        .strong(),
                                );
                            }
                        } else {
                            let header_str = unified_feed_header_text(item);
                            ui.label(
                                RichText::new(&header_str)
                                    .size(13.5 * font_scale)
                                    .color(p.accent)
                                    .strong(),
                            );
                        }
                        if !item.timestamp_display.is_empty() {
                            ui.label(
                                RichText::new(&item.timestamp_display)
                                    .size(11.5 * font_scale)
                                    .color(p.text_muted),
                            );
                        }
                        for hb in &item.header_badges {
                            universal_card_pill(ui, hb, &p);
                        }
                    });

                for sub_line in unified_feed_sub_header_lines(item) {
                    card = card.push_sub_header(move |ui| {
                        ui.label(
                            RichText::new(sub_line)
                                .size(11.5 * font_scale)
                                .color(p.text_secondary),
                        );
                    });
                }

                if !item.body_summary.is_empty() {
                    card = card.body(|ui| {
                        ui.add(
                            Label::new(
                                RichText::new(&item.body_summary)
                                    .size(13.0 * font_scale)
                                    .line_height(Some(crate::theme::body_line_height(
                                        13.0 * font_scale,
                                    )))
                                    .color(p.text_primary),
                            )
                            .selectable(false),
                        );
                    });
                }

                let eff_media = item.effective_media();
                if !eff_media.is_empty() {
                    if item.media_layout == FeedMediaLayout::PostBodyGrid {
                        let eff_owned: Vec<FeedMediaAttachment> = eff_media.into_owned();
                        let stream_for_grid = &job.stream;
                        card = card.media_after_body(move |ui| {
                            let avail_w = ui.available_width().max(160.0);
                            let mut grid = CardMediaGrid::for_item(item_key)
                                .layout_bounds(avail_w, max_exp_h)
                                .after_body(true);
                            for (t_idx, att) in
                                eff_owned.iter().take(MAX_CARD_MEDIA_GRID_TILES).enumerate()
                            {
                                let tile_u8 = t_idx as u8;
                                let exp = stream_for_grid.media_expansion_mode(
                                    item_key,
                                    uf_tile_sub_key(tile_u8).as_ref(),
                                );
                                let blurred = att.sensitive_blurred
                                    && !stream_for_grid
                                        .is_sensitive_revealed(item_key, Some(&tile_u8));
                                grid = grid.push_tile(
                                    CardMediaGridTile::new()
                                        .thumbnail_maybe(att.thumbnail.clone())
                                        .full_media_maybe(att.full_media.clone())
                                        .thumbnail_dims(att.thumb_dims)
                                        .natural_dims(att.natural_dims)
                                        .kind(att.kind)
                                        .expansion_mode(exp)
                                        .sensitive_blurred(blurred),
                                );
                            }
                            let _ = grid.show(ui, media_store, &p);
                        });
                    } else {
                        let eff_owned: Vec<FeedMediaAttachment> = eff_media.into_owned();
                        let inner_w = est_inner_w.min((ui.available_width() - 28.0).max(160.0));
                        for (att_idx, att) in eff_owned.into_iter().enumerate() {
                            let tile_u8 = att_idx.min(u8::MAX as usize) as u8;
                            let exp = job
                                .stream
                                .media_expansion_mode(item_key, uf_tile_sub_key(tile_u8).as_ref());
                            let full_or_thumb =
                                att.full_media.clone().or_else(|| att.thumbnail.clone());
                            let cm = CardMedia::for_item_attachment(item_key, att_idx)
                                .thumbnail_maybe(att.thumbnail.clone())
                                .full_media_maybe(full_or_thumb)
                                .thumbnail_dims(att.thumb_dims)
                                .natural_dims(att.natural_dims)
                                .kind(uf_attachment_card_media_kind(&att))
                                .max_thumbnail_box(UNIFIED_FEED_THUMB_MAX_BOX)
                                .expansion_mode(exp)
                                .layout_bounds(inner_w, max_exp_h)
                                .for_screenshot(true);
                            let push_down = cm.should_push_down(media_store);
                            card = card.push_media_item(push_down, false, move |ui| {
                                let _ = cm.show(ui, media_store, &p);
                            });
                        }
                    }
                }

                if let Some(ref qc) = item.quoted_card {
                    let q_author = qc.author_label.clone();
                    let q_body = qc.body_text.clone();
                    card = card.extra_children(move |ui| {
                        Frame::NONE
                            .fill(p.bg_surface)
                            .stroke(Stroke::new(1.0, p.border_color))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(
                                    RichText::new(&q_author)
                                        .size(12.0 * font_scale)
                                        .color(p.text_primary)
                                        .strong(),
                                );
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(&q_body)
                                        .size(12.5 * font_scale)
                                        .color(p.text_secondary),
                                );
                            });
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

                let _ = card.show(ui);
            }
        });
}

fn mode_button(ui: &mut egui::Ui, label: &str, active: bool, p: &AppPalette) -> bool {
    let txt = if active {
        RichText::new(label).size(12.0).color(p.accent).strong()
    } else {
        RichText::new(label).size(12.0).color(p.text_secondary)
    };
    ui.small_button(txt).clicked()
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
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("📁 {folder_title}"))
                                .size(body_pt + 5.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new(format!("({} items)", child_rows.len()))
                                .size(ctrl_pt)
                                .color(p.text_muted),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("+ New Child Tab").clicked() {
                                add_child = true;
                            }
                        });
                    });
                    ui.add_space(10.0);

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
                                        ui.label(RichText::new(&row_model.icon).size(body_pt));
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
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui.small_button("✕").clicked() {
                                                    close_child = Some(cid);
                                                }
                                                if ui.small_button("Open").clicked() {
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
