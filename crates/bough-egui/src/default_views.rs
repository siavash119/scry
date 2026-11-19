//! Built-in `Blank`, `Container` (`FolderOverview` / `UnifiedFeed` / `PluginMerged`), Dormant
//! Plugin, and Unclaimed URL views for `bough-egui`.

use bough_core::{
    ContainerViewMode, RouteMeta, ShellTabKind, TabId, TabModifyOp, sort_feed_items_chronologically,
};
use bough_runtime::{CrossUrlMode, CrossUrlRequest, RuntimeWindowId, collect_view_descendants};
use egui::{Align, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea, Stroke};

use crate::plugin::EguiViewContext;
use crate::shell::BrowserShell;
use crate::theme::AppPalette;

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
        let fx = shell.workspace.ensure_sidebar_visible(wid);
        shell.commit(fx);
        shell.chrome.entry(wid).or_default().pending_focus_url = true;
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
        let out = shell.settings.set_plugin_enabled(plugin_id, true);
        shell.apply_settings_outcome(out);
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
        .settings
        .fallback_browser_command
        .as_deref()
        .map(str::trim)
        .is_some_and(|s| !s.is_empty());
    let is_standalone = shell.settings.profile().is_standalone;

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
        shell.handle_cross_url_request(CrossUrlRequest {
            source_tab: None,
            url: url.to_string(),
            mode: CrossUrlMode::ForceExternal,
        });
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
    let is_standalone = shell.settings.profile().is_standalone;

    let (can_plugin_merge, merge_pid, mut feed_items, unprojected_count, child_rows, folder_title) = {
        let Some(win) = shell.workspace.window(wid) else {
            return;
        };
        let tree = win.tab_tree();
        let hom = shell
            .router
            .homogeneous_container_plugin(tree, container_id, &shell.settings, is_standalone)
            .map(|(pid, _)| pid.to_string());
        let can_merge = hom
            .as_deref()
            .is_some_and(|pid| shell.router.supports_custom_container_view(pid));
        let (items, unproj) = shell.router.collect_feed_items(
            &shell.workspace,
            tree,
            container_id,
            &shell.media,
            &shell.settings,
            is_standalone,
        );
        let folder_t = tree
            .nodes
            .get(&container_id)
            .map(|n| n.title.clone())
            .unwrap_or_else(|| "Container".to_string());
        let children: Vec<(TabId, String, String, Option<String>)> = tree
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
        (can_merge, hom, items, unproj, children, folder_t)
    };

    let has_feed_items = !feed_items.is_empty();
    let resolved_mode = match configured_mode {
        ContainerViewMode::Auto => {
            if can_plugin_merge {
                ContainerViewMode::PluginMerged
            } else if has_feed_items {
                ContainerViewMode::UnifiedFeed
            } else {
                ContainerViewMode::FolderOverview
            }
        }
        ContainerViewMode::PluginMerged if !can_plugin_merge => {
            if has_feed_items {
                ContainerViewMode::UnifiedFeed
            } else {
                ContainerViewMode::FolderOverview
            }
        }
        other => other,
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
        let fx = shell.workspace.modify_tab(
            wid,
            TabModifyOp::SetContainerViewMode {
                tab_id: container_id,
                mode,
            },
        );
        shell.commit(fx);
        return;
    }

    match resolved_mode {
        ContainerViewMode::PluginMerged => {
            if let Some(pid) = merge_pid {
                let mut out_msgs = Vec::new();
                let rendered = if let Some(win) = shell.workspace.window(wid) {
                    let mut desc = Vec::new();
                    collect_view_descendants(win.tab_tree(), container_id, &mut desc);
                    shell.router.ui_plugin_container(
                        ui,
                        &shell.workspace,
                        &shell.media,
                        &pid,
                        container_id,
                        &desc,
                        view_ctx,
                        &mut out_msgs,
                    )
                } else {
                    false
                };
                for rmsg in out_msgs {
                    let mpid = rmsg.plugin_id.clone();
                    let uctx = shell.make_plugin_update_ctx(Some(wid));
                    let out = shell
                        .router
                        .update_plugin(&shell.workspace, uctx, &mut shell.media, rmsg);
                    shell.apply_plugin_outcome(Some(&mpid), out);
                }
                if rendered {
                    return;
                }
            }
            render_folder_overview(shell, ui, wid, container_id, &folder_title, &child_rows, &p);
        }
        ContainerViewMode::UnifiedFeed => {
            sort_feed_items_chronologically(&mut feed_items, shell.settings.unified_feed_newest_first);
            let mut open_url: Option<(TabId, String, CrossUrlMode)> = None;
            ScrollArea::vertical()
                .id_salt(("bough_unified_feed", container_id))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.add_space(12.0);
                    if feed_items.is_empty() {
                        ui.label(
                            RichText::new("No feed items in this container yet.")
                                .size(13.0)
                                .color(p.text_muted),
                        );
                    }
                    for item in &feed_items {
                        Frame::NONE
                            .fill(p.bg_card)
                            .stroke(Stroke::new(1.0, p.border_color))
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(14, 10))
                            .outer_margin(Margin::symmetric(16, 4))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&item.plugin_badge)
                                            .size(11.5)
                                            .color(p.accent)
                                            .strong(),
                                    );
                                    if let Some(ref title) = item.title {
                                        ui.label(
                                            RichText::new(title)
                                                .size(13.5)
                                                .color(p.text_primary)
                                                .strong(),
                                        );
                                    }
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        let btn = ui.small_button("Open →");
                                        if btn.clicked() {
                                            open_url = Some((
                                                item.source_tab_id,
                                                item.target_url.clone(),
                                                CrossUrlMode::OpenChild,
                                            ));
                                        } else if btn.middle_clicked() {
                                            open_url = Some((
                                                item.source_tab_id,
                                                item.target_url.clone(),
                                                CrossUrlMode::OpenChildBackground,
                                            ));
                                        }
                                    });
                                });
                                if !item.body_summary.is_empty() {
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(&item.body_summary)
                                            .size(13.0)
                                            .color(p.text_secondary),
                                    );
                                }
                            });
                    }
                });
            if let Some((src, url, mode)) = open_url {
                shell.handle_cross_url_request(CrossUrlRequest {
                    source_tab: Some(src),
                    url,
                    mode,
                });
            }
        }
        ContainerViewMode::FolderOverview | ContainerViewMode::Auto => {
            render_folder_overview(shell, ui, wid, container_id, &folder_title, &child_rows, &p);
        }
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

fn render_folder_overview(
    shell: &mut BrowserShell,
    ui: &mut egui::Ui,
    wid: RuntimeWindowId,
    container_id: TabId,
    folder_title: &str,
    child_rows: &[(TabId, String, String, Option<String>)],
    p: &AppPalette,
) {
    let mut focus_child: Option<TabId> = None;
    let mut close_child: Option<TabId> = None;
    let mut add_child = false;

    ScrollArea::vertical()
        .id_salt(("bough_folder_overview", container_id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            Frame::NONE
                .inner_margin(Margin::symmetric(20, 16))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format!("📁 {folder_title}"))
                                .size(18.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new(format!("({} items)", child_rows.len()))
                                .size(12.5)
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
                                .size(13.0)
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
                                        ui.label(RichText::new(icon).size(13.0));
                                        if ui
                                            .link(
                                                RichText::new(title)
                                                    .size(13.5)
                                                    .color(p.text_primary),
                                            )
                                            .clicked()
                                        {
                                            focus_child = Some(*cid);
                                        }
                                        if let Some(uri) = uri_opt {
                                            ui.label(
                                                RichText::new(uri).size(11.5).color(p.text_muted),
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

    if let Some(cid) = focus_child {
        let fx = shell.workspace.modify_tab(wid, TabModifyOp::Select(cid));
        shell.commit(fx);
    } else if let Some(cid) = close_child {
        shell.close_tab_by_id(cid);
    } else if add_child {
        let mut fx = shell.workspace.ensure_sidebar_visible(wid);
        fx.merge(shell.workspace.modify_tab(
            wid,
            TabModifyOp::AddBlankTab {
                parent_id: Some(container_id),
                force_private: false,
                select: true,
            },
        ));
        let ch = shell.chrome.entry(wid).or_default();
        ch.sidebar_url_input.clear();
        ch.pending_focus_url = true;
        shell.commit(fx);
    }
}
