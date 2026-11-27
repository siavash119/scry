//! Built-in `Blank`, `Container` (`FolderOverview` / `UnifiedFeed` / `PluginMerged`), Dormant
//! Plugin, and Unclaimed URL views for `bough-egui`.

use std::borrow::Cow;
use std::hash::{Hash, Hasher};

use bough_core::{
    CardMediaSpec, CardWidthMode, ContainerViewMode, FeedItem, HeaderItemSpec, RouteMeta,
    ShellTabKind, TabId, TabModifyOp, UniversalCardSpec, VIRTUAL_STREAM_CARD_SPACING,
    clamp_stream_item_key, compute_universal_card_geometry, is_within_geometry_lookahead,
    matching_feed_item_indices, sort_feed_items_chronologically,
};
use bough_runtime::{
    CrossUrlMode, CrossUrlRequest, RuntimeWindowId, ScrollAlignMode, ScrollOp, ScrollSlot,
    ShellAction, collect_view_descendants,
};
use egui::{Align, CornerRadius, Frame, Id, Label, Layout, Margin, RichText, ScrollArea, Stroke};

use crate::media::CardMedia;
use crate::plugin::EguiViewContext;
use crate::shell::BrowserShell;
use crate::theme::{AppPalette, EguiTextMeasurer};
use crate::universal_card::{
    UniversalCard, universal_card_action_button, universal_card_clickable_pill, universal_card_pill,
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
    Id::unique(("bough_unified_feed_card", container_id, index))
}

pub fn ui_blank_tab(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    is_private: bool,
    url_hint: &str,
    palette: &AppPalette,
) {
    let p = *palette;
    let heading = if is_private {
        "🕶️ Private Tab"
    } else {
        "New Tab"
    };
    let subtitle = if is_private {
        "Ephemeral session — closed tabs stay out of persistent history."
    } else {
        url_hint
    };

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
                    ui.label(RichText::new(heading).size(22.0).color(p.text_primary));
                    ui.add_space(4.0);
                    ui.label(RichText::new(subtitle).size(13.0).color(p.text_secondary));
                    ui.add_space(12.0);
                    if ui.button("Open URL Bar").clicked() {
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
    plugin_name: &str,
    tab_title: &str,
    palette: &AppPalette,
) {
    let p = *palette;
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
                        RichText::new("⏸ Dormant Tab")
                            .size(20.0)
                            .color(p.accent_orange),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "Plugin \"{plugin_name}\" ({plugin_id}) is currently disabled"
                        ))
                        .size(15.0)
                        .color(p.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "\"{tab_title}\" is preserved in your tab tree and will resume as soon as the plugin is re-enabled."
                        ))
                        .size(13.0)
                        .color(p.text_secondary),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui.button("Enable Plugin").clicked() {
                            enable_clicked = true;
                        }
                        if ui.button("Manage Plugins").clicked() {
                            manage_clicked = true;
                        }
                    });
                });
            });
    });

    if enable_clicked {
        let out = shell.core.settings_mut().set_plugin_enabled(plugin_id, true);
        let fx = shell.core.apply_settings_outcome(out);
        shell.apply_host_effects(fx);
    } else if manage_clicked {
        shell.open_settings(Some("plugins"));
    }
}

pub fn ui_unclaimed_url_tab(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    url: &str,
    palette: &AppPalette,
) {
    let p = *palette;
    let has_fallback = shell
        .core
        .settings()
        .fallback_browser_command
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let is_standalone = shell.core.settings().profile().is_standalone;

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
                        RichText::new("🌐 Unclaimed External Link")
                            .size(20.0)
                            .color(p.text_primary),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("No enabled plugin claims: {url}"))
                            .size(14.0)
                            .color(p.text_secondary),
                    );
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("Configure an explicit fallback browser command in Settings to open unclaimed links safely.")
                            .size(12.0)
                            .color(p.text_muted),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if has_fallback && ui.button("Open in Fallback Browser").clicked() {
                            open_fallback = true;
                        }
                        if ui.button("Configure Fallback Browser").clicked() {
                            open_privacy = true;
                        }
                        if !is_standalone && ui.button("Manage Plugins").clicked() {
                            open_plugins = true;
                        }
                    });
                });
            });
    });

    if open_fallback {
        let _ = shell.dispatch_shell(ShellAction::CrossUrl(CrossUrlRequest {
            source_tab: None,
            url: url.to_string(),
            mode: CrossUrlMode::ForceExternal,
        }));
    } else if open_privacy {
        shell.open_settings(Some("privacy"));
    } else if open_plugins {
        shell.open_settings(Some("plugins"));
    }
}

pub fn ui_container_tab(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    container_id: TabId,
    configured_mode: ContainerViewMode,
    view_ctx: &EguiViewContext<'_>,
) {
    let p = view_ctx.palette;
    let is_standalone = shell.core.settings().profile().is_standalone;

    let (can_plugin_merge, merge_pid, mut feed_items, mut unprojected_count, has_feed_items) = {
        let Some(win) = shell.core.workspace().window(wid) else {
            return;
        };
        let tree = win.tab_tree();
        let hom = shell
            .core
            .homogeneous_container_plugin(tree, container_id)
            .map(|(pid, _)| pid.to_string());
        let can_merge = hom.is_some();
        let needs_eager_feed = configured_mode == ContainerViewMode::UnifiedFeed
            || (!can_merge && configured_mode == ContainerViewMode::Auto);
        if needs_eager_feed {
            let (items, unproj) = shell.core.router().collect_feed_items(
                shell.core.workspace(),
                tree,
                container_id,
                shell.core.media_store(),
                shell.core.settings(),
                is_standalone,
            );
            let non_empty = !items.is_empty();
            (can_merge, hom, items, unproj, non_empty)
        } else {
            let any = shell.core.router().has_any_feed_items(
                shell.core.workspace(),
                tree,
                container_id,
                shell.core.media_store(),
                shell.core.settings(),
                is_standalone,
            );
            (can_merge, hom, Vec::new(), 0, any)
        }
    };

    let resolved_mode =
        resolve_container_view_mode(configured_mode, can_plugin_merge, has_feed_items);

    if resolved_mode == ContainerViewMode::UnifiedFeed
        && feed_items.is_empty()
        && has_feed_items
        && let Some(win) = shell.core.workspace().window(wid)
    {
        let (items, unproj) = shell.core.router().collect_feed_items(
            shell.core.workspace(),
            win.tab_tree(),
            container_id,
            shell.core.media_store(),
            shell.core.settings(),
            is_standalone,
        );
        feed_items = items;
        unprojected_count = unproj;
    }

    // Container View Mode Switcher Bar
    let mut new_mode: Option<ContainerViewMode> = None;
    Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("View:").size(12.0).color(p.text_muted));
                if mode_button(ui, "Auto", configured_mode == ContainerViewMode::Auto, &p) {
                    new_mode = Some(ContainerViewMode::Auto);
                }
                if can_plugin_merge
                    && mode_button(
                        ui,
                        "Merged Stream",
                        configured_mode == ContainerViewMode::PluginMerged,
                        &p,
                    )
                {
                    new_mode = Some(ContainerViewMode::PluginMerged);
                }
                if (has_feed_items || !can_plugin_merge)
                    && mode_button(
                        ui,
                        "Unified Feed",
                        configured_mode == ContainerViewMode::UnifiedFeed,
                        &p,
                    )
                {
                    new_mode = Some(ContainerViewMode::UnifiedFeed);
                }
                if mode_button(
                    ui,
                    "Folder Overview",
                    configured_mode == ContainerViewMode::FolderOverview,
                    &p,
                ) {
                    new_mode = Some(ContainerViewMode::FolderOverview);
                }
                if resolved_mode == ContainerViewMode::UnifiedFeed && unprojected_count > 0 {
                    ui.label(
                        RichText::new(format!(
                            "{unprojected_count} child tab(s) have no feed items yet"
                        ))
                        .size(11.0)
                        .color(p.text_muted),
                    );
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

    match resolved_mode {
        ContainerViewMode::PluginMerged => {
            if let Some(pid) = merge_pid {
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
                            &pid,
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
            let (folder_title, child_rows) =
                collect_container_folder_overview_rows(shell, wid, container_id);
            render_folder_overview(
                shell,
                ui,
                wid,
                container_id,
                view_ctx.is_private,
                &folder_title,
                &child_rows,
                &p,
            );
        }
        ContainerViewMode::UnifiedFeed => {
            let folder_title = shell
                .core
                .workspace()
                .window(wid)
                .and_then(|win| win.tab_tree().nodes.get(&container_id))
                .map(|n| n.title.clone())
                .unwrap_or_else(|| "Container".to_string());
            let newest_first = shell.core.settings().unified_feed_newest_first;
            sort_feed_items_chronologically(&mut feed_items, newest_first);
            render_unified_feed(
                shell,
                ui,
                wid,
                container_id,
                &folder_title,
                &feed_items,
                newest_first,
                view_ctx,
            );
        }
        ContainerViewMode::FolderOverview | ContainerViewMode::Auto => {
            let (folder_title, child_rows) =
                collect_container_folder_overview_rows(shell, wid, container_id);
            render_folder_overview(
                shell,
                ui,
                wid,
                container_id,
                view_ctx.is_private,
                &folder_title,
                &child_rows,
                &p,
            );
        }
    }
}

type FolderChildRow = (TabId, String, String, Option<String>);

fn collect_container_folder_overview_rows(
    shell: &BrowserShell,
    wid: RuntimeWindowId,
    container_id: TabId,
) -> (String, Vec<FolderChildRow>) {
    let Some(win) = shell.core.workspace().window(wid) else {
        return ("Container".to_string(), Vec::new());
    };
    let tree = win.tab_tree();
    let folder_title = tree
        .nodes
        .get(&container_id)
        .map(|n| n.title.clone())
        .unwrap_or_else(|| "Container".to_string());
    let child_rows = tree
        .nodes
        .get(&container_id)
        .map(|n| {
            n.children
                .iter()
                .filter_map(|cid| {
                    let cnode = tree.nodes.get(cid)?;
                    let icon = match &cnode.kind {
                        ShellTabKind::Blank => "📄".to_string(),
                        ShellTabKind::Container => "📁".to_string(),
                        ShellTabKind::View(r) => r.default_icon().to_string(),
                    };
                    Some((
                        *cid,
                        icon,
                        cnode.title.clone(),
                        cnode.kind.canonical_uri(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    (folder_title, child_rows)
}

pub use bough_runtime::resolve_container_view_mode;

fn unified_feed_header_text(item: &FeedItem) -> String {
    match (&item.author, &item.title) {
        (Some(a), Some(t)) if !t.is_empty() => format!("{a} — {t}"),
        (None, Some(t)) if !t.is_empty() => t.clone(),
        (Some(a), _) => a.clone(),
        _ => item.source_label.clone(),
    }
}

fn unified_feed_state_hash(
    newest_first: bool,
    items: &[FeedItem],
    highlight_query: Option<&str>,
    expansion_hash: u64,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    newest_first.hash(&mut hasher);
    items.len().hash(&mut hasher);
    highlight_query.hash(&mut hasher);
    expansion_hash.hash(&mut hasher);
    let mut content_mix: u64 = 0;
    for (i, it) in items.iter().enumerate() {
        let len_sig = (it.body_summary.len() as u64)
            ^ ((it.title.as_deref().map_or(0, str::len) as u64) << 16)
            ^ ((u64::from(it.thumbnail_path.is_some())) << 32);
        content_mix = content_mix.wrapping_add(len_sig.rotate_left((i & 63) as u32));
    }
    content_mix.hash(&mut hasher);
    hasher.finish()
}

fn build_feed_item_card_spec<'a>(
    item: &'a FeedItem,
    is_matched: bool,
    uf_stream: &bough_core::VirtualStream<()>,
    media_store: &bough_runtime::MediaStore,
    est_inner_w: f32,
    max_exp_h: f32,
) -> UniversalCardSpec<'a> {
    let badge_str = format!("{} {}", item.plugin_badge, item.source_label);
    let header_str = unified_feed_header_text(item);
    let item_key = item.stable_u64_key();
    let media = match &item.thumbnail_path {
        Some(thumb_key) => CardMedia::for_item(item_key)
            .thumbnail(thumb_key.clone())
            .full_media(thumb_key.clone())
            .max_thumbnail_box(56.0)
            .expansion_mode(uf_stream.root_media_expansion_mode(item_key))
            .layout_bounds(est_inner_w, max_exp_h)
            .resolve_spec(media_store),
        None => CardMediaSpec::None,
    };
    UniversalCardSpec {
        header_items: vec![
            HeaderItemSpec {
                label: Cow::Owned(badge_str),
                font_size: 11.0,
                horizontal_padding: 12.0,
            },
            HeaderItemSpec {
                label: Cow::Owned(header_str),
                font_size: 13.0,
                horizontal_padding: 0.0,
            },
            HeaderItemSpec {
                label: Cow::Borrowed(&item.timestamp_display),
                font_size: 11.0,
                horizontal_padding: 0.0,
            },
        ],
        right_header_items: vec![HeaderItemSpec {
            label: Cow::Borrowed("Open →"),
            font_size: 12.0,
            horizontal_padding: 16.0,
        }],
        is_matched,
        media,
        body_text: Some(Cow::Borrowed(&item.body_summary)),
        ..UniversalCardSpec::default()
    }
}

#[allow(clippy::too_many_arguments)]
fn render_unified_feed(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    container_id: TabId,
    folder_title: &str,
    feed_items: &[FeedItem],
    newest_first: bool,
    view_ctx: &EguiViewContext<'_>,
) {
    let p = view_ctx.palette;
    let is_private = view_ctx.is_private;
    let (body_pt, _, _, title_pt) = crate::theme::ui_chrome_font_sizes(ui);
    let ui_font_scale = body_pt / 13.0;

    // Container Feed Toolbar
    let mut toggle_sort = false;
    let mut add_child = false;
    Frame::NONE
        .fill(p.bg_surface)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .inner_margin(Margin::symmetric(12, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("📁 {folder_title}"))
                        .size(title_pt + 1.0)
                        .strong()
                        .color(p.text_primary),
                );
                universal_card_pill(ui, &format!("{} feed items", feed_items.len()), &p);
                let sort_label = if newest_first {
                    "Sort: Newest"
                } else {
                    "Sort: Oldest"
                };
                if ui.small_button(sort_label).clicked() {
                    toggle_sort = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.small_button("+ New Child Tab").clicked() {
                        add_child = true;
                    }
                });
            });
        });

    if toggle_sort {
        let _ = shell.core.settings_mut().toggle_feed_sort_order();
        if let Some(uf) = shell.feed_ui.get_mut(container_id) {
            uf.reset_virtual_list();
        }
        return;
    }
    if add_child {
        open_new_child_tab_in_container(shell, wid, container_id);
        return;
    }

    if feed_items.is_empty() {
        let _ = shell.core.unified_feed_stream_mut(container_id, is_private);
        let _ = shell.feed_ui.entry_or_default(container_id, is_private);
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.28).max(20.0));
            ui.label(
                RichText::new("No Unified Feed Items Yet")
                    .size(16.0)
                    .color(p.text_primary),
            );
            ui.add_space(4.0);
            ui.label(
                RichText::new(
                    "Open or refresh tabs inside this container to populate the cross-plugin timeline.",
                )
                .size(13.0)
                .color(p.text_muted),
            );
        });
        return;
    }

    let highlight_query = view_ctx
        .search
        .filter(|s| s.highlight_enabled && !s.query.trim().is_empty())
        .map(|s| s.query.trim());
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
    let est_inner_w = (vp_w - h_pad * 2.0 - 28.0).max(160.0);
    let max_exp_h = (vp_h * 0.82).max(200.0);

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

    let mut feed_hasher = std::collections::hash_map::DefaultHasher::new();
    unified_feed_state_hash(
        newest_first,
        feed_items,
        highlight_query,
        uf_state.stream.expansion_state_hash(),
    )
    .hash(&mut feed_hasher);
    ((ui.ctx().pixels_per_point() * 1000.0).round() as u32).hash(&mut feed_hasher);
    let geom_key = compute_egui_stream_geometry_key(
        vp_w,
        vp_h,
        ui_font_scale,
        CardWidthMode::Expand,
        0.0,
        feed_hasher.finish(),
        false,
    );
    uf_state.ensure_geometry_key(geom_key);

    let measurer = EguiTextMeasurer(ui.ctx());
    let focused_before = uf_state.focused_idx();
    let media_store = shell.core.media_store();

    let mut est_heights = Vec::with_capacity(feed_items.len());
    for (idx, item) in feed_items.iter().enumerate() {
        let safe_key = clamp_stream_item_key(item.stable_u64_key());
        if let Some(&measured_h) = uf_state.measured_heights.get(&safe_key) {
            est_heights.push(measured_h);
            continue;
        }
        let exact = is_within_geometry_lookahead(
            idx,
            feed_items.len(),
            Some(focused_before),
            uf_state.stream.scroll_y,
            uf_state.stream.content_height,
        );
        let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
        let spec = build_feed_item_card_spec(
            item,
            is_matched,
            &uf_state.stream,
            media_store,
            est_inner_w,
            max_exp_h,
        );
        let (_, _, h) = compute_universal_card_geometry(
            &spec,
            CardWidthMode::Expand,
            0.0,
            vp_w,
            vp_h,
            h_pad * 2.0,
            exact,
            Some(&measurer),
        );
        est_heights.push(h.max(24.0));
    }

    let mut focus_child_tab: Option<TabId> = None;
    let mut open_url: Option<(TabId, String, CrossUrlMode)> = None;
    let mut clicked_focus_idx: Option<usize> = None;
    let mut media_toggle_item: Option<(usize, u64)> = None;
    let mut media_zoom_item: Option<(usize, u64)> = None;

    let cur_focused_idx = uf_state.focused_idx();
    let stream_snapshot = uf_state.stream.clone();
    uf_state.set_smooth_keyboard_scrolling(view_ctx.smooth_keyboard_scrolling);

    uf_state.show_virtual_cards(
        ui,
        ("bough_unified_feed_scroll", container_id),
        feed_items.len(),
        &est_heights,
        |idx| feed_items[idx].stable_u64_key(),
        h_pad,
        v_pad,
        VIRTUAL_STREAM_CARD_SPACING,
        &p,
        |row_ui, idx| {
            let item = &feed_items[idx];
            let item_key = item.stable_u64_key();
            let is_matched = matched_flags.get(idx).copied().unwrap_or(false);
            let header_str = unified_feed_header_text(item);
            let badge_str = format!("{} {}", item.plugin_badge, item.source_label);

            let semantic_border = if item.is_highlighted {
                Some((p.accent_orange, 2.0))
            } else if item.is_unread {
                Some((p.accent, 1.5))
            } else {
                None
            };

            let mut card = UniversalCard::new(idx, &p)
                .id(unified_feed_card_id(container_id, idx))
                .width_mode(CardWidthMode::Expand, 0.0, None)
                .focused(idx == cur_focused_idx)
                .matched(is_matched)
                .semantic_border(semantic_border)
                .sense_click(true)
                .sense_middle_click(true)
                .header_left(|ui| {
                    let pill_resp = universal_card_clickable_pill(ui, &badge_str, &p);
                    if pill_resp.clicked() {
                        focus_child_tab = Some(item.source_tab_id);
                    }
                    ui.label(RichText::new(&header_str).size(13.0).color(p.accent).strong());
                    ui.label(
                        RichText::new(&item.timestamp_display)
                            .size(11.0)
                            .color(p.text_muted),
                    );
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
                })
                .body(|ui| {
                    ui.add(
                        Label::new(
                            RichText::new(&item.body_summary)
                                .size(13.0)
                                .line_height(Some(crate::theme::body_line_height(13.0)))
                                .color(p.text_primary),
                        )
                        .selectable(true),
                    );
                });

            if let Some(ref thumb_key) = item.thumbnail_path {
                let inner_w = (row_ui.available_width() - 28.0).max(160.0);
                let cm = CardMedia::for_item(item_key)
                    .tab_id(is_private.then_some(container_id))
                    .thumbnail(thumb_key.clone())
                    .full_media(thumb_key.clone())
                    .max_thumbnail_box(56.0)
                    .expansion_mode(stream_snapshot.root_media_expansion_mode(item_key))
                    .image_scaling_mode(view_ctx.image_scaling_mode)
                    .layout_bounds(inner_w, max_exp_h);
                let push_down = cm.should_push_down(media_store);
                card = card.media(push_down, |ui| {
                    let m_resp = cm.show(ui, media_store, &p);
                    if m_resp.toggle_zoom_clicked {
                        media_zoom_item = Some((idx, item_key));
                    } else if m_resp.toggle_expand_clicked {
                        media_toggle_item = Some((idx, item_key));
                    }
                });
            }

            let c_resp = card.show(row_ui);
            if c_resp.clicked {
                clicked_focus_idx = Some(idx);
            }
            if c_resp.middle_clicked {
                open_url = Some((
                    item.source_tab_id,
                    item.target_url.clone(),
                    CrossUrlMode::OpenChildBackground,
                ));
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

    if let Some(idx) = clicked_focus_idx {
        let _ = uf_state.stream.set_focus(idx, None);
    }
    if let Some((idx, item_key)) = media_toggle_item {
        let is_exp = uf_state.stream.toggle_media_expanded(item_key, None);
        uf_state.virtual_list.reset();
        uf_state.queue_scroll_op(ScrollOp::AlignItem {
            item_key,
            sub_path: None,
            slot: ScrollSlot::Media,
            mode: ScrollAlignMode::ExpandedMedia {
                is_expanded: is_exp,
                is_selected: idx == uf_state.focused_idx(),
            },
        });
        ui.ctx().request_repaint();
    } else if let Some((idx, item_key)) = media_zoom_item {
        let mode = uf_state.stream.toggle_media_zoom(item_key, None);
        uf_state.virtual_list.reset();
        uf_state.queue_scroll_op(ScrollOp::AlignItem {
            item_key,
            sub_path: None,
            slot: ScrollSlot::Media,
            mode: ScrollAlignMode::ExpandedMedia {
                is_expanded: mode.is_expanded(),
                is_selected: idx == uf_state.focused_idx(),
            },
        });
        ui.ctx().request_repaint();
    }
    let updated_stream = uf_state.stream.clone();
    *shell.core.unified_feed_stream_mut(container_id, is_private) = updated_stream;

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
    child_rows: &[(TabId, String, String, Option<String>)],
    p: &AppPalette,
) {
    let mut focus_child: Option<TabId> = None;
    let mut close_child: Option<TabId> = None;
    let mut add_child = false;

    let saved_scroll = shell.core.folder_overview_scroll(container_id);
    let fo_state = shell.folder_ui.entry_or_default(container_id, is_private);
    fo_state.scroll_y = saved_scroll;
    let scroll_area = ScrollArea::vertical()
        .id_salt(("bough_folder_overview", container_id))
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
                        for (cid, icon, title, uri_opt) in child_rows {
                            Frame::NONE
                                .fill(p.bg_card)
                                .stroke(Stroke::new(1.0, p.border_subtle))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(icon).size(body_pt));
                                        if ui
                                            .link(
                                                RichText::new(title)
                                                    .size(body_pt)
                                                    .color(p.text_primary),
                                            )
                                            .clicked()
                                        {
                                            focus_child = Some(*cid);
                                        }
                                        if let Some(uri) = uri_opt {
                                            ui.label(
                                                RichText::new(uri).size(small_pt).color(p.text_muted),
                                            );
                                        }
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                if ui.small_button("✕").clicked() {
                                                    close_child = Some(*cid);
                                                }
                                                if ui.small_button("Open").clicked() {
                                                    focus_child = Some(*cid);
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
